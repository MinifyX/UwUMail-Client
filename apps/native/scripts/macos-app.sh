#!/usr/bin/env bash
# The native app as a macOS app bundle, without Xcode or Tauri.
#
#   apps/native/scripts/macos-app.sh [--universal] [--store] [--dmg] [--out <dir>]
#
#   (none)       UwUMail.app for this Mac's processor, ad-hoc signed
#   --universal  one program for Apple chip and Intel (lipo), as the setup and the store ship it
#   --store      the Mac App Store build: no updater (--no-default-features --features store),
#                bundle ID app.uwumail, the privacy manifest, the version as three numbers.
#                Unsigned: scripts/build-mas.mjs --native builds it and signs it with the
#                store's certificate and profile (docs/app-store.md)
#   --dmg        also UwUMail-<version>-macos.dmg with the app and a link to /Applications
#   --out <dir>  where it all goes (default target/macos-native)
#
# The bundle is laid out as the Tauri app's, so it can take that one's place: bundle ID
# app.uwumail.desktop (the same Keychain items, the same default-mail setting), the program
# Contents/MacOS/uwumail-desktop (the setup's LaunchAgent and the updater look for it), installed
# by the setup to ~/Applications/UwUMail.app. The setup ships it when built with
# UWUMAIL_SETUP_PAYLOAD=<out>/UwUMail.app.
#
# UWUMAIL_BUNDLE_ID=<id> builds it under another ID, to try it next to an installed UwUMail.
# MACOS_SIGN_IDENTITY=<name or SHA-1> signs with that certificate and the hardened runtime instead
# of ad hoc.
set -euo pipefail
cd "$(dirname "$0")/../../.."

universal=0 store=0 dmg=0 out=target/macos-native
while [ $# -gt 0 ]; do
  case "$1" in
  --universal) universal=1 ;;
  --store) store=1 ;;
  --dmg) dmg=1 ;;
  --out) out="${2:?--out needs a folder}"; shift ;;
  *) echo "unknown option $1" >&2; exit 1 ;;
  esac
  shift
done
[ "$(uname -s)" = Darwin ] || { echo "macOS only" >&2; exit 1; }

native=apps/native/macos
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
# App Store Connect and CFBundleShortVersionString want three numbers: 0.13.0-beta.9 is 0.13.0.
short=${version%%-*}
build_number=${MAS_BUILD_NUMBER:-$short}
features=()
bundle_id=${UWUMAIL_BUNDLE_ID:-app.uwumail.desktop}
if [ $store = 1 ]; then
  features=(--no-default-features --features store)
  bundle_id=${UWUMAIL_BUNDLE_ID:-app.uwumail}
  # The update key has no business near a build without an updater.
  unset TAURI_SIGNING_PRIVATE_KEY TAURI_SIGNING_PRIVATE_KEY_PASSWORD
fi
export MACOSX_DEPLOYMENT_TARGET=11.0
target_dir=${CARGO_TARGET_DIR:-target}

if [ $universal = 1 ]; then
  triples=(aarch64-apple-darwin x86_64-apple-darwin)
else
  triples=("$(rustc -vV | sed -n 's/^host: //p')")
fi
binaries=()
for triple in "${triples[@]}"; do
  echo "▸ uwumail-native $version for $triple"
  cargo build -p uwumail-native --bin uwumail-native --release --locked --target "$triple" ${features[@]+"${features[@]}"}
  binaries+=("$target_dir/$triple/release/uwumail-native")
done

app="$out/UwUMail.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
if [ ${#binaries[@]} -gt 1 ]; then
  lipo -create -output "$app/Contents/MacOS/uwumail-desktop" "${binaries[@]}"
else
  cp "${binaries[0]}" "$app/Contents/MacOS/uwumail-desktop"
fi
cp "$native/icon.icns" "$app/Contents/Resources/icon.icns"

store_keys=""
if [ $store = 1 ]; then
  cp "$native/PrivacyInfo.xcprivacy" "$app/Contents/Resources/PrivacyInfo.xcprivacy"
  # UwUMail only uses TLS the way every mail app does.
  store_keys="<key>ITSAppUsesNonExemptEncryption</key><false/>"
fi
cat >"$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key><string>de</string>
  <key>CFBundleDisplayName</key><string>UwUMail</string>
  <key>CFBundleExecutable</key><string>uwumail-desktop</string>
  <key>CFBundleIconFile</key><string>icon</string>
  <key>CFBundleIdentifier</key><string>$bundle_id</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>CFBundleName</key><string>UwUMail</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$short</string>
  <key>CFBundleVersion</key><string>$build_number</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.productivity</string>
  <key>LSMinimumSystemVersion</key><string>$MACOSX_DEPLOYMENT_TARGET</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSSupportsAutomaticGraphicsSwitching</key><true/>
  <key>NSHumanReadableCopyright</key><string>UwUMail, MIT-Lizenz</string>
  <!-- UwUMail opens mailto: links; Settings or the setup make it the default mail app. -->
  <key>CFBundleURLTypes</key>
  <array>
    <dict>
      <key>CFBundleURLName</key><string>Email Address URL</string>
      <key>CFBundleURLSchemes</key><array><string>mailto</string></array>
    </dict>
  </array>
  $store_keys
</dict>
</plist>
PLIST
plutil -lint "$app/Contents/Info.plist" >/dev/null

if [ $store = 1 ]; then
  echo "✓ $app (unsigned; scripts/build-mas.mjs --native signs it)"
elif [ -n "${MACOS_SIGN_IDENTITY:-}" ]; then
  codesign --force --options runtime --timestamp --sign "$MACOS_SIGN_IDENTITY" "$app"
else
  # Apple chips run nothing unsigned: ad hoc, as the Tauri app's DMG (docs/install.md).
  codesign --force --sign - "$app"
fi
[ $store = 1 ] || codesign --verify --strict "$app"
echo "✓ $app ($(lipo -archs "$app/Contents/MacOS/uwumail-desktop"), $bundle_id $version)"

if [ $dmg = 1 ]; then
  staging=$(mktemp -d)
  trap 'rm -rf "$staging"' EXIT
  cp -R "$app" "$staging/"
  ln -s /Applications "$staging/Applications"
  image="$out/UwUMail-$version-macos.dmg"
  rm -f "$image"
  hdiutil create -quiet -volname UwUMail -srcfolder "$staging" -ov -format UDZO "$image"
  echo "✓ $image"
fi
