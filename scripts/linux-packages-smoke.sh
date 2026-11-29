#!/usr/bin/env bash
# Tries the Linux packages on a throwaway Ubuntu runner: installs the .deb system-wide with apt,
# starts UUMail from it and removes it again; checks what the .rpm declares (no rpm-based system
# here); unpacks the portable folder and starts UUMail from it. The per-user setup AppImage has
# scripts/desktop-smoke.sh.
#
# Usage: scripts/linux-packages-smoke.sh <folder with the release files> <version> <evidence folder>
#
# Wants UUMail-linux-<amd64|arm64>.deb, .rpm and -portable.tar.gz for this runner's processor.
# Installs into /usr with sudo: only run it on a runner that is thrown away.
set -euo pipefail

files="$(cd "$1" && pwd)"
version="$2"
mkdir -p "$3"
evidence="$(cd "$3" && pwd)"

step() { echo; echo "▸ $*"; }
fail() { echo "::error::$*"; exit 1; }
check() { if ! eval "$1"; then fail "$2"; fi; echo "  ✓ $2"; }

case "$(uname -m)" in
  x86_64) label=amd64 deb_arch=amd64 rpm_arch=x86_64 ;;
  aarch64) label=arm64 deb_arch=arm64 rpm_arch=aarch64 ;;
  *) fail "No UUMail packages for $(uname -m)" ;;
esac
deb="$files/UUMail-linux-$label.deb"
rpm="$files/UUMail-linux-$label.rpm"
portable="$files/UUMail-linux-$label-portable.tar.gz"
for file in "$deb" "$rpm" "$portable"; do test -f "$file" || fail "Missing $file"; done

# A home folder of our own for starting UUMail, so nothing of the runner's user is touched.
export HOME="$(mktemp -d "${RUNNER_TEMP:-/tmp}/uumail-home.XXXXXX")"
unset XDG_DATA_HOME XDG_CONFIG_HOME XDG_CACHE_HOME
data="$HOME/.local/share/app.uumail.desktop"
# A session bus for the single-instance check, and a screen for the window.
gui() { dbus-run-session -- xvfb-run -a -s "-screen 0 1280x800x24" "$@"; }
# Whether a program runs from this file or folder (its name on the command line is short).
running_from() { local p; for p in /proc/[0-9]*; do [[ "$(readlink "$p/exe" 2>/dev/null)" == "$1"* ]] && return 0; done; return 1; }
stop_from() { local p; for p in /proc/[0-9]*; do [[ "$(readlink "$p/exe" 2>/dev/null)" == "$1"* ]] && kill "${p#/proc/}" 2>/dev/null; done; sleep 2; }

# Starts something in the background for a while and checks that it is still up.
still_running_after() {
  local seconds="$1" name="$2" log="$3"; shift 3
  "$@" >"$log" 2>&1 &
  local pid=$!
  sleep "$seconds"
  if ! kill -0 "$pid" 2>/dev/null; then
    cat "$log"
    fail "$name stopped within $seconds seconds"
  fi
  echo "  ✓ $name runs"
}

step "The .deb"
check '[ "$(dpkg-deb -f "$deb" Package)" = uumail ]' "the package is called uumail"
check '[ "$(dpkg-deb -f "$deb" Version)" = "$version" ]' "it is version $version"
check '[ "$(dpkg-deb -f "$deb" Architecture)" = "$deb_arch" ]' "it is built for $deb_arch"
check 'dpkg-deb -f "$deb" Depends | grep -q libwebkit2gtk-4.1-0' "it depends on WebKitGTK 4.1"
sudo apt-get install -y "$deb" > "$evidence/apt-install.log"
check '[ -x /usr/bin/uumail-desktop ]' "UUMail is in /usr/bin"
# What UUMail asks before it updates itself through dpkg (owned_by_dpkg in updates.rs).
check 'grep -qx /usr/bin/uumail-desktop /var/lib/dpkg/info/uumail.list' "dpkg owns /usr/bin/uumail-desktop"
entry=/usr/share/applications/uumail.desktop
check 'desktop-file-validate "$entry"' "the menu entry is valid"
check 'grep -qx "Name=UUMail" "$entry"' "the menu says UUMail"
check 'grep -q "^MimeType=x-scheme-handler/mailto;" "$entry" && grep -q "^Exec=uumail-desktop %u" "$entry"' "the menu entry takes mailto: links"
check 'ls /usr/share/icons/hicolor/*/apps/uumail-desktop.png >/dev/null' "the icon is installed"

step "UUMail starts from the .deb"
still_running_after 25 "UUMail" "$evidence/deb-app.log" gui /usr/bin/uumail-desktop
check '[ -d "$data" ]' "UUMail created its data folder"
stop_from /usr/bin/uumail-desktop

step "The .deb comes off again"
sudo apt-get remove -y uumail > "$evidence/apt-remove.log"
check '[ ! -e /usr/bin/uumail-desktop ] && [ ! -e "$entry" ]' "UUMail is gone"

step "The .rpm"
command -v rpm >/dev/null || sudo apt-get install -y rpm > /dev/null
check '[ "$(rpm -qp --queryformat "%{NAME} %{VERSION} %{ARCH}" "$rpm" 2>/dev/null)" = "uumail $version $rpm_arch" ]' "the package is uumail $version for $rpm_arch"
rpm -qpl "$rpm" 2>/dev/null > "$evidence/rpm-files.txt"
check 'grep -qx /usr/bin/uumail-desktop "$evidence/rpm-files.txt"' "it installs /usr/bin/uumail-desktop"
check 'grep -qx /usr/share/applications/uumail.desktop "$evidence/rpm-files.txt"' "it brings the menu entry"
check 'rpm -qpR "$rpm" 2>/dev/null | grep -q "libwebkit2gtk-4.1.so.0"' "it requires WebKitGTK 4.1"

step "The portable folder"
check '[ -z "$(tar -tzf "$portable" | grep -v "^UUMail/")" ]' "everything is inside one folder UUMail/"
mkdir "$HOME/portable"
tar -xzf "$portable" -C "$HOME/portable"
app="$HOME/portable/UUMail"
check '[ -x "$app/AppRun" ] && [ -x "$app/uumail" ] && [ -f "$app/README.txt" ]' "AppRun, the uumail launcher and README.txt are there"
check '[ -z "$(find "$app" -perm -o+w -not -type l)" ]' "nothing in it is writable for others"
rm -rf "$data"
still_running_after 25 "UUMail from the portable folder" "$evidence/portable-app.log" gui "$app/uumail"
check 'running_from "$app/"' "UUMail runs from the folder"
check '[ -d "$data" ]' "UUMail created its data folder"
stop_from "$app/"

echo
echo "✧ The Linux packages work on $(uname -m)"
