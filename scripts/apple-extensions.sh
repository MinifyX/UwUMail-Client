#!/usr/bin/env bash
# Builds the iPhone app's widget ("Gerade gesprochen") and share ("Chat importieren") extensions
# from apps/desktop/src-tauri/apple/Extensions/project.yml with Xcode, unsigned, and puts them
# into an app that is already built (scripts/ios-build.sh), next to the notification extension.
# scripts/ios-sign.sh signs them. Plan: UwUMail-Server docs/plans/prm-channels.md §7.
#
# Usage: scripts/apple-extensions.sh <iphone|simulator> <UwUMail.app>
set -euo pipefail

kind="$1"
app="$2"
case "$kind" in
  iphone) sdk=iphoneos ;;
  simulator) sdk=iphonesimulator ;;
  *) echo "Usage: $0 <iphone|simulator> <UwUMail.app>" >&2; exit 2 ;;
esac
test -f "$app/Info.plist" || { echo "::error::No app at $app"; exit 1; }
src="$(cd "$(dirname "$0")/.." && pwd)/apps/desktop/src-tauri/apple/Extensions"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

(cd "$src" && xcodegen generate --quiet)
xcodebuild -project "$src/UwUMailExtensions.xcodeproj" -alltargets -configuration Release \
  -sdk "$sdk" ARCHS=arm64 ONLY_ACTIVE_ARCH=NO SYMROOT="$work/build" OBJROOT="$work/obj" \
  CODE_SIGNING_ALLOWED=NO -quiet build

read_key() { /usr/libexec/PlistBuddy -c "Print :$1" "$app/Info.plist"; }
version="$(read_key CFBundleShortVersionString)"
build="$(read_key CFBundleVersion)"
mkdir -p "$app/PlugIns"
for name in UwUMailWidgets UwUMailShare; do
  built=$(find "$work/build" -maxdepth 2 -name "$name.appex" -type d | head -n 1)
  test -n "$built" || { echo "::error::$name.appex was not built"; exit 1; }
  rm -rf "$app/PlugIns/$name.appex"
  cp -R "$built" "$app/PlugIns/"
  info="$app/PlugIns/$name.appex/Info.plist"
  # An extension's versions have to be the app's (App Store Connect checks).
  /usr/libexec/PlistBuddy -c "Set :CFBundleShortVersionString $version" "$info"
  /usr/libexec/PlistBuddy -c "Set :CFBundleVersion $build" "$info"
  # The App Intents the widget's buttons and control run; without them the taps do nothing.
  if [ "$name" = UwUMailWidgets ]; then
    test -d "$app/PlugIns/$name.appex/Metadata.appintents" ||
      { echo "::error::$name.appex has no App Intents metadata"; exit 1; }
  fi
  echo "$name: $(lipo -archs "$app/PlugIns/$name.appex/$name") $version ($build)"
done
