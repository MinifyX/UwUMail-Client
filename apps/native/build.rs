fn main() {
    // `@uwusuite`: Tokens, Ease, Type and Icons from UwUSuite Design (docs/design-export.md).
    let config = slint_build::CompilerConfiguration::new()
        .with_library_paths([("uwusuite".into(), uwu_slint::LIBRARY.into())].into());
    slint_build::compile_with_config("ui/main.slint", config).expect("ui/main.slint compiles");
    #[cfg(windows)]
    windows_program();
}

/// Windows: the icon and version Explorer, the taskbar and the setup's shortcuts show (the same
/// icon as the Tauri app), and DLLs only from System32.
#[cfg(windows)]
fn windows_program() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    // Windows resolves the DLLs the exe links against from System32 only, never from the folder
    // the exe sits in, where a planted DLL would otherwise load first (as the Tauri app does).
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
    }
    let icon = "../desktop/src-tauri/icons/icon.ico";
    println!("cargo:rerun-if-changed={icon}");
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_default();
    let mut resource = tauri_winres::WindowsResource::new();
    resource
        .set_icon(icon)
        .set("ProductName", "UwUMail")
        .set("FileDescription", "UwUMail")
        .set("CompanyName", "UwUMail")
        .set("LegalCopyright", "GPL-3.0-only")
        .set("ProductVersion", &version)
        .set("FileVersion", &version);
    if let Err(err) = resource.compile() {
        panic!("the Windows resource (icon, version) didn't compile: {err}");
    }
}
