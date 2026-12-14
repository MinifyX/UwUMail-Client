//! Windows: UwUMail as a program that lives in the background, as the Tauri app does
//! (apps/desktop/src-tauri/src/background.rs, desktop.rs, mail_notifications.rs, updates.rs).
//!
//! - One UwUMail at a time (`single`): a second start, from a shortcut or a clicked `mailto:` link,
//!   hands its arguments to the first one and quits.
//! - The tray icon (`tray`): a click brings the window back, its menu opens it, looks for mail,
//!   installs a waiting update and quits. Closing the window only hides it.
//! - `--autostart` (the setup's "start with Windows", a `Run` value) starts hidden in the tray.
//! - New mail rings with a toast per account that the next mail replaces (`toast`).
//! - Signed updates (`updates`): the setup of a newer version is downloaded quietly, checked
//!   against the release key and installed on the next start or from the tray.
//!
//! The setup (apps/setup) installs this program as `UwUMail.exe` with the Start menu entry
//! "UwU Mail", the app id `app.uwumail.desktop`, the `Run` value and the `mailto:` handler, the
//! same way it installs the Tauri app (`node scripts/build-setup.mjs --native`).
//!
//! Everything the tray, the toasts and a second start report reaches the window's thread as a
//! [`Signal`] through Slint's event loop.

mod single;
mod toast;
mod tray;
pub mod updates;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use slint::ComponentHandle;
use uwumail_core::mailto::{self, MailtoDraft};

use crate::AppWindow;
use crate::engine::Online;

/// Started by Windows at sign-in: stay in the tray until someone asks.
pub const AUTOSTART_FLAG: &str = "--autostart";
/// The app id of the setup's Start menu shortcut, which Windows needs to show toasts and to group
/// the taskbar button with the pinned shortcut. The same as the Tauri app's.
pub const APP_ID: &str = "app.uwumail.desktop";
/// The name the setup installs the program under (apps/setup/src-tauri/src/install.rs).
const INSTALLED_EXE: &str = "UwUMail.exe";

/// What reaches the window's thread from the tray, a toast or another start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Signal {
    /// UwUMail was started again with these arguments.
    Started(Vec<String>),
    /// Bring the window back (tray click, "Open UwUMail", a clicked toast).
    Open,
    /// "Check for new mail".
    Sync,
    /// "Quit UwUMail".
    Quit,
    /// A newer version waits (its number).
    UpdateReady(String),
    /// "Restart and update".
    InstallUpdate,
}

/// How this start began.
pub struct Start {
    /// Started by Windows at sign-in: the window stays hidden.
    pub autostart: bool,
    /// The `mailto:` link UwUMail was started for.
    pub mailto: Option<MailtoDraft>,
}

/// What the window does for the shell.
pub struct Hooks {
    /// Look for new mail now.
    pub sync: Box<dyn Fn()>,
    /// A short line in the window's own toast.
    pub say: Box<dyn Fn(&str)>,
    /// Open a new mail from a `mailto:` link.
    pub mailto: Box<dyn Fn(MailtoDraft)>,
}

/// Keeps the tray icon and the toasts' follower alive for as long as UwUMail runs.
pub struct Shell {
    _tray: Option<Rc<tray::Tray>>,
    _toasts: Option<slint::JoinHandle<()>>,
}

thread_local! {
    /// Where signals go on the window's thread; until [`attach`], they wait.
    static RECEIVER: RefCell<Receiver> = const { RefCell::new(Receiver::Waiting(Vec::new())) };
}

enum Receiver {
    Waiting(Vec<Signal>),
    Ready(Rc<dyn Fn(Signal)>),
}

/// Signals sent before Slint's event loop existed (a second start right after the first one).
static EARLY: std::sync::Mutex<Vec<Signal>> = std::sync::Mutex::new(Vec::new());

/// Sends `signal` to the window's thread, from any thread.
pub fn send(signal: Signal) {
    let copy = signal.clone();
    if slint::invoke_from_event_loop(move || deliver(signal)).is_err() {
        EARLY.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(copy);
    }
}

fn deliver(signal: Signal) {
    let ready = RECEIVER.with(|receiver| match &mut *receiver.borrow_mut() {
        Receiver::Waiting(waiting) => {
            waiting.push(signal.clone());
            None
        }
        Receiver::Ready(handle) => Some(handle.clone()),
    });
    // Called outside the borrow: a handler may well send again.
    if let Some(handle) = ready {
        handle(signal);
    }
}

/// Whether this is the program the setup installed (and so updates itself and has an app id),
/// not a build started from `target`.
pub fn installed() -> bool {
    !cfg!(debug_assertions)
        && std::env::current_exe()
            .ok()
            .and_then(|exe| exe.file_name().map(|name| name.to_string_lossy().eq_ignore_ascii_case(INSTALLED_EXE)))
            .unwrap_or(false)
}

/// Called first thing. `None` when this start is over: another UwUMail took its arguments, or the
/// setup of a waiting update takes over.
pub fn before_start() -> Option<Start> {
    restrict_dll_search();
    let args: Vec<String> = std::env::args().collect();
    if !single::claim(&args) {
        return None;
    }
    if updates::apply_pending_on_start() {
        return None;
    }
    if installed() {
        set_app_id();
    }
    Some(Start { autostart: args.iter().any(|arg| arg == AUTOSTART_FLAG), mailto: mailto::from_args(&args) })
}

/// DLLs loaded by name at runtime come from System32 only, never the install folder or PATH: the
/// runtime side of `/DEPENDENTLOADFLAG` (build.rs), as in the Tauri app and the setup.
fn restrict_dll_search() {
    use windows_sys::Win32::System::LibraryLoader::{LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories};
    // SAFETY: takes flags only.
    unsafe {
        SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32);
    }
}

/// The taskbar button belongs to the Start menu shortcut, which carries the same id.
fn set_app_id() {
    use windows_sys::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
    let id: Vec<u16> = APP_ID.encode_utf16().chain(Some(0)).collect();
    // SAFETY: a NUL-terminated string that lives through the call.
    unsafe {
        SetCurrentProcessExplicitAppUserModelID(id.as_ptr());
    }
}

/// Puts the window in the background's hands: the tray, closing to the tray, toasts for new mail,
/// later starts and updates.
pub fn attach(ui: &AppWindow, online: Option<Arc<Online>>, hooks: Hooks) -> Shell {
    let tray = match tray::Tray::new() {
        Ok(tray) => Some(Rc::new(tray)),
        Err(err) => {
            crate::body::log(&format!("no tray icon: {err}"));
            None
        }
    };
    // With a tray icon, closing the window only hides it (the Tauri app's "keep running in the
    // background", on by default). Without one nothing would bring it back, so UwUMail quits.
    let in_tray = tray.is_some();
    ui.window().on_close_requested(move || {
        if !in_tray {
            let _ = slint::quit_event_loop();
        }
        slint::CloseRequestResponse::HideWindow
    });

    let weak = ui.as_weak();
    let menu = tray.clone();
    let handle: Rc<dyn Fn(Signal)> = Rc::new(move |signal| match signal {
        Signal::Started(args) => match mailto::from_args(&args) {
            Some(draft) => {
                show(&weak);
                (hooks.mailto)(draft);
            }
            None if !args.iter().any(|arg| arg == AUTOSTART_FLAG) => show(&weak),
            None => {}
        },
        Signal::Open => show(&weak),
        Signal::Sync => (hooks.sync)(),
        Signal::Quit => {
            let _ = slint::quit_event_loop();
        }
        Signal::UpdateReady(version) => {
            if let Some(tray) = &menu {
                tray.update_ready(&version);
            }
            (hooks.say)(&format!("UwUMail {version} ist bereit und kommt beim nächsten Start."));
        }
        Signal::InstallUpdate => match updates::install_now() {
            Ok(()) => {
                let _ = slint::quit_event_loop();
            }
            Err(err) => (hooks.say)(&err),
        },
    });
    let waiting =
        RECEIVER.with(|receiver| match std::mem::replace(&mut *receiver.borrow_mut(), Receiver::Ready(handle)) {
            Receiver::Waiting(waiting) => waiting,
            Receiver::Ready(_) => Vec::new(),
        });
    let early = std::mem::take(&mut *EARLY.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
    for signal in early.into_iter().chain(waiting) {
        deliver(signal);
    }

    let toasts = online.and_then(|online| toast::follow(ui, online));
    updates::start();
    Shell { _tray: tray, _toasts: toasts }
}

/// Brings the window back to the front.
pub fn show(weak: &slint::Weak<AppWindow>) {
    let Some(ui) = weak.upgrade() else { return };
    if let Err(err) = ui.show() {
        crate::body::log(&format!("the window didn't show: {err}"));
    }
    use slint::winit_030::WinitWindowAccessor;
    ui.window().with_winit_window(|window| {
        window.set_minimized(false);
        window.focus_window();
    });
    toast::looked_at();
}

/// Whether the window is on screen and has the focus (then new mail doesn't ring).
pub fn looked_at(ui: &AppWindow) -> bool {
    use slint::winit_030::WinitWindowAccessor;
    ui.window().is_visible() && ui.window().with_winit_window(|window| window.has_focus()).unwrap_or(false)
}
