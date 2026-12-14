//! iPhone and iPad around the window: the app's own data folder, the background refresh, the
//! notifications for new mail and the pushes through Apple (APNs and UwUPush Relay), as the Tauri
//! app had them (apps/desktop/src-tauri/src/ios*.rs, apple_push.rs; docs/ios.md, docs/apple-push.md).
//!
//! - [`before_launch`] runs in `run()` before the event loop, which is before UIKit finishes
//!   launching: the background task's handler and the notification center's delegate have to be
//!   in place by then, or iOS ends the app (the task) or loses the tap that launched it.
//! - [`after_launch`] runs on the event loop's first turn, when UIKit and the app delegate exist:
//!   asking for the APNs token and for permission to notify.
//!
//! The app is `app.uwumail`, the bundle the Tauri app ships as, so it replaces that app in place:
//! the same container, the same data folder ([`data_dir`]) and the same keychain items.

mod notify;
mod push;
mod refresh;

use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use crate::engine::Online;

/// The engine, when the mail is on servers; set once, before launch.
static ONLINE: OnceLock<Arc<Online>> = OnceLock::new();

fn online() -> Option<&'static Arc<Online>> {
    ONLINE.get()
}

/// Where the Tauri app kept its data (Tauri's `app_data_dir`: Application Support named after the
/// app's identifier), and where the native app keeps it.
pub fn data_dir() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(PathBuf::from(home).join("Library/Application Support/app.uwumail"))
}

/// Before UIKit finishes launching: see the module's text.
pub fn before_launch(online: Option<Arc<Online>>) {
    if let Some(online) = online {
        let _ = ONLINE.set(online);
    }
    refresh::register();
    notify::register();
}

/// On the event loop's first turn. `open` opens a conversation by its id: for the notification
/// that launched the app, and for every one tapped later.
pub fn after_launch(open: impl Fn(String) + 'static) {
    notify::ask_permission();
    notify::on_tap(open);
    push::register();
}

/// Whether UwUMail is the app in front (nothing rings then).
pub fn in_foreground() -> bool {
    refresh::in_foreground()
}
