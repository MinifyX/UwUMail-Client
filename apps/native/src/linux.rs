//! The Linux desktop: one UwUMail at a time (a second start hands its `mailto:` link to the first
//! over D-Bus), the tray icon that keeps UwUMail running with its window closed, and new-mail
//! notifications that replace each other, as the Tauri app does them (`mail_notifications.rs`).

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

use slint::ComponentHandle;
use zbus::zvariant::Value;

use crate::AppWindow;

/// The name of the .desktop file, the icon and the window's class (`linux/`), so the desktop
/// puts window, notifications and launcher together.
pub const APP_ID: &str = "uwumail-native";

/// Gives the window `APP_ID` as its class (X11) and app id (Wayland). Before the first window.
pub fn name_window() {
    let selected = slint::BackendSelector::new()
        .with_winit_window_attributes_hook(|attributes| {
            // The X11 and the Wayland setter write the same field.
            use slint::winit_030::winit::platform::x11::WindowAttributesExtX11;
            attributes.with_name(APP_ID, APP_ID)
        })
        .select();
    if let Err(err) = selected {
        crate::body::log(&format!("window class not set: {err}"));
    }
}

/// The name the running UwUMail holds on the session bus, its object and interface.
const NAME: &str = "app.uwumail.native";
const PATH: &str = "/app/uwumail/native";
const INTERFACE: &str = "app.uwumail.native.Door";

/// The bus connection that holds the name; dropping it lets the next start be the first.
pub struct Instance(#[allow(dead_code)] Option<zbus::blocking::Connection>);

/// What a second start does: hand its arguments to the first one and quit.
pub enum Start {
    First(Instance),
    HandedOver,
}

struct Door;

#[zbus::interface(name = "app.uwumail.native.Door")]
impl Door {
    /// A second start's arguments (`mailto:` links among them), for the window on the event loop.
    fn activate(&self, args: Vec<String>) {
        if let Err(err) = slint::invoke_from_event_loop(move || deliver(args)) {
            crate::body::log(&format!("second start lost: {err}"));
        }
    }
}

/// Takes the bus name, or hands `args` to the UwUMail that has it. Without a session bus every
/// start is the first.
pub fn claim(args: Vec<String>) -> Start {
    use zbus::fdo::{RequestNameFlags, RequestNameReply};
    let built =
        zbus::blocking::connection::Builder::session().and_then(|b| b.serve_at(PATH, Door)).and_then(|b| b.build());
    let connection = match built {
        Ok(connection) => connection,
        Err(err) => {
            crate::body::log(&format!("no session bus: {err}"));
            return Start::First(Instance(None));
        }
    };
    // The builder's own name request doesn't say when another UwUMail has it; this does.
    match connection.request_name_with_flags(NAME, RequestNameFlags::DoNotQueue.into()) {
        Ok(RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner) => Start::First(Instance(Some(connection))),
        // `Exists` by the spec; zbus reports it as an error.
        Ok(_) | Err(zbus::Error::NameTaken) => match hand_over(&connection, args) {
            Ok(()) => Start::HandedOver,
            Err(err) => {
                crate::body::log(&format!("couldn't reach the running UwUMail: {err}"));
                Start::First(Instance(None))
            }
        },
        Err(err) => {
            crate::body::log(&format!("bus name not taken: {err}"));
            Start::First(Instance(None))
        }
    }
}

fn hand_over(connection: &zbus::blocking::Connection, args: Vec<String>) -> zbus::Result<()> {
    connection.call_method(Some(NAME), PATH, Some(INTERFACE), "Activate", &(args,))?;
    Ok(())
}

type ArgsHandler = Box<dyn Fn(Vec<String>)>;

thread_local! {
    static ON_ARGS: RefCell<Option<ArgsHandler>> = RefCell::new(None);
    /// Arguments that came before the window was ready.
    static WAITING: RefCell<Vec<Vec<String>>> = const { RefCell::new(Vec::new()) };
}

/// What to do with a second start's arguments; ones that came earlier are handed over now.
pub fn on_args(handle: impl Fn(Vec<String>) + 'static) {
    for args in WAITING.take() {
        handle(args);
    }
    ON_ARGS.set(Some(Box::new(handle)));
}

fn deliver(args: Vec<String>) {
    ON_ARGS.with_borrow(|handle| match handle {
        Some(handle) => handle(args),
        None => WAITING.with_borrow_mut(|waiting| waiting.push(args)),
    });
}

thread_local! {
    /// The tray's menu, for the update entry, and the update it would install.
    static MENU: RefCell<Option<tray_icon::menu::Menu>> = const { RefCell::new(None) };
    static UPDATE: RefCell<Option<crate::updates::Ready>> = const { RefCell::new(None) };
}

/// Set when an installed update wants UwUMail started again once it has quit.
static RESTART: AtomicBool = AtomicBool::new(false);

/// The tray icon with "Open" and "Quit" (and "Update" once one is ready). `None` where there is no
/// tray (no libappindicator).
pub fn tray(ui: &AppWindow) -> Option<tray_icon::TrayIcon> {
    use tray_icon::menu::{Menu, MenuEvent, MenuItem};
    let menu = Menu::new();
    let open = MenuItem::with_id("open", "UwUMail öffnen", true, None);
    let quit = MenuItem::with_id("quit", "Beenden", true, None);
    menu.append_items(&[&open, &quit]).ok()?;
    let picture = image::load_from_memory(include_bytes!("../../desktop/src-tauri/icons/tray.png")).ok()?.into_rgba8();
    let (width, height) = picture.dimensions();
    let icon = tray_icon::Icon::from_rgba(picture.into_raw(), width, height).ok()?;
    let tray = tray_icon::TrayIconBuilder::new()
        .with_menu(Box::new(menu.clone()))
        .with_tooltip("UwUMail")
        .with_icon(icon)
        .build();
    let tray = match tray {
        Ok(tray) => tray,
        Err(err) => {
            crate::body::log(&format!("no tray icon: {err}"));
            return None;
        }
    };
    MENU.set(Some(menu));
    let weak = ui.as_weak();
    // GTK calls this while the body pumps it, on the event loop's thread; the window is reached
    // through the loop all the same.
    MenuEvent::set_event_handler(Some(move |event: MenuEvent| match event.id.as_ref() {
        "open" => {
            let _ = weak.upgrade_in_event_loop(|ui| bring_up(&ui));
        }
        "update" => {
            let _ = slint::invoke_from_event_loop(install_update);
        }
        _ => {
            let _ = slint::invoke_from_event_loop(|| {
                let _ = slint::quit_event_loop();
            });
        }
    }));
    crate::updates::watch(|ready| {
        let _ = slint::invoke_from_event_loop(move || offer_update(ready));
    });
    Some(tray)
}

/// Puts "Update to <version>" at the top of the tray menu and says so once.
fn offer_update(ready: crate::updates::Ready) {
    use tray_icon::menu::MenuItem;
    let text = format!("Update auf {} installieren", ready.version);
    MENU.with_borrow(|menu| {
        let Some(menu) = menu else { return };
        if let Some(item) =
            menu.items().first().and_then(|item| item.as_menuitem()).filter(|item| item.id() == "update")
        {
            item.set_text(&text);
        } else {
            let _ = menu.prepend(&MenuItem::with_id("update", &text, true, None));
        }
    });
    let body = format!("UwUMail {} ist da. Installieren kannst du es über das Symbol in der Leiste.", ready.version);
    UPDATE.set(Some(ready));
    std::thread::spawn(move || {
        let _ = notify("update", "Update bereit", &notifications_escape(&body));
    });
}

fn notifications_escape(text: &str) -> String {
    uwumail_core::notify::markup_escape(text)
}

/// Installs the offered update (the password window may take a while) and restarts UwUMail.
fn install_update() {
    let Some(ready) = UPDATE.take() else { return };
    std::thread::spawn(move || match crate::updates::install(&ready) {
        Ok(()) => {
            RESTART.store(true, Ordering::Relaxed);
            let _ = slint::invoke_from_event_loop(|| {
                let _ = slint::quit_event_loop();
            });
        }
        Err(err) => {
            crate::body::log(&format!("update: {err}"));
            let _ = notify("update", "Update nicht installiert", &notifications_escape(&err));
            let _ = slint::invoke_from_event_loop(move || UPDATE.set(Some(ready)));
        }
    });
}

/// After the event loop: starts the updated UwUMail when an update asked for it. `instance` is
/// let go first, so the new one doesn't hand over to this one.
pub fn restart_if_updated(instance: Option<Instance>) {
    drop(instance);
    if !RESTART.load(Ordering::Relaxed) {
        return;
    }
    // The package replaced the program; /proc/self/exe then reads "<path> (deleted)".
    let exe = std::env::current_exe().map(|exe| {
        let text = exe.to_string_lossy();
        std::path::PathBuf::from(text.strip_suffix(" (deleted)").unwrap_or(&text))
    });
    if let Err(err) = exe.and_then(|exe| std::process::Command::new(exe).spawn()) {
        crate::body::log(&format!("not restarted: {err}"));
    }
}

/// Shows the window (closed to the tray, or behind others) in front.
pub fn bring_up(ui: &AppWindow) {
    if let Err(err) = ui.show() {
        crate::body::log(&format!("window not shown: {err}"));
    }
    use slint::winit_030::WinitWindowAccessor;
    ui.window().with_winit_window(|window| window.focus_window());
    crate::notifications::looked_at();
}

/// Whether the window is on screen and has the keyboard.
pub fn focused(ui: &AppWindow) -> bool {
    use slint::winit_030::WinitWindowAccessor;
    ui.window().is_visible() && ui.window().with_winit_window(|window| window.has_focus()).unwrap_or(false)
}

/// The id the notification server gave each place's notification, to replace it.
static SHOWN: Mutex<Option<HashMap<String, u32>>> = Mutex::new(None);
/// One connection for as long as UwUMail runs: GNOME takes all of an app's notifications away
/// once the connection that sent its first one is gone.
static BUS: Mutex<Option<zbus::blocking::Connection>> = Mutex::new(None);

pub fn forget_notifications() {
    *SHOWN.lock().unwrap_or_else(PoisonError::into_inner) = None;
}

/// Shows the notification of `place` in place of the one it showed before. Blocks on the bus: call
/// it off the event loop. `body` must be markup-escaped (the server may read it as markup).
pub fn notify(place: &str, title: &str, body: &str) -> zbus::Result<()> {
    // Held for the whole call, so two notifications of one place never both come out new.
    let mut bus = BUS.lock().unwrap_or_else(PoisonError::into_inner);
    let connection = match bus.as_ref() {
        Some(connection) => connection.clone(),
        None => bus.insert(zbus::blocking::Connection::session()?).clone(),
    };
    let earlier = SHOWN
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .and_then(|shown| shown.get(place).copied())
        .unwrap_or(0);
    let hints = HashMap::from([("desktop-entry", Value::from(APP_ID))]);
    let id: u32 = connection
        .call_method(
            Some("org.freedesktop.Notifications"),
            "/org/freedesktop/Notifications",
            Some("org.freedesktop.Notifications"),
            "Notify",
            &("UwUMail", earlier, APP_ID, title, body, Vec::<&str>::new(), hints, -1_i32),
        )?
        .body()
        .deserialize()?;
    SHOWN.lock().unwrap_or_else(PoisonError::into_inner).get_or_insert_default().insert(place.to_string(), id);
    Ok(())
}
