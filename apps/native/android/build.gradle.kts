// The Android shell of the native app: one NativeActivity for the Slint window, plus the same
// services, receivers and push connector as the Tauri app. The Rust library comes in through
// app/src/main/jniLibs (scripts/android.sh builds it before Gradle runs). AGP 9 compiles the
// Kotlin itself.
plugins {
    id("com.android.application") version "9.4.1" apply false
}
