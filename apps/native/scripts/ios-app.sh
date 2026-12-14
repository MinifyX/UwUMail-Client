#!/usr/bin/env bash
# The native app as an iOS app, without an Xcode project (like the notification extension,
# scripts/apple-notify-ext.sh): cargo builds the program, this script puts the bundle together.
#
#   apps/native/scripts/ios-app.sh simulator|iphone|device [out-dir]
#
# simulator: "<out>/UwUMail.app", ad-hoc signed, for `simctl install`.
# iphone:    "<out>/UwUMail.app" and "<out>/UwUMail-<version>-unsigned.ipa", unsigned, the same
#            shape as the Tauri app's (scripts/ios-build.sh): scripts/ios-sign.sh signs it for
#            TestFlight with the App Store profiles of app.uwumail and app.uwumail.notify.
# device:    signed for development with the first "Apple Development" identity, for
#            `xcrun devicectl device install app`. Needs development profiles:
#            UWUMAIL_PROFILE (app.uwumail) and UWUMAIL_NOTIFY_PROFILE (app.uwumail.notify). Push
#            then comes from Apple's sandbox (aps-environment development, UWUMAIL_APS_ENV).
#            UWUMAIL_DEV_PLAIN=1 signs without push and app group, for a wildcard profile.
#
# The bundle is app.uwumail, the identifier the Tauri app ships as: the native app takes its
# place, with its data folder and its keychain items (src/ios/mod.rs).
set -euo pipefail
cd "$(dirname "$0")/../../.."
what="${1:?simulator, iphone or device}"
case "$what" in
simulator) triple=aarch64-apple-ios-sim platform=iPhoneSimulator sdk=iphonesimulator ext_kind=simulator ;;
iphone | device) triple=aarch64-apple-ios platform=iPhoneOS sdk=iphoneos ext_kind=iphone ;;
*) echo "simulator, iphone or device" >&2; exit 2 ;;
esac
out="${2:-target/ios-native/$what}"
id="app.uwumail"
team="7N8YX2CL7J"
min_os=17.0
version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)"
src="apps/native/ios"
tauri="apps/desktop/src-tauri"

export IPHONEOS_DEPLOYMENT_TARGET=$min_os
if [ "$what" = device ] && [ -z "${UWUMAIL_DEV_PLAIN:-}" ]; then
  export UWUMAIL_APS_ENV=sandbox
fi
cargo build -p uwumail-native --bin uwumail-native --release --target "$triple"

app="$out/UwUMail.app"
rm -rf "$app"
mkdir -p "$app"
cp "target/$triple/release/uwumail-native" "$app/UwUMail"

# The Info.plist: what the app declares (apps/native/ios/Info.plist), its version, and what Xcode
# would add about the SDK it was built with (App Store Connect checks those).
info="$app/Info.plist"
cp "$src/Info.plist" "$info"
pb() { /usr/libexec/PlistBuddy -c "$1" "$info" >/dev/null; }
pb "Set :CFBundleShortVersionString ${version%%-*}"
pb "Set :CFBundleVersion ${UWUMAIL_BUILD:-1}"
pb "Set :MinimumOSVersion $min_os"
pb "Add :CFBundleSupportedPlatforms array"
pb "Add :CFBundleSupportedPlatforms:0 string $platform"
sdk_version="$(xcrun --sdk "$sdk" --show-sdk-version)"
sdk_build="$(xcrun --sdk "$sdk" --show-sdk-build-version)"
xcode_build="$(xcodebuild -version | sed -n 's/^Build version //p')"
xcode="$(xcodebuild -version | sed -n 's/^Xcode \([0-9]*\)\.\([0-9]*\).*/\1\20/p')"
pb "Add :DTPlatformName string $sdk"
pb "Add :DTPlatformVersion string $sdk_version"
pb "Add :DTPlatformBuild string $sdk_build"
pb "Add :DTSDKName string $sdk$sdk_version"
pb "Add :DTSDKBuild string $sdk_build"
pb "Add :DTXcode string $xcode"
pb "Add :DTXcodeBuild string $xcode_build"
pb "Add :DTCompiler string com.apple.compilers.llvm.clang.1_0"
pb "Add :BuildMachineOSBuild string $(sw_vers -buildVersion)"

# The icon: an asset catalog with the 1024-pixel icon of the Tauri app, compiled by actool, which
# also names it in the Info.plist (CFBundleIcons).
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
icons="$work/Assets.xcassets/AppIcon.appiconset"
mkdir -p "$icons"
cp "$tauri/icons/ios/AppIcon-512@2x.png" "$icons/AppIcon.png"
cat >"$icons/Contents.json" <<'JSON'
{ "images": [ { "filename": "AppIcon.png", "idiom": "universal", "platform": "ios", "size": "1024x1024" } ],
  "info": { "author": "xcode", "version": 1 } }
JSON
printf '{ "info": { "author": "xcode", "version": 1 } }\n' >"$work/Assets.xcassets/Contents.json"
xcrun actool "$work/Assets.xcassets" --compile "$app" --platform "$sdk" \
  --minimum-deployment-target $min_os --app-icon AppIcon --target-device iphone --target-device ipad \
  --output-partial-info-plist "$work/icons.plist" --output-format human-readable-text --notices >/dev/null
/usr/libexec/PlistBuddy -c "Merge $work/icons.plist" "$info" >/dev/null
plutil -lint "$info" >/dev/null

# What App Store Connect wants to know about the data the app touches, at the app's top.
cp "$tauri/apple/PrivacyInfo.xcprivacy" "$app/"
# The notification service extension of the Tauri app, unchanged (src/ios/push.rs).
bash scripts/apple-notify-ext.sh "$ext_kind" "$app"
ext="$app/PlugIns/UwUMailNotify.appex"

# Entitlements for development; the App Store's are in scripts/ios-sign.sh.
entitlements() { # <file> <identifier> <app: yes|no>
  {
    echo '<?xml version="1.0" encoding="UTF-8"?>'
    echo '<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">'
    echo '<plist version="1.0"><dict>'
    echo "<key>application-identifier</key><string>$team.$2</string>"
    echo "<key>com.apple.developer.team-identifier</key><string>$team</string>"
    echo '<key>get-task-allow</key><true/>'
    if [ -z "${UWUMAIL_DEV_PLAIN:-}" ]; then
      echo "<key>com.apple.security.application-groups</key><array><string>group.$id</string></array>"
      [ "$3" = yes ] && echo '<key>aps-environment</key><string>development</string>'
    fi
    [ "$3" = yes ] && echo "<key>keychain-access-groups</key><array><string>$team.$id</string></array>"
    echo '</dict></plist>'
  } >"$1"
  plutil -lint "$1" >/dev/null
}

case "$what" in
simulator)
  # Without entitlements: the simulator refuses to launch an ad-hoc signature that claims them,
  # and gives the app group's folder without them.
  codesign --force --sign - --timestamp=none "$ext"
  codesign --force --sign - --timestamp=none "$app"
  ;;
iphone)
  rm -rf "$work/Payload"
  mkdir -p "$work/Payload"
  cp -R "$app" "$work/Payload/"
  (cd "$work" && zip -qry unsigned.ipa Payload)
  mv "$work/unsigned.ipa" "$out/UwUMail-$version-unsigned.ipa"
  echo "$out/UwUMail-$version-unsigned.ipa"
  ;;
device)
  identity="$(security find-identity -v -p codesigning | awk -F'"' '/Apple Development/ { print $2; exit }')"
  test -n "$identity" || { echo "No Apple Development identity in the keychain" >&2; exit 1; }
  cp "${UWUMAIL_PROFILE:?UWUMAIL_PROFILE: the development profile of $id}" "$app/embedded.mobileprovision"
  entitlements "$work/app.plist" "$id" yes
  entitlements "$work/ext.plist" "$id.notify" no
  if [ -n "${UWUMAIL_DEV_PLAIN:-}" ]; then
    # A wildcard profile can't carry the extension's identifier; without push it does nothing.
    rm -rf "$app/PlugIns"
  else
    cp "${UWUMAIL_NOTIFY_PROFILE:?UWUMAIL_NOTIFY_PROFILE: the development profile of $id.notify}" \
      "$ext/embedded.mobileprovision"
    codesign --force --sign "$identity" --timestamp=none --generate-entitlement-der --entitlements "$work/ext.plist" "$ext"
  fi
  codesign --force --sign "$identity" --timestamp=none --generate-entitlement-der --entitlements "$work/app.plist" "$app"
  codesign --verify --deep --strict "$app"
  ;;
esac
echo "$app"
