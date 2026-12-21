fn main() {
    // Windows resolves the DLLs the exe links against from System32 only, never from the
    // folder the exe sits in (where a planted DLL would otherwise load first).
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc")
    {
        println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
    }
    // `self_update`: a computer's copy with its own updater (feature `self-update`, the default).
    // Phones and the Mac App Store build have none (Cargo.toml, docs/app-store.md).
    println!("cargo::rustc-check-cfg=cfg(self_update)");
    let target = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if std::env::var_os("CARGO_FEATURE_SELF_UPDATE").is_some() && !matches!(target.as_str(), "android" | "ios") {
        println!("cargo:rustc-cfg=self_update");
    }
    // `apple_push`: new mail through Apple's push service and UwUPush Relay (apple_push.rs): the
    // iPhone app and the Mac App Store build, the ones signed with the push entitlement.
    println!("cargo::rustc-check-cfg=cfg(apple_push)");
    if target == "ios" || (target == "macos" && std::env::var_os("CARGO_FEATURE_STORE").is_some()) {
        println!("cargo:rustc-cfg=apple_push");
    }
    // The iPhone's Swift functions (apple/PrmApp/SpaceCapture.swift, src/ios_space.rs) are only
    // in the app Xcode links around the staticlib; the cdylib nobody uses may leave them open.
    if target == "ios" {
        for symbol in ["uwu_dictate", "uwu_dictate_stop", "uwu_dictation_available", "uwu_space_widgets_reload"] {
            println!("cargo:rustc-cdylib-link-arg=-Wl,-U,_{symbol}");
        }
    }
    tauri_build::build()
}
