// No console window next to UwUMail on Windows in release builds (as the Tauri app).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> Result<(), Box<dyn std::error::Error>> {
    uwumail_native::run()
}
