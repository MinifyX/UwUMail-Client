//! What reaches the app from outside its window: the menu bar and the Dock (macOS), a `mailto:`
//! link handed over by the system, a click on a notification, a finished update. Each arrives as a
//! [`Command`] on Slint's event loop, from any thread, and `lib.rs` carries it out on the page.

// Only macOS sends most of them so far (the store build no update ones); elsewhere the page has
// its own buttons.
#![cfg_attr(any(not(target_os = "macos"), not(feature = "self-update")), allow(dead_code))]

use std::cell::RefCell;
use std::rc::Rc;

/// Something the app is asked to do from outside its window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Bring the window back (Dock icon, menu bar icon, a notification).
    Show,
    /// A page of the bar: 0 mail, 1 calendar, 2 contacts, 3 assistant, 4 settings.
    Section(i32),
    NewMail,
    Reply,
    ReplyAll,
    Forward,
    /// A mail action of the page by name (`archive`, `delete`, `unread`, `flag`, `spam`, ...).
    Action(&'static str),
    /// A place of its own: `inbox`, `sent`, `drafts`, `flagged` (as `g i`, `g s` …).
    Go(&'static str),
    Refresh,
    Search,
    Shortcuts,
    /// A web page of UwUMail's (help, release notes).
    Open(&'static str),
    /// A `mailto:` link opened with UwUMail.
    Mailto(String),
    CheckUpdates,
    /// A short message for the toast.
    Notice(String),
    /// An update was downloaded and waits (its version).
    UpdateReady(String),
    InstallUpdate,
    Quit,
}

type Handler = Rc<dyn Fn(Command)>;

thread_local! {
    static HANDLER: RefCell<Option<Handler>> = const { RefCell::new(None) };
}

/// Who carries out the commands; set once the window is up.
pub fn set_handler(handler: impl Fn(Command) + 'static) {
    HANDLER.with(|slot| *slot.borrow_mut() = Some(Rc::new(handler)));
}

/// Hands `command` to the event loop, from any thread. Never runs it right away, so whoever sends
/// it (an AppKit callback, the updater) holds nothing the page needs.
pub fn send(command: Command) {
    let sent = slint::invoke_from_event_loop(move || {
        let handler = HANDLER.with(|slot| slot.borrow().clone());
        if let Some(handler) = handler {
            handler(command);
        }
    });
    if let Err(err) = sent {
        crate::body::log(&format!("no event loop for a command: {err}"));
    }
}
