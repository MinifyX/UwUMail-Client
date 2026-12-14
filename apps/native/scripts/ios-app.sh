#!/usr/bin/env bash
# Spike: the native app as an iOS app bundle, without an Xcode project.
#
#   apps/native/scripts/ios-app.sh simulator|device [out-dir]
#
# simulator: target/ios-native/simulator/UwUMail Native.app, ad-hoc signed, for `simctl install`.
# device:    built and signed with the first "Apple Development" identity; installing it needs a
#            provisioning profile for app.uwumail.nativespike (UWUMAIL_PROFILE=<.mobileprovision>).
set -euo pipefail
cd "$(dirname "$0")/../../.."
what="${1:?simulator or device}"
case "$what" in
simulator) triple=aarch64-apple-ios-sim platform=iPhoneSimulator ;;
device) triple=aarch64-apple-ios platform=iPhoneOS ;;
*) echo "simulator or device" >&2; exit 1 ;;
esac
out="${2:-target/ios-native/$what}"
export IPHONEOS_DEPLOYMENT_TARGET=17.0
cargo build -p uwumail-native --bin uwumail-native --release --target "$triple"
app="$out/UwUMail Native.app"
rm -rf "$app"
mkdir -p "$app"
cp "target/$triple/release/uwumail-native" "$app/uwumail-native"
cat > "$app/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleIdentifier</key><string>app.uwumail.nativespike</string>
  <key>CFBundleName</key><string>UwUMail Native</string>
  <key>CFBundleDisplayName</key><string>UwUMail Native</string>
  <key>CFBundleExecutable</key><string>uwumail-native</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>0.1.0</string>
  <key>CFBundleVersion</key><string>1</string>
  <key>CFBundleSupportedPlatforms</key><array><string>$platform</string></array>
  <key>MinimumOSVersion</key><string>$IPHONEOS_DEPLOYMENT_TARGET</string>
  <key>UIDeviceFamily</key><array><integer>1</integer><integer>2</integer></array>
  <key>UILaunchScreen</key><dict/>
  <key>UIRequiresFullScreen</key><false/>
  <key>UISupportedInterfaceOrientations</key>
  <array><string>UIInterfaceOrientationPortrait</string><string>UIInterfaceOrientationLandscapeLeft</string><string>UIInterfaceOrientationLandscapeRight</string></array>
  <!-- iOS 27 stops apps that do not adopt the scene life cycle; Slint's winit backend names this delegate. -->
  <key>UIApplicationSceneManifest</key>
  <dict>
    <key>UIApplicationSupportsMultipleScenes</key><false/>
    <key>UISceneConfigurations</key>
    <dict>
      <key>UIWindowSceneSessionRoleApplication</key>
      <array><dict>
        <key>UISceneConfigurationName</key><string>Default</string>
        <key>UISceneDelegateClassName</key><string>SlintWindowSceneDelegate</string>
      </dict></array>
    </dict>
  </dict>
</dict>
</plist>
PLIST
plutil -lint "$app/Info.plist" >/dev/null
if [ "$what" = simulator ]; then
  codesign --force --sign - --timestamp=none "$app"
else
  [ -n "${UWUMAIL_PROFILE:-}" ] && cp "$UWUMAIL_PROFILE" "$app/embedded.mobileprovision"
  identity="$(security find-identity -v -p codesigning | awk -F'"' '/Apple Development/ { print $2; exit }')"
  codesign --force --sign "$identity" --timestamp=none "$app"
fi
echo "$app"
