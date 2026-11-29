#!/usr/bin/env bash
# Installs the APK on a running emulator and checks the basics: the app
# starts without crashing, the splash gives way to the UI, the background
# service comes up with its quiet notification, and UUMail survives being
# sent to the background and back. Screenshots and logs land in $2.
set -uo pipefail

apk="$1"
out="${2:-smoke}"
package="app.uumail"
mkdir -p "$out"
failed=0

shot() { adb exec-out screencap -p > "$out/$1.png"; }
# Waits up to $1 seconds for a command to succeed, instead of sleeping for as long as it might take.
wait_until() {
  local deadline=$((SECONDS + $1))
  shift
  until "$@"; do
    [ "$SECONDS" -lt "$deadline" ] || return 1
    sleep 1
  done
}
# grep reads everything (no -q): with pipefail, adb cut off by an early grep exit would count as failure.
logged() { adb logcat -d 2>/dev/null | grep -E "$1" > /dev/null; }
logged_count() { adb logcat -d 2>/dev/null | grep -Ec "$1"; }
started() {
  [ -n "$(adb shell pidof "$package" | tr -d '\r')" ] &&
    logged "UUMail[[:space:]]*: engine running" &&
    adb shell dumpsys activity services "$package" | grep "MailWatchService" > /dev/null
}
fail() {
  echo "::error::$1"
  failed=1
}

# adb sometimes loses the emulator for a moment and dumps nothing: wait for it and try again.
dump_log() {
  for _ in 1 2 3; do
    adb wait-for-device
    adb logcat -d > "$out/logcat.txt" && grep -Eq "UUMail[[:space:]]*:" "$out/logcat.txt" && return
    sleep 3
  done
}

adb logcat -c
adb install -r "$apk" || { fail "Install failed"; exit 1; }
adb shell pm grant "$package" android.permission.POST_NOTIFICATIONS || true

adb shell am start -W -n "$package/.MainActivity"
# Up: the process, the engine and the background service. A first start unpacks the web view.
wait_until 60 started || echo "::warning::UUMail didn't report a full start within 60 s"
shot 1-start
pid=$(adb shell pidof "$package" | tr -d '\r')
[ -n "$pid" ] || fail "UUMail isn't running after the start"

# The first onboarding screen must be visible, not the splash.
adb shell uiautomator dump /sdcard/ui.xml > /dev/null 2>&1 && adb pull /sdcard/ui.xml "$out/1-start.xml" > /dev/null
grep -q "UUMail\|Nyu" "$out/1-start.xml" 2>/dev/null || echo "::warning::Couldn't find UUMail text in the view hierarchy (web views may hide it)"

adb shell dumpsys activity services "$package" > "$out/services.txt"
grep -q "MailWatchService" "$out/services.txt" || fail "The mail service didn't start"
adb shell dumpsys notification --noredact > "$out/notifications.txt"
grep -q "$package" "$out/notifications.txt" || fail "No notification from UUMail (the service's quiet notice)"

# Background and back: same process, still alive.
adb shell input keyevent KEYCODE_HOME
sleep 5
adb shell am start -W -n "$package/.MainActivity"
sleep 8
shot 2-back
[ "$(adb shell pidof "$package" | tr -d '\r')" = "$pid" ] || fail "UUMail restarted when coming back from the background"

# Back gesture on the first screen puts UUMail away instead of closing it.
adb shell input keyevent KEYCODE_BACK
sleep 4
[ -n "$(adb shell pidof "$package" | tr -d '\r')" ] || fail "Back closed UUMail"

# The link a browser opens after signing in with Microsoft or Google reaches the engine. Nothing is
# waiting for it here, so the engine must ignore it (and never log the link itself).
adb shell "am start -W -a android.intent.action.VIEW -d 'app.uumail://oauth?code=smoke&state=smoke'"
wait_until 20 logged "UUMail[[:space:]]*: sign-in link ignored"
dump_log
grep -Eq "UUMail[[:space:]]*: sign-in link ignored" "$out/logcat.txt" || fail "The sign-in link didn't reach the engine"
if grep -q "code=smoke" "$out/logcat.txt"; then fail "The sign-in link ended up in the log"; fi

# Window gone while the service keeps the process (like swiping UUMail away
# in Recents): it must come back in a fresh process and draw its UI again.
adb shell am start -W -n "$package/.MainActivity"
sleep 5
adb shell am stack list > "$out/tasks.txt" 2>&1
task=$(tr -d '\r' < "$out/tasks.txt" | grep -m1 "taskId=[0-9]*: $package/" | sed -n 's/.*taskId=\([0-9]*\):.*/\1/p')
if [ -n "$task" ]; then
  adb shell am stack remove "$task"
else
  echo "::warning::Couldn't find UUMail's task, pressing Home instead"
  adb shell input keyevent KEYCODE_HOME
fi
sleep 5
before=$(adb shell pidof "$package" | tr -d '\r')
[ -n "$before" ] || fail "The mail service didn't keep UUMail running without a window"
engines=$(logged_count "UUMail[[:space:]]*: engine running")
adb shell am start -W -n "$package/.MainActivity"
# The fresh process starts its engine again (or, if it reused the old one, there is nothing to wait for).
wait_until 30 test "$(logged_count "UUMail[[:space:]]*: engine running")" -gt "$engines" || true
shot 3-relaunch
after=$(adb shell pidof "$package" | tr -d '\r')
[ -n "$after" ] || fail "UUMail isn't running after the relaunch"
[ "$after" != "$before" ] || echo "::warning::Relaunch reused the old process"

# An update check (20 s after each start, again 30 s after a failure) proves HTTPS certificate checks
# work. The emulator's network sometimes comes up late, so one success is enough: waited for, so a
# late network gets its retry.
wait_until 90 logged "UUMail[[:space:]]*: update check: (nothing new|.* is ready)" || true
dump_log
grep -Eq "UUMail[[:space:]]*: update check" "$out/logcat.txt" || fail "The update check didn't run"
if ! grep -Eq "UUMail[[:space:]]*: update check: (nothing new|.* is ready)" "$out/logcat.txt"; then
  grep -E "UUMail[[:space:]]*: update check failed" "$out/logcat.txt"
  fail "HTTPS failed on Android"
fi

dump_log
grep -Eq "UUMail[[:space:]]*: engine running" "$out/logcat.txt" || fail "The mail engine didn't start (see uumail-log.txt)"
if grep -Eq "UUMail[[:space:]]*: start failed" "$out/logcat.txt"; then fail "The native start reported an error"; fi
relauncher=$(grep -m1 -o "Start proc [0-9]*:$package:relaunch" "$out/logcat.txt" | sed 's/Start proc \([0-9]*\):.*/\1/')
if [ -n "$relauncher" ] && grep -Eq " $relauncher +$relauncher I UUMail[[:space:]]*: native start" "$out/logcat.txt"; then
  fail "The relaunch helper started a second mail engine"
fi
if grep -E "FATAL EXCEPTION|UnsatisfiedLinkError|panicked at|SIGABRT|Abort message" "$out/logcat.txt" | grep -v "com.android.systemui" > "$out/crashes.txt"; then
  fail "Crash in the log, see crashes.txt"
  cat "$out/crashes.txt"
fi
grep -E "RustStdoutStderr|UUMail|uumail" "$out/logcat.txt" | tail -n 200 > "$out/uumail-log.txt" || true

exit $failed
