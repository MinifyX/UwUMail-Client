//! The tray icon: a click brings the window back, the right button opens the menu (as in the
//! Tauri app, background.rs there). The menu also offers a waiting update.

use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use super::Signal;

/// The colour symbol drawn for 16–32 px, the Tauri app's (`uwu-icons --tray`, docs/design.md).
const ICON: &[u8] = include_bytes!("../../../desktop/src-tauri/icons/tray.png");

pub struct Tray {
    _icon: TrayIcon,
    update: MenuItem,
    german: bool,
}

struct Labels {
    open: &'static str,
    sync: &'static str,
    update: &'static str,
    quit: &'static str,
}

fn labels(german: bool) -> Labels {
    if german {
        Labels {
            open: "UwUMail öffnen",
            sync: "Nach neuen Mails sehen",
            update: "Neu starten und aktualisieren",
            quit: "UwUMail beenden",
        }
    } else {
        Labels { open: "Open UwUMail", sync: "Check for new mail", update: "Restart to update", quit: "Quit UwUMail" }
    }
}

fn german() -> bool {
    sys_locale::get_locale().is_some_and(|locale| locale.to_ascii_lowercase().starts_with("de"))
}

fn icon() -> Result<Icon, String> {
    let picture = image::load_from_memory(ICON).map_err(|e| e.to_string())?.into_rgba8();
    let (width, height) = picture.dimensions();
    Icon::from_rgba(picture.into_raw(), width, height).map_err(|e| e.to_string())
}

impl Tray {
    /// Made on the window's thread, whose event loop also pumps the icon's messages.
    pub fn new() -> Result<Self, String> {
        let german = german();
        let text = labels(german);
        let open = MenuItem::with_id("open", text.open, true, None);
        let sync = MenuItem::with_id("sync", text.sync, true, None);
        // Shown greyed out until an update waits.
        let update = MenuItem::with_id("update", text.update, false, None);
        let quit = MenuItem::with_id("quit", text.quit, true, None);
        let menu = Menu::new();
        menu.append_items(&[&open, &sync, &update, &PredefinedMenuItem::separator(), &quit])
            .map_err(|e| e.to_string())?;
        MenuEvent::set_event_handler(Some(|event: MenuEvent| {
            let signal = match event.id().as_ref() {
                "open" => Signal::Open,
                "sync" => Signal::Sync,
                "update" => Signal::InstallUpdate,
                "quit" => Signal::Quit,
                _ => return,
            };
            super::send(signal);
        }));
        TrayIconEvent::set_event_handler(Some(|event: TrayIconEvent| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                super::send(Signal::Open);
            }
        }));
        let icon = TrayIconBuilder::new()
            .with_tooltip("UwUMail")
            .with_icon(icon()?)
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Self { _icon: icon, update, german })
    }

    /// An update waits: the menu offers it with its number.
    pub fn update_ready(&self, version: &str) {
        let text = if self.german {
            format!("Neu starten und auf {version} aktualisieren")
        } else {
            format!("Restart to update to {version}")
        };
        self.update.set_text(text);
        self.update.set_enabled(true);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_tray_icon_decodes() {
        let icon = image::load_from_memory(super::ICON).unwrap();
        assert!(icon.width() >= 16 && icon.width() <= 64);
    }
}
