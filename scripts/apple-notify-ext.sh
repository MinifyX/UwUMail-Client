#!/usr/bin/env bash
# Builds UwUMail's notification service extension (apps/desktop/src-tauri/apple/NotificationService)
# with swiftc and puts it into an app that is already built, unsigned: the iPhone and simulator
# apps of scripts/ios-build.sh and the Mac App Store app of scripts/build-mas.mjs. Signing it is
# for scripts/ios-sign.sh and build-mas.mjs --sign, like the app itself.
#
# No Xcode project: the iPhone's is generated on every run (`tauri ios init`) and the Mac build
# has none. An extension is a small program whose entry is Foundation's NSExtensionMain, its
# Info.plist and its strings — all of which swiftc and a few lines here can make.
#
# Usage: scripts/apple-notify-ext.sh <iphone|simulator|mac> <UwUMail.app>
set -euo pipefail

kind="$1"
app="$2"
src="$(cd "$(dirname "$0")/.." && pwd)/apps/desktop/src-tauri/apple/NotificationService"
name="UwUMailNotify"
id="app.uwumail.notify"

case "$kind" in
  iphone) sdk=iphoneos; targets=(arm64-apple-ios17.0); platform=iPhoneOS ;;
  simulator) sdk=iphonesimulator; targets=(arm64-apple-ios17.0-simulator); platform=iPhoneSimulator ;;
  mac) sdk=macosx; targets=(arm64-apple-macos11.0 x86_64-apple-macos11.0); platform=MacOSX ;;
  *) echo "Usage: $0 <iphone|simulator|mac> <UwUMail.app>" >&2; exit 2 ;;
esac

if [ "$kind" = mac ]; then
  app_info="$app/Contents/Info.plist"
  ext="$app/Contents/PlugIns/$name.appex"
  exe_dir="$ext/Contents/MacOS"
  res_dir="$ext/Contents/Resources"
  info="$ext/Contents/Info.plist"
else
  app_info="$app/Info.plist"
  ext="$app/PlugIns/$name.appex"
  exe_dir="$ext"
  res_dir="$ext"
  info="$ext/Info.plist"
fi
test -f "$app_info" || { echo "::error::No app at $app"; exit 1; }

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
sdk_path="$(xcrun --sdk "$sdk" --show-sdk-path)"
slices=()
for target in "${targets[@]}"; do
  xcrun swiftc -O -target "$target" -sdk "$sdk_path" \
    -module-name "$name" -parse-as-library -application-extension \
    -Xlinker -e -Xlinker _NSExtensionMain \
    "$src/NotificationService.swift" "$src/PushStore.swift" "$src/WebPush.swift" \
    -o "$work/$name-$target"
  slices+=("$work/$name-$target")
done

rm -rf "$ext"
mkdir -p "$exe_dir" "$res_dir"
lipo -create "${slices[@]}" -output "$exe_dir/$name"
cp -R "$src/de.lproj" "$src/en.lproj" "$res_dir/"

# The Info.plist with what Xcode would fill in, the version and the SDK keys taken from the app.
read_key() { /usr/libexec/PlistBuddy -c "Print :$1" "$app_info" 2>/dev/null || true; }
version="$(read_key CFBundleShortVersionString)"
build="$(read_key CFBundleVersion)"
sed -e "s/\$(EXECUTABLE_NAME)/$name/" -e "s/\$(PRODUCT_BUNDLE_IDENTIFIER)/$id/" \
  -e "s/\$(PRODUCT_NAME)/$name/" -e "s/\$(PRODUCT_MODULE_NAME)/$name/" \
  -e "s/\$(MARKETING_VERSION)/$version/" -e "s/\$(CURRENT_PROJECT_VERSION)/$build/" \
  "$src/Info.plist" >"$info"
pb() { /usr/libexec/PlistBuddy -c "$1" "$info" >/dev/null; }
pb "Add :CFBundleSupportedPlatforms array"
pb "Add :CFBundleSupportedPlatforms:0 string $platform"
for key in DTPlatformName DTPlatformVersion DTPlatformBuild DTSDKName DTSDKBuild DTXcode DTXcodeBuild DTCompiler BuildMachineOSBuild; do
  value="$(read_key "$key")"
  [ -n "$value" ] && pb "Add :$key string $value"
done
if [ "$kind" = mac ]; then
  pb "Add :LSMinimumSystemVersion string 11.0"
else
  pb "Add :MinimumOSVersion string 17.0"
  pb "Add :UIDeviceFamily array"
  pb "Add :UIDeviceFamily:0 integer 1"
  pb "Add :UIDeviceFamily:1 integer 2"
  # App Store rejects a 64-bit extension without it (ITMS 90502).
  pb "Add :UIRequiredDeviceCapabilities array"
  pb "Add :UIRequiredDeviceCapabilities:0 string arm64"
fi
plutil -lint "$info" >/dev/null
echo "Notification extension: $ext ($(lipo -archs "$exe_dir/$name"), $id $version ($build))"
