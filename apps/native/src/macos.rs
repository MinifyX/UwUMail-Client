//! macOS around the window: the menu bar with UwUMail's menus, the icon in the menu bar on the
//! right (open, get mail, quit), the unread count on the Dock icon, new-mail notifications, and
//! the Apple events for a `mailto:` link opened with UwUMail and for a click on the Dock icon while
//! the window is closed. As in the Tauri app, closing the window only hides it: UwUMail keeps
//! fetching mail and stays in the Dock and the menu bar until it is quit.
//!
//! Everything here runs on the main thread, where Slint's event loop (winit) runs AppKit. What
//! the user asks for goes through [`crate::shell`] to the page, never straight in, so no AppKit
//! callback runs while the page holds its state.

#![allow(deprecated)] // NSUserNotification: what the Tauri app uses too; it needs no permission prompt.

use std::cell::{Cell, RefCell};

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject, Sel};
use objc2::{AnyThread, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSEventModifierFlags, NSImage, NSMenu, NSMenuItem, NSStatusBar, NSStatusItem,
    NSVariableStatusItemLength, NSWorkspace,
};
use objc2_foundation::{
    NSAppleEventDescriptor, NSAppleEventManager, NSBundle, NSData, NSSize, NSString, NSURL, NSUserNotification,
    NSUserNotificationCenter, NSUserNotificationCenterDelegate,
};

use crate::shell::{self, Command};

/// The menu bar icon: black on transparent, which the menu bar tints (`uwu-icons --tray`).
const TRAY_ICON: &[u8] = include_bytes!("../macos/tray-template.png");

/// Four-character codes of the Apple events.
const INTERNET_EVENT_CLASS: u32 = u32::from_be_bytes(*b"GURL");
const GET_URL: u32 = u32::from_be_bytes(*b"GURL");
const CORE_EVENT_CLASS: u32 = u32::from_be_bytes(*b"aevt");
const REOPEN_APPLICATION: u32 = u32::from_be_bytes(*b"rapp");
const REPOSITORY: &str = "https://github.com/MinifyX/UwUMail-Client";
const RELEASES: &str = "https://github.com/MinifyX/UwUMail-Client/releases";
const REPORT: &str = "https://github.com/MinifyX/UwUMail-Client/issues/new";

const DIRECT_OBJECT: u32 = u32::from_be_bytes(*b"----");

thread_local! {
    /// What each menu item with a tag runs: the tag is the index.
    static COMMANDS: RefCell<Vec<Command>> = const { RefCell::new(Vec::new()) };
    static SHELL: RefCell<Option<Retained<Shell>>> = const { RefCell::new(None) };
    static STATUS_ITEM: RefCell<Option<Retained<NSStatusItem>>> = const { RefCell::new(None) };
    /// The app menu's update item, renamed once an update waits.
    static UPDATE_ITEM: RefCell<Option<Retained<NSMenuItem>>> = const { RefCell::new(None) };
    static BADGE: Cell<usize> = const { Cell::new(0) };
}

define_class!(
    /// The target of the menus, the Apple events and the notification center.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "UwUMailShell"]
    struct Shell;

    impl Shell {
        #[unsafe(method(runCommand:))]
        fn run_command(&self, item: &NSMenuItem) {
            let tag = item.tag();
            let command = COMMANDS.with(|commands| usize::try_from(tag).ok().and_then(|i| commands.borrow().get(i).cloned()));
            if let Some(command) = command {
                shell::send(command);
            }
        }

        #[unsafe(method(handleGetURL:withReplyEvent:))]
        fn handle_get_url(&self, event: &NSAppleEventDescriptor, _reply: &NSAppleEventDescriptor) {
            let url: Option<Retained<NSAppleEventDescriptor>> =
                unsafe { msg_send![event, paramDescriptorForKeyword: DIRECT_OBJECT] };
            if let Some(url) = url.and_then(|url| url.stringValue()) {
                shell::send(Command::Mailto(url.to_string()));
            }
        }

        #[unsafe(method(handleReopen:withReplyEvent:))]
        fn handle_reopen(&self, _event: &NSAppleEventDescriptor, _reply: &NSAppleEventDescriptor) {
            shell::send(Command::Show);
        }
    }

    unsafe impl NSObjectProtocol for Shell {}

    unsafe impl NSUserNotificationCenterDelegate for Shell {
        #[unsafe(method(userNotificationCenter:didActivateNotification:))]
        fn did_activate(&self, _center: &NSUserNotificationCenter, _notification: &NSUserNotification) {
            shell::send(Command::Show);
        }
    }
);

impl Shell {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        unsafe { msg_send![super(this), init] }
    }
}

fn mtm() -> Option<MainThreadMarker> {
    MainThreadMarker::new()
}

fn text(text: &str) -> Retained<NSString> {
    NSString::from_str(text)
}

/// Slint's winit backend without its own menu bar (it would replace UwUMail's on every
/// activation). Call before the first window.
pub fn select_backend() -> Result<(), slint::PlatformError> {
    let backend = i_slint_backend_winit::Backend::builder().with_default_menu_bar(false).build()?;
    slint::platform::set_platform(Box::new(backend)).map_err(|err| slint::PlatformError::Other(err.to_string()))
}

/// Takes over the Apple events for `mailto:` links and the Dock icon. Call it after the window
/// exists (which starts AppKit) and before the event loop runs, so the link UwUMail was started
/// for already finds it.
pub fn install() {
    let Some(mtm) = mtm() else { return };
    let target = Shell::new(mtm);
    handle_apple_events(&target);
    // The center keeps the delegate weakly; SHELL keeps it alive for as long as UwUMail runs.
    unsafe {
        NSUserNotificationCenter::defaultUserNotificationCenter().setDelegate(Some(ProtocolObject::from_ref(&*target)));
    }
    SHELL.with(|shell| *shell.borrow_mut() = Some(target));
}

/// Points the Apple events at `target`. AppKit puts its own handler for the Dock icon's `rapp` in
/// place while finishing the launch, so this runs before and again after.
fn handle_apple_events(target: &Shell) {
    let manager = NSAppleEventManager::sharedAppleEventManager();
    for (class, id, handler) in [
        (INTERNET_EVENT_CLASS, GET_URL, sel!(handleGetURL:withReplyEvent:)),
        (CORE_EVENT_CLASS, REOPEN_APPLICATION, sel!(handleReopen:withReplyEvent:)),
    ] {
        let target: &AnyObject = target;
        let _: () = unsafe {
            msg_send![&*manager, setEventHandler: target, andSelector: handler, forEventClass: class, andEventID: id]
        };
    }
}

/// The menus. Called once the event loop runs: winit sets its own small menu while starting, and
/// this one takes its place.
pub fn install_menus() {
    let Some(mtm) = mtm() else { return };
    let Some(target) = SHELL.with(|shell| shell.borrow().clone()) else { return };
    handle_apple_events(&target);
    let app = NSApplication::sharedApplication(mtm);
    let menus = Menus { mtm, target };
    let main = NSMenu::new(mtm);
    let cmd = NSEventModifierFlags::Command;
    let cmd_shift = NSEventModifierFlags::Command | NSEventModifierFlags::Shift;
    let cmd_alt = NSEventModifierFlags::Command | NSEventModifierFlags::Option;
    let cmd_ctrl = NSEventModifierFlags::Command | NSEventModifierFlags::Control;

    let services = NSMenu::new(mtm);
    let services_item = menus.plain("Dienste", None, "", cmd);
    services_item.setSubmenu(Some(&services));
    let update = menus.command("Nach Updates suchen …", Command::CheckUpdates, "", cmd);
    let update_shown = cfg!(feature = "self-update") && crate::updates_available();
    let mut app_items = vec![
        menus.plain("Über UwUMail", Some(sel!(orderFrontStandardAboutPanel:)), "", cmd),
        NSMenuItem::separatorItem(mtm),
        menus.command("Einstellungen …", Command::Section(4), ",", cmd),
    ];
    if update_shown {
        app_items.insert(1, update.clone());
    }
    app_items.extend([
        NSMenuItem::separatorItem(mtm),
        services_item,
        NSMenuItem::separatorItem(mtm),
        menus.plain("UwUMail ausblenden", Some(sel!(hide:)), "h", cmd),
        menus.plain("Andere ausblenden", Some(sel!(hideOtherApplications:)), "h", cmd_alt),
        menus.plain("Alle einblenden", Some(sel!(unhideAllApplications:)), "", cmd),
        NSMenuItem::separatorItem(mtm),
        menus.command("UwUMail beenden", Command::Quit, "q", cmd),
    ]);
    menus.submenu(&main, "UwUMail", app_items);

    // As the Tauri app's menu (useMacShell.ts): every key carries ⌘, so none is taken from a text
    // field, and the page's single keys (e, #, u, s, j, k, g i …) stay as they are.
    menus.submenu(
        &main,
        "Ablage",
        vec![
            menus.command("Neue E-Mail", Command::NewMail, "n", cmd),
            NSMenuItem::separatorItem(mtm),
            menus.plain("Fenster schließen", Some(sel!(performClose:)), "w", cmd),
        ],
    );
    // AppKit's own actions: they reach the mail's web view (copy from a mail) and the system's
    // text fields. Where no one answers them, the item stays grey and the key goes on to the page.
    menus.submenu(
        &main,
        "Bearbeiten",
        vec![
            menus.plain("Widerrufen", Some(sel!(undo:)), "z", cmd),
            menus.plain("Wiederholen", Some(sel!(redo:)), "z", cmd_shift),
            NSMenuItem::separatorItem(mtm),
            menus.plain("Ausschneiden", Some(sel!(cut:)), "x", cmd),
            menus.plain("Kopieren", Some(sel!(copy:)), "c", cmd),
            menus.plain("Einsetzen", Some(sel!(paste:)), "v", cmd),
            menus.plain("Alles auswählen", Some(sel!(selectAll:)), "a", cmd),
            NSMenuItem::separatorItem(mtm),
            menus.command("Mails durchsuchen", Command::Search, "f", cmd),
            menus.command("Rückgängig (Mail)", Command::Action("undo"), "", cmd),
        ],
    );
    menus.submenu(
        &main,
        "Darstellung",
        vec![
            menus.command("Mail", Command::Section(0), "1", cmd),
            menus.command("Kalender", Command::Section(1), "2", cmd),
            menus.command("Kontakte", Command::Section(2), "3", cmd),
            menus.command("Assistent", Command::Section(3), "4", cmd),
            NSMenuItem::separatorItem(mtm),
            menus.plain("Vollbild", Some(sel!(toggleFullScreen:)), "f", cmd_ctrl),
        ],
    );
    menus.submenu(
        &main,
        "Postfach",
        vec![
            menus.command("Neue E-Mails abrufen", Command::Refresh, "n", cmd_shift),
            NSMenuItem::separatorItem(mtm),
            menus.command("Alle Posteingänge", Command::Go("inbox"), "", cmd),
            menus.command("Gesendet", Command::Go("sent"), "", cmd),
            menus.command("Entwürfe", Command::Go("drafts"), "", cmd),
            menus.command("Markiert", Command::Go("flagged"), "", cmd),
        ],
    );
    menus.submenu(
        &main,
        "E-Mail",
        vec![
            menus.command("Antworten", Command::Reply, "r", cmd),
            menus.command("Allen antworten", Command::ReplyAll, "r", cmd_shift),
            menus.command("Weiterleiten", Command::Forward, "f", cmd_shift),
            NSMenuItem::separatorItem(mtm),
            menus.command("Archivieren", Command::Action("archive"), "", cmd),
            menus.command("Löschen", Command::Action("delete"), "", cmd),
            menus.command("Verschieben …", Command::Action("move"), "", cmd),
            menus.command("Label vergeben …", Command::Action("label"), "", cmd),
            menus.command("Zurückstellen …", Command::Action("snooze"), "", cmd),
            menus.command("Werbung", Command::Action("spam"), "", cmd),
            NSMenuItem::separatorItem(mtm),
            menus.command("Markieren", Command::Action("flag"), "", cmd),
            menus.command("Als ungelesen markieren", Command::Action("unread"), "", cmd),
        ],
    );
    let window = menus.submenu(
        &main,
        "Fenster",
        vec![
            menus.plain("Im Dock ablegen", Some(sel!(performMiniaturize:)), "m", cmd),
            menus.plain("Zoomen", Some(sel!(performZoom:)), "", cmd),
            NSMenuItem::separatorItem(mtm),
            menus.command("UwUMail", Command::Show, "", cmd),
            NSMenuItem::separatorItem(mtm),
            menus.plain("Alle nach vorne bringen", Some(sel!(arrangeInFront:)), "", cmd),
        ],
    );
    let help = menus.submenu(
        &main,
        "Hilfe",
        vec![
            menus.command("Tastenkürzel", Command::Shortcuts, "", cmd),
            NSMenuItem::separatorItem(mtm),
            menus.command("UwUMail auf GitHub", Command::Open(REPOSITORY), "", cmd),
            menus.command("Was ist neu", Command::Open(RELEASES), "", cmd),
            menus.command("Problem melden …", Command::Open(REPORT), "", cmd),
        ],
    );

    app.setMainMenu(Some(&main));
    app.setServicesMenu(Some(&services));
    app.setWindowsMenu(Some(&window));
    app.setHelpMenu(Some(&help));
    if update_shown {
        UPDATE_ITEM.with(|slot| *slot.borrow_mut() = Some(update));
    }

    // The icon on the right of the menu bar.
    let status_menu = NSMenu::new(mtm);
    for item in [
        menus.command("UwUMail öffnen", Command::Show, "", cmd),
        menus.command("Neue E-Mails abrufen", Command::Refresh, "", cmd),
        NSMenuItem::separatorItem(mtm),
        menus.command("UwUMail beenden", Command::Quit, "", cmd),
    ] {
        status_menu.addItem(&item);
    }
    let status = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
    if let Some(button) = status.button(mtm) {
        let data = NSData::with_bytes(TRAY_ICON);
        if let Some(image) = NSImage::initWithData(NSImage::alloc(), &data) {
            // 36 px drawn for the Retina menu bar: 18 points.
            image.setSize(NSSize::new(18.0, 18.0));
            image.setTemplate(true);
            button.setImage(Some(&image));
        } else {
            button.setTitle(&text("UwU"));
        }
        button.setToolTip(Some(&text("UwUMail")));
    }
    status.setMenu(Some(&status_menu));
    STATUS_ITEM.with(|slot| *slot.borrow_mut() = Some(status));
}

/// Builds menu items for one target.
struct Menus {
    mtm: MainThreadMarker,
    target: Retained<Shell>,
}

impl Menus {
    fn plain(
        &self,
        title: &str,
        action: Option<Sel>,
        key: &str,
        modifiers: NSEventModifierFlags,
    ) -> Retained<NSMenuItem> {
        let item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(self.mtm),
                &text(title),
                action,
                &text(key),
            )
        };
        item.setKeyEquivalentModifierMask(modifiers);
        item
    }

    fn command(
        &self,
        title: &str,
        command: Command,
        key: &str,
        modifiers: NSEventModifierFlags,
    ) -> Retained<NSMenuItem> {
        let item = self.plain(title, Some(sel!(runCommand:)), key, modifiers);
        let tag = COMMANDS.with(|commands| {
            let mut commands = commands.borrow_mut();
            commands.push(command);
            commands.len() - 1
        });
        item.setTag(tag as isize);
        let target: &AnyObject = &self.target;
        unsafe { item.setTarget(Some(target)) };
        item
    }

    fn submenu(&self, bar: &NSMenu, title: &str, items: Vec<Retained<NSMenuItem>>) -> Retained<NSMenu> {
        let menu = NSMenu::initWithTitle(NSMenu::alloc(self.mtm), &text(title));
        for item in &items {
            menu.addItem(item);
        }
        let top = NSMenuItem::new(self.mtm);
        top.setSubmenu(Some(&menu));
        bar.addItem(&top);
        menu
    }
}

/// The unread mail in the inbox, on the Dock icon; nothing when there is none.
pub fn set_badge(count: usize) {
    if BADGE.with(|badge| badge.replace(count)) == count {
        return;
    }
    let Some(mtm) = mtm() else { return };
    let label = (count > 0).then(|| text(&if count > 9999 { "9999+".to_string() } else { count.to_string() }));
    NSApplication::sharedApplication(mtm).dockTile().setBadgeLabel(label.as_deref());
}

/// Brings UwUMail to the front, as a click on its Dock icon does.
pub fn activate() {
    if let Some(mtm) = mtm() {
        NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
    }
}

/// Whether UwUMail is the app in front (then new mail doesn't ring).
pub fn is_active() -> bool {
    mtm().is_some_and(|mtm| NSApplication::sharedApplication(mtm).isActive())
}

/// The app menu's update item says that an update waits, and installs it.
pub fn update_ready(version: &str) {
    UPDATE_ITEM.with(|slot| {
        let Some(item) = slot.borrow().clone() else { return };
        item.setTitle(&text(&format!("Neu starten und auf {version} aktualisieren")));
        let tag = COMMANDS.with(|commands| {
            let mut commands = commands.borrow_mut();
            commands.push(Command::InstallUpdate);
            commands.len() - 1
        });
        item.setTag(tag as isize);
    });
}

/// Shows a notification in the place of the one with the same `tag` (one per account, as in
/// the Tauri app). `false` outside an app bundle, where macOS shows none.
pub fn notify(tag: &str, title: &str, body: &str) -> bool {
    if NSBundle::mainBundle().bundleIdentifier().is_none() {
        return false;
    }
    let notification = NSUserNotification::new();
    notification.setTitle(Some(&text(title)));
    notification.setInformativeText(Some(&text(body)));
    notification.setIdentifier(Some(&text(tag)));
    NSUserNotificationCenter::defaultUserNotificationCenter().deliverNotification(&notification);
    true
}

/// Opens a web address or a file with what the system has for it, through Launch Services: it
/// works in the App Store's sandbox too, where starting `open` doesn't.
pub fn open(target: &str) -> Result<(), String> {
    let url = if target.contains(':') && !target.starts_with('/') {
        NSURL::URLWithString(&text(target)).ok_or("keine gültige Adresse")?
    } else {
        NSURL::fileURLWithPath(&text(target))
    };
    if NSWorkspace::sharedWorkspace().openURL(&url) { Ok(()) } else { Err("macOS hat es nicht geöffnet".into()) }
}
