#!/usr/bin/env bash
# Spike: the native app as an Android APK (arm64), without Gradle: the Rust library for the
# NativeActivity plus the Java helper for the body's WebView, signed with the debug key.
#
#   apps/native/scripts/android-apk.sh [out-dir]
#
# Needs ANDROID_HOME (or ~/Library/Android/sdk) with an NDK, build-tools and a platform, and a JDK
# (JAVA_HOME; Android Studio's jbr will do).
set -euo pipefail
cd "$(dirname "$0")/../../.."
root="$PWD"
sdk="${ANDROID_HOME:-$HOME/Library/Android/sdk}"
ndk="${ANDROID_NDK_HOME:-$(ls -d "$sdk"/ndk/* | sort -V | tail -1)}"
tools="$(ls -d "$sdk"/build-tools/* | sort -V | tail -1)"
platform="$(ls -d "$sdk"/platforms/android-* | sort -V | tail -1)"
export JAVA_HOME="${JAVA_HOME:-/Applications/Android Studio.app/Contents/jbr/Contents/Home}"
host="$(ls "$ndk/toolchains/llvm/prebuilt" | head -1)"
llvm="$ndk/toolchains/llvm/prebuilt/$host/bin"
api=26
out="${1:-target/android-native}"
work="$out/work"
rm -rf "$work"
mkdir -p "$work/classes" "$work/dex" "$work/apk/lib/arm64-v8a"

export CC_aarch64_linux_android="$llvm/aarch64-linux-android$api-clang"
export AR_aarch64_linux_android="$llvm/llvm-ar"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$CC_aarch64_linux_android"
# Skia (prebuilt, through Slint's Android backend) needs libc++, from NDK 30 on (__hash_memory);
# linked in statically, nothing extra goes into the APK.
export CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS="-Clink-arg=-lc++_static -Clink-arg=-lc++abi"
cargo build -p uwumail-native --lib --release --target aarch64-linux-android
cp target/aarch64-linux-android/release/libuwumail_native.so "$work/apk/lib/arm64-v8a/"
"$llvm/llvm-strip" --strip-debug "$work/apk/lib/arm64-v8a/libuwumail_native.so"

"$JAVA_HOME/bin/javac" --release 17 -classpath "$platform/android.jar" -d "$work/classes" \
    $(find apps/native/android/java -name '*.java')
"$tools/d8" --min-api "$api" --lib "$platform/android.jar" --output "$work/dex" $(find "$work/classes" -name '*.class')
cp "$work/dex/classes.dex" "$work/apk/"

"$tools/aapt2" link -o "$work/base.apk" --manifest apps/native/android/AndroidManifest.xml -I "$platform/android.jar"
(cd "$work/apk" && zip -qr "$root/$work/base.apk" classes.dex lib)
"$tools/zipalign" -f -P 16 4 "$work/base.apk" "$work/aligned.apk"

keystore="${UWUMAIL_KEYSTORE:-$HOME/.android/debug.keystore}"
if [ ! -f "$keystore" ]; then
    mkdir -p "$(dirname "$keystore")"
    "$JAVA_HOME/bin/keytool" -genkeypair -keystore "$keystore" -storepass android -alias androiddebugkey \
        -keypass android -keyalg RSA -validity 10000 -dname "CN=Android Debug,O=Android,C=US" >/dev/null
fi
apk="$out/uwumail-native.apk"
"$tools/apksigner" sign --ks "$keystore" --ks-pass pass:android --ks-key-alias androiddebugkey --out "$apk" "$work/aligned.apk"
echo "$apk"
