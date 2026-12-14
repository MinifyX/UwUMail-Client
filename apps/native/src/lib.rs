//! UwUMail with a native Slint interface over `uwumail-core`, no Tauri and no web view for the
//! interface. Only the mail body is HTML, shown by the system web view (wry) laid over the reader
//! pane as a child window. The components (UwUSuite Design 2.1) live in `ui/components`, the shell
//! and the mail page in `ui/app.slint`, a gallery of all components in `ui/gallery.slint`
//! (`--bin gallery`). What the mail page shows and does comes from `mail` (the store's data and
//! actions) and `reader` (a conversation as a page); this file ties them to the window.
//!
//! Data: a demo store made in memory (`UWUMAIL_DEMO_COUNT` mails, default 5000), or a copy of an
//! existing store (`UWUMAIL_NATIVE_STORE=<path to the app's database>`; the copy is migrated, the
//! original is never opened). `UWUMAIL_NYU_DIR` names a folder with Nyu's poses (`schlaeft.webp`,
//! `brief.webp`; without it there is no Nyu), `UWUMAIL_NATIVE_OPEN=<n>` opens the n-th mail (1 when
//! empty; for measuring and pictures), `UWUMAIL_NATIVE_SECTION=<0..7>` opens a page of the bar (5 parcels, 6 news, 7 reports; 1
//! the calendar, `UWUMAIL_CALENDAR_VIEW=1` there in the week, `UWUMAIL_CALENDAR_OPEN=<title|neu>`
//! opens the editor; `UWUMAIL_NATIVE_DATA=<the app's data folder>`: calendars from the accounts,
//! see `engine`), `UWUMAIL_DEMO_DB=<file>` keeps the demo store in that file,
//! `UWUMAIL_NATIVE_COMPOSE=0…3` opens the composer (new, reply, reply all, forward of the first
//! mail; with `UWUMAIL_NATIVE_DATA` it saves and sends through the engine),
//! `UWUMAIL_SHOT=<file.png>` saves a picture of the window after a second (`UWUMAIL_SHOT_WAIT` ms)
//! and quits. Theme, motion and form factor: see `look`.
//!
//! The assistant (`assist`) runs on `uwumail_core::Engine` over the same database file. The demo
//! brings a made-up model on 127.0.0.1 along (`demo::model_server`), so summaries work without a
//! provider; `UWUMAIL_DEMO_AI=0` leaves it out, `UWUMAIL_DEMO_AI_URL` uses a real one instead.
//!
//! Desktop and iOS start through `main.rs`; Android loads the library and calls `android_main`.

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: slint::android::AndroidApp) {
    body::remember_app(&app);
    if let Err(err) = slint::android::init(app) {
        body::log(&format!("no Slint backend: {err}"));
        return;
    }
    if let Err(err) = run() {
        body::log(&format!("stopped: {err}"));
    }
}

/// AI assistants' approvals.
pub mod approvals;
mod assist;
/// Searching the server's backups for deleted mail.
pub mod backups;
mod body;
mod calendar;
mod composer;
mod demo;
mod editor;
/// The engine of uwumail-core for what needs the servers (calendars, invitations, sending).
pub mod engine;
/// Newsletter, codes, dates, parcel and out-of-office above the body; attachment preview.
mod extras;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub mod gallery;
/// A mail's invitation as a card for the reader, and its answer.
pub mod invitation;
pub mod look;
#[cfg(target_os = "macos")]
mod macos;
pub mod mail;
/// Parcels, news and reports: the pages beside the mail.
mod news;
#[cfg(target_os = "macos")]
mod notifications;
/// Ordnen in der Seitenleiste: Ordner, Labels, Absendergruppen, maskierte Adressen.
mod organize;
mod outbox;
/// The command palette (Ctrl/Cmd+K).
pub mod palette;
pub mod reader;
mod reports;
/// Mail rules (Sieve on the server).
pub mod rules;
pub mod scheduled;
mod sections;
/// Shared mailboxes: adding them and searching again.
pub mod shared;
mod shell;
mod shipments;
pub mod templates;
#[cfg(all(feature = "self-update", target_os = "macos"))]
pub mod updates;
pub mod wakeups;
/// Windows: tray, one instance, `mailto:`, `--autostart`, toasts and updates.
#[cfg(windows)]
pub mod winshell;
/// Private and business workspaces.
pub mod workspaces;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::error::Error;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::Local;
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, VecModel};

use look::Look;
use mail::{DayGroup, Done, Entry, Listing, Mailbox, Undo};
use shell::Command;
use uwumail_core::model::{FolderRole, MailboxView, ThreadSummary, UnifiedRole};
use uwumail_core::search_query::{SEARCH_OPERATORS, with_search_term};
use uwumail_core::store::Store;
use uwumail_core::{Engine, EngineOptions};

slint::include_modules!();

/// Whether this UwUMail updates itself (the app menu shows "Nach Updates suchen …" then).
#[cfg(target_os = "macos")]
fn updates_available() -> bool {
    #[cfg(feature = "self-update")]
    return updates::available();
    #[cfg(not(feature = "self-update"))]
    false
}

/// The toast's button for a downloaded update.
const UPDATE_ACTION: &str = "Neu starten";

/// What the list dialog is open for.
enum Choice {
    None,
    Move { threads: Vec<String>, folders: Vec<String> },
    Label { threads: Vec<String>, labels: Vec<(String, String)> },
    Snooze { threads: Vec<String>, options: Vec<(String, i64)> },
    More { threads: Vec<String>, actions: Vec<&'static str> },
    SearchHelp,
    Shortcuts,
}

/// The mail page's state between events.
struct App {
    mailbox: Mailbox,
    entries: Vec<Entry>,
    /// The open place: a sidebar row, or a view of its own (`g s`, `g d`).
    view: MailboxView,
    view_name: String,
    listing: Listing,
    rows: Rc<VecModel<ThreadRow>>,
    /// Ticked conversations, and the row a Shift+click range starts at.
    checked: HashSet<String>,
    anchor: Option<usize>,
    /// The open conversation and its links' texts.
    open: Option<String>,
    link_texts: HashMap<String, String>,
    /// Conversations whose remote pictures the reader allowed.
    pictures: HashSet<String>,
    undo: Option<Undo>,
    choice: Choice,
    /// The link the question is about, and what "delete for good" would delete.
    link: Option<String>,
    doomed: Vec<String>,
    /// When `g` was pressed, for `g i` and the like.
    g_at: Option<Instant>,
    label_names: HashMap<String, String>,
    refreshed: chrono::DateTime<Local>,
    /// The assistant, when the store is an engine's database, and the conversation it has open.
    assist: Option<assist::Assist>,
    assisted: Option<String>,
    /// The engine, when the mail is on servers (`UWUMAIL_NATIVE_DATA`).
    online: Option<Arc<engine::Online>>,
}

/// Starts the app and runs it until its window closes (on a phone: for as long as the app lives).
pub fn run() -> Result<(), Box<dyn Error>> {
    let started = Instant::now();
    // Another UwUMail took this start's arguments, or a waiting update's setup takes over.
    #[cfg(windows)]
    let Some(start) = winshell::before_start() else { return Ok(()) };
    // macOS: a downloaded update installs before anything opens; the setup starts UwUMail again.
    #[cfg(all(feature = "self-update", target_os = "macos"))]
    if updates::apply_pending_on_start() {
        return Ok(());
    }
    let online = engine::Online::from_env()?;
    let (dir, store, data_dir) = open_store(online.as_deref())?;
    // The assistant's engine: the online one, or one of its own over the demo's database, on a
    // runtime that lives as long as the window.
    let runtime = match &online {
        Some(_) => None,
        None => Some(tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()?),
    };
    let engine = match (&online, &runtime, &data_dir) {
        (Some(online), _, _) => Some((online.engine.clone(), online.handle())),
        (None, Some(runtime), Some(dir)) => Some((open_engine(runtime, dir)?, runtime.handle().clone())),
        _ => None,
    };
    #[cfg(target_os = "macos")]
    macos::select_backend()?;
    let ui = AppWindow::new()?;
    let look = Look::from_env();
    apply_look(&ui, &look);
    workspaces::attach(&ui);
    if let Some(dir) = nyu_dir() {
        ui.set_nyu(nyu_pose(&dir, "schlaeft"));
        ui.set_nyu_idle(nyu_pose(&dir, "brief"));
    }

    let assist = engine.map(|(engine, handle)| {
        let names = store.accounts().unwrap_or_default().into_iter().map(|a| (a.id, a.name)).collect();
        let assist = assist::Assist::new(engine, handle, &ui, names);
        assist.connect(&ui);
        assist
    });
    if assist.is_none() {
        body::log("no assistant: the store is not an engine's uwumail.db");
    }
    let mut mailbox = match online {
        // Online, attachments come from the engine (`Ctx::attachment`).
        Some(_) => Mailbox::new(store, dir.path(), Box::new(|_| None)),
        None => Mailbox::new(store, dir.path(), Box::new(demo::raw)),
    };
    mailbox.online = online.is_some();
    mailbox.wakeups = online.as_ref().map(|online| online.wakeups());
    let entries = mail::sidebar(&mailbox.store)?;
    let first = entries.iter().position(|e| e.role == Some(FolderRole::Inbox)).unwrap_or(0);
    let view = entries[first].view.clone().unwrap_or(MailboxView::Unified { role: UnifiedRole::Inbox });
    let app = Rc::new(RefCell::new(App {
        listing: Listing::new(view.clone(), None),
        view,
        view_name: entries[first].label.clone(),
        mailbox,
        entries,
        rows: Rc::new(VecModel::default()),
        checked: HashSet::new(),
        anchor: None,
        open: None,
        link_texts: HashMap::new(),
        pictures: HashSet::new(),
        undo: None,
        choice: Choice::None,
        link: None,
        doomed: Vec::new(),
        g_at: None,
        label_names: HashMap::new(),
        refreshed: Local::now(),
        assist,
        assisted: None,
        online: online.clone(),
    }));
    show_sidebar(&ui, &mut app.borrow_mut());
    ui.set_current_folder(first as i32);
    show_view(&ui, &mut app.borrow_mut());

    let today = uwumail_core::calendar::dates::today_key(chrono::Local::now().naive_local());
    // One engine for the mail and the calendar.
    let calendar = match online.clone() {
        Some(online) => calendar::Calendar::new(calendar::Source::Online(online), today),
        None => calendar::Calendar::demo(today),
    };
    calendar::attach(&ui, calendar);
    rules::attach(&ui, online.clone());
    backups::attach(&ui, online.clone());
    approvals::attach(&ui, online.clone());
    shared::attach(&ui, online.clone());
    sections::attach(&ui, online.clone());

    let body = body::Body::new(&ui)?;
    let toast = Rc::new(slint::Timer::default());
    let ctx = Ctx { ui: ui.as_weak(), app: app.clone(), body: body.clone(), toast: toast.clone() };
    wire(&ui, &ctx);
    palette::attach(&ui, {
        let ctx = ctx.clone();
        move |key| {
            ctx.key(key, false, key == "I", false);
        }
    });
    palette::open_from_env(&ui);
    workspaces::on_change({
        let ctx = ctx.clone();
        move || ctx.workspace_changed()
    });
    organize::attach(&ui, &ctx);
    // Writing: the composer, with its own web view as the editor (see composer.rs). Drafts and mail
    // go to the engine when there is one, else to the store.
    let writer = composer::Composer::new(&ui, app.clone(), online.clone());
    shell::set_handler({
        let ctx = ctx.clone();
        let writer = writer.clone();
        move |command| ctx.command(command, &writer)
    });
    // The Apple events first (a mailto: link UwUMail was started for), the menus once the event
    // loop runs and winit has set its own.
    #[cfg(target_os = "macos")]
    {
        macos::install();
        slint::Timer::single_shot(Duration::ZERO, macos::install_menus);
    }
    #[cfg(all(feature = "self-update", target_os = "macos"))]
    updates::start(|update| shell::send(Command::UpdateReady(update.version)));

    body.on_link({
        let ctx = ctx.clone();
        move |url| ctx.clicked_link(&url)
    });
    if let Some(online) = &online {
        follow_engine(&ctx, online.engine.subscribe());
        scheduled::attach(&ui, online.clone());
        let writer = writer.clone();
        scheduled::set_editor(&ui, move |message| writer.edit(message));
    }

    // Snoozed mail comes back when it is due; the list and the counts follow the store.
    let ticker = slint::Timer::default();
    ticker.start(slint::TimerMode::Repeated, Duration::from_secs(30), {
        let ctx = ctx.clone();
        move || ctx.tick()
    });

    // UWUMAIL_NATIVE_SECTION=1 starts on the calendar (for pictures), like a click in the bar.
    if let Some(section) = std::env::var("UWUMAIL_NATIVE_SECTION").ok().and_then(|s| s.parse().ok()) {
        ui.set_section(section);
    }
    if let Ok(which) = std::env::var("UWUMAIL_NATIVE_OPEN") {
        let index = which.parse::<i32>().unwrap_or(1).max(1) - 1;
        ui.set_current_thread(index);
        ui.invoke_thread_activated(index);
    }
    if let Some(mode) = std::env::var("UWUMAIL_NATIVE_COMPOSE").ok().and_then(|m| m.parse().ok()) {
        if mode > 0 {
            ui.set_current_thread(0);
            ui.invoke_thread_activated(0);
        }
        ui.invoke_compose(mode);
    }
    let weak = ui.as_weak();
    slint::Timer::single_shot(Duration::ZERO, move || {
        body::log(&format!("ready after {} ms", started.elapsed().as_millis()));
        if let Some(ui) = weak.upgrade() {
            follow_theme(ui.window(), &ui.global::<Tokens>());
        }
    });
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    if let Some(path) = std::env::var_os("UWUMAIL_SHOT") {
        let weak = ui.as_weak();
        let wait = std::env::var("UWUMAIL_SHOT_WAIT").ok().and_then(|ms| ms.parse().ok()).unwrap_or(1200);
        slint::Timer::single_shot(Duration::from_millis(wait), move || {
            let Some(ui) = weak.upgrade() else { return };
            if let Err(err) = gallery::save_snapshot(ui.window(), Path::new(&path)) {
                body::log(&format!("no picture: {err}"));
            }
            let _ = slint::quit_event_loop();
        });
    }
    // macOS: closing the window only hides it; UwUMail stays in the Dock and the menu bar,
    // keeps fetching mail, and quits from the menu (Command::Quit).
    #[cfg(target_os = "macos")]
    {
        ui.show()?;
        slint::run_event_loop_until_quit()?;
    }
    #[cfg(windows)]
    {
        let _shell = winshell::attach(&ui, online.clone(), shell_hooks(&ctx));
        if let Some(draft) = start.mailto {
            ctx.mailto(draft);
        }
        // Started with Windows: only the tray icon, until someone asks for the window.
        if !start.autostart {
            ui.show()?;
        }
        // Runs on while the window is hidden in the tray, until "Quit UwUMail".
        slint::run_event_loop_until_quit()?;
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    ui.run()?;
    drop(ticker);
    Ok(())
}

/// What the tray, a second start and the updater ask of the window (Windows).
#[cfg(windows)]
fn shell_hooks(ctx: &Ctx) -> winshell::Hooks {
    let (sync, say, mailto) = (ctx.clone(), ctx.clone(), ctx.clone());
    winshell::Hooks {
        sync: Box::new(move || sync.refresh(true)),
        say: Box::new(move |text| say.show_toast(text, "", false)),
        mailto: Box::new(move |draft| mailto.mailto(draft)),
    }
}

/// What the window's callbacks share.
#[derive(Clone)]
struct Ctx {
    ui: slint::Weak<AppWindow>,
    app: Rc<RefCell<App>>,
    body: body::Body,
    toast: Rc<slint::Timer>,
}

fn wire(ui: &AppWindow, ctx: &Ctx) {
    macro_rules! on {
        ($setter:ident, |$c:ident $(, $arg:ident)*| $body:expr) => {{
            let $c = ctx.clone();
            ui.$setter(move |$($arg),*| $body);
        }};
    }
    on!(on_folder_activated, |c, index| c.open_place(index as usize));
    on!(on_more_threads, |c| c.more(false));
    on!(on_all_threads, |c| c.more(true));
    on!(on_thread_activated, |c, index| c.open_thread(index));
    on!(on_thread_picked, |c, index, ctrl, shift| c.pick(index as usize, ctrl, shift));
    on!(on_thread_toggled, |c, index| c.toggle(index as usize));
    on!(on_threads_extended, |c, from, to| c.extend(from as usize, to as usize));
    on!(on_action, |c, name| c.action(&name, false));
    on!(on_bulk, |c, name| c.action(&name, true));
    on!(on_refresh, |c| c.refresh(true));
    on!(on_search, |c, text| c.search(&text));
    on!(on_search_help, |c| c.search_help());
    on!(on_key, |c, text, ctrl, shift, alt| c.key(&text, ctrl, shift, alt));
    on!(on_choice_chosen, |c, index| c.chosen(index as usize));
    on!(on_choice_closed, |c| c.app.borrow_mut().choice = Choice::None);
    on!(on_link_accepted, |c| c.open_link());
    on!(on_delete_accepted, |c| c.delete_for_good());
    // The update toast installs; a toast of the parcels, news or reports page has its own undo.
    on!(on_toast_acted, |c| c.toast_acted());
    on!(on_toast_dismissed, |c| c.hide_toast());
    on!(on_invitation_answered, |c, choice, comment| c.answer_invitation(choice, &comment));
    extras::wire(ui, ctx);
    ui.on_section_changed(|_| {});
}

impl Ctx {
    fn ui(&self) -> Option<AppWindow> {
        self.ui.upgrade()
    }

    /// Answers the open invitation, then shows what the calendar has now.
    fn answer_invitation(&self, choice: i32, comment: &str) {
        let Some(ui) = self.ui() else { return };
        let Some(online) = self.app.borrow().online.clone() else { return };
        let id = ui.get_invitation_for().to_string();
        if id.is_empty() || ui.get_invitation_busy() {
            return;
        }
        ui.set_invitation_busy(true);
        ui.set_invitation_status(SharedString::new());
        let weak = ui.as_weak();
        let shared = online.clone();
        invitation::respond(&online, &id.clone(), choice, comment, move |said| {
            let Some(ui) = weak.upgrade() else { return };
            if ui.get_invitation_for() != id.as_str() {
                return;
            }
            ui.set_invitation_busy(false);
            ui.set_invitation_status(said.unwrap_or_else(|err| err).into());
            load_invitation(weak, &shared, id);
        });
    }

    /// A row of the sidebar was picked.
    fn open_place(&self, index: usize) {
        let Some(ui) = self.ui() else { return };
        let mut app = self.app.borrow_mut();
        let Some(entry) = app.entries.get(index).cloned() else { return };
        let Some(view) = entry.view else { return };
        app.view = view;
        app.view_name = entry.label;
        ui.set_search_text(SharedString::new());
        show_view(&ui, &mut app);
    }

    /// The workspace changed: its sidebar, and a folder of a mailbox now hidden gives way to all
    /// inboxes.
    fn workspace_changed(&self) {
        let Some(ui) = self.ui() else { return };
        let (view, name) = {
            let mut app = self.app.borrow_mut();
            show_sidebar(&ui, &mut app);
            match &app.view {
                MailboxView::Folder { account_id, .. } if !workspaces::shows(account_id) => {
                    (MailboxView::Unified { role: UnifiedRole::Inbox }, "Alle Posteingänge".to_string())
                }
                view => (view.clone(), app.view_name.clone()),
            }
        };
        self.open_view(view, &name);
    }

    /// A view without a sidebar row (`g s`, `g d`), or one with.
    fn open_view(&self, view: MailboxView, name: &str) {
        let Some(ui) = self.ui() else { return };
        let mut app = self.app.borrow_mut();
        let row = app.entries.iter().position(|e| e.view.as_ref().is_some_and(|v| same_view(v, &view)));
        ui.set_current_folder(row.map_or(-1, |i| i as i32));
        app.view = view;
        app.view_name = name.into();
        ui.set_search_text(SharedString::new());
        show_view(&ui, &mut app);
    }

    fn more(&self, all: bool) {
        let Some(ui) = self.ui() else { return };
        let mut app = self.app.borrow_mut();
        let App { listing, mailbox, .. } = &mut *app;
        let loaded = if all {
            listing.load_until(&mailbox.store, 100_000)
        } else {
            listing.load_page(&mailbox.store).map(<[_]>::len)
        };
        if let Err(err) = loaded {
            body::log(&format!("list: {err}"));
        }
        append_rows(&mut app);
        show_status(&ui, &app);
    }

    fn open_thread(&self, index: i32) {
        let Some(ui) = self.ui() else { return };
        let mut app = self.app.borrow_mut();
        let Some(thread) = app.listing.threads.get(index as usize).cloned() else { return };
        app.anchor = Some(index as usize);
        app.open = Some(thread.id.clone());
        // Opened is read, as in the Tauri app.
        let mut read = None;
        if thread.unread_count > 0 {
            match app.mailbox.set_seen(std::slice::from_ref(&thread.id), true) {
                Ok(done) => read = done.remote,
                Err(err) => body::log(&format!("read: {err}")),
            }
            if let Some(summary) = app.listing.threads.get_mut(index as usize) {
                summary.unread_count = 0;
            }
            if let Some(mut row) = app.rows.row_data(index as usize) {
                row.unread = false;
                app.rows.set_row_data(index as usize, row);
            }
            show_counts(&ui, &mut app);
        }
        show_reader(&ui, &mut app, &self.body);
        // Mail synced without its body: the engine fetches it, then the reader shows it.
        let store = &app.mailbox.store;
        let missing = app.online.is_some()
            && store
                .get_thread(&thread.id, true)
                .is_ok_and(|d| d.messages.iter().any(|m| !store.has_body(&m.id).unwrap_or(true)));
        drop(app);
        if let Some(remote) = read {
            self.remote(
                move |engine| async move { remote.run(&engine).await },
                |_, result| {
                    if let Err(err) = result {
                        body::log(&format!("read: {err}"));
                    }
                },
            );
        }
        if missing {
            let id = thread.id.clone();
            self.remote(
                move |engine| async move { engine.get_thread(&id, true).await.map(drop) },
                move |ctx, result| match result {
                    Ok(()) => {
                        let Some(ui) = ctx.ui() else { return };
                        let mut app = ctx.app.borrow_mut();
                        if app.open.as_deref() == Some(thread.id.as_str()) {
                            show_reader(&ui, &mut app, &ctx.body);
                        }
                    }
                    Err(err) => ctx.show_toast(&err.message, "", true),
                },
            );
        }
    }

    /// Runs `work` with the engine on its runtime, then `done` with its result on the event loop.
    fn remote<T, F>(&self, work: impl FnOnce(uwumail_core::Engine) -> F, done: impl FnOnce(&Ctx, T) + 'static)
    where
        T: Send + 'static,
        F: std::future::Future<Output = T> + Send + 'static,
    {
        let Some(online) = self.app.borrow().online.clone() else { return };
        let handle = online.spawn(work(online.engine.clone()));
        let ctx = self.clone();
        let spawned = slint::spawn_local(async move {
            match handle.await {
                Ok(value) => done(&ctx, value),
                Err(err) => body::log(&format!("engine task: {err}")),
            }
        });
        if let Err(err) = spawned {
            body::log(&format!("no event loop: {err}"));
        }
    }

    fn pick(&self, index: usize, ctrl: bool, shift: bool) {
        let Some(ui) = self.ui() else { return };
        let mut app = self.app.borrow_mut();
        let Some(id) = app.listing.threads.get(index).map(|t| t.id.clone()) else { return };
        if shift {
            let from = app.anchor.unwrap_or(index);
            let (low, high) = if from <= index { (from, index) } else { (index, from) };
            let ids: Vec<String> = app.listing.threads[low..=high.min(app.listing.threads.len() - 1)]
                .iter()
                .map(|t| t.id.clone())
                .collect();
            app.checked.extend(ids);
        } else if ctrl && !app.checked.remove(&id) {
            app.checked.insert(id);
        }
        if !shift {
            app.anchor = Some(index);
        }
        show_checks(&ui, &app);
    }

    fn toggle(&self, index: usize) {
        self.pick(index, true, false);
    }

    fn extend(&self, from: usize, to: usize) {
        let Some(ui) = self.ui() else { return };
        let mut app = self.app.borrow_mut();
        let ids: Vec<String> =
            [from, to].iter().filter_map(|i| app.listing.threads.get(*i)).map(|t| t.id.clone()).collect();
        app.checked.extend(ids);
        show_checks(&ui, &app);
    }

    /// What an action works on: the ticked conversations for the selection bar (or when the open
    /// one is among them), otherwise the open one.
    fn targets(&self, app: &App, bulk: bool) -> Vec<String> {
        if bulk || !app.checked.is_empty() {
            let order: Vec<String> =
                app.listing.threads.iter().filter(|t| app.checked.contains(&t.id)).map(|t| t.id.clone()).collect();
            if !order.is_empty() {
                return order;
            }
        }
        let open = self.ui().map(|ui| ui.get_current_thread()).unwrap_or(-1);
        app.listing
            .threads
            .get(open.max(0) as usize)
            .filter(|_| open >= 0)
            .map(|t| vec![t.id.clone()])
            .unwrap_or_default()
    }

    fn action(&self, name: &str, bulk: bool) {
        let Some(ui) = self.ui() else { return };
        if name == "clear" {
            let mut app = self.app.borrow_mut();
            app.checked.clear();
            show_checks(&ui, &app);
            return;
        }
        if name == "pictures" {
            let mut app = self.app.borrow_mut();
            if let Some(open) = app.open.clone() {
                app.pictures.insert(open);
                show_reader(&ui, &mut app, &self.body);
            }
            return;
        }
        let threads = self.targets(&self.app.borrow(), bulk);
        if threads.is_empty() {
            return;
        }
        let result = {
            let mut app = self.app.borrow_mut();
            let in_junk =
                app.entries.get(ui.get_current_folder() as usize).is_some_and(|e| e.role == Some(FolderRole::Junk));
            match name {
                "archive" => Some(app.mailbox.archive(&threads)),
                "delete" => match app.mailbox.all_in_trash(&threads) {
                    Ok(true) => {
                        app.doomed = threads.clone();
                        drop(app);
                        let question = if threads.len() == 1 {
                            "Die Unterhaltung wird für immer gelöscht. Das lässt sich nicht rückgängig machen."
                                .to_string()
                        } else {
                            format!(
                                "{} Unterhaltungen werden für immer gelöscht. Das lässt sich nicht rückgängig machen.",
                                threads.len()
                            )
                        };
                        ui.set_delete_question(question.into());
                        ui.invoke_show_delete();
                        return;
                    }
                    Ok(false) => Some(app.mailbox.trash(&threads)),
                    Err(err) => Some(Err(err)),
                },
                "read" | "unread" => Some(app.mailbox.set_seen(&threads, name == "read")),
                "flag" => {
                    let all = threads.iter().all(|id| app.listing.threads.iter().any(|t| &t.id == id && t.flagged));
                    Some(app.mailbox.set_flagged(&threads, !all))
                }
                "spam" => Some(app.mailbox.mark_spam(&threads, !in_junk)),
                // "Kein Spam" on the spam check's card: back to the inbox, or the filter learns it.
                "notspam" => Some(app.mailbox.mark_spam(&threads, false)),
                "move" | "label" | "snooze" | "more" => None,
                _ => return,
            }
        };
        match result {
            Some(result) => self.finish(result, true),
            None => self.ask(name, threads, bulk),
        }
    }

    /// Opens the list dialog for an action that needs a choice.
    fn ask(&self, name: &str, threads: Vec<String>, bulk: bool) {
        let Some(ui) = self.ui() else { return };
        let mut app = self.app.borrow_mut();
        let entry = |label: &str, icon: Image, danger: bool| MenuEntry {
            label: label.into(),
            icon,
            danger,
            heading: false,
            disabled: false,
        };
        let (title, entries, choice) = match name {
            "move" => {
                let account = app
                    .listing
                    .threads
                    .iter()
                    .find(|t| t.id == threads[0])
                    .and_then(|t| t.account_ids.first().cloned())
                    .unwrap_or_default();
                let targets = app.mailbox.move_targets(&account).unwrap_or_default();
                let entries: Vec<MenuEntry> =
                    targets.iter().map(|(_, name)| entry(name, Image::default(), false)).collect();
                (
                    "Verschieben nach".to_string(),
                    entries,
                    Choice::Move { threads, folders: targets.into_iter().map(|(id, _)| id).collect() },
                )
            }
            "label" => {
                let labels = app.mailbox.labels_of(&threads).unwrap_or_default();
                let entries = labels
                    .iter()
                    .map(|(_, name, on)| {
                        entry(&format!("{}{name}", if *on { "✓ " } else { "" }), Image::default(), false)
                    })
                    .collect();
                let labels = labels.into_iter().map(|(keyword, name, _)| (keyword, name)).collect();
                ("Label setzen oder entfernen".to_string(), entries, Choice::Label { threads, labels })
            }
            "snooze" => {
                let options = mail::snooze_options(Local::now());
                let entries = options.iter().map(|(name, _)| entry(name, Image::default(), false)).collect();
                ("Später erinnern".to_string(), entries, Choice::Snooze { threads, options })
            }
            _ => {
                let actions: Vec<&'static str> = if bulk {
                    vec!["unread", "flag", "move", "label", "snooze", "spam"]
                } else {
                    vec!["flag", "move", "label", "snooze", "spam", "unread"]
                };
                let state = ui.get_reader_state();
                let entries = actions
                    .iter()
                    .map(|action| {
                        let label = match *action {
                            "unread" => "Als ungelesen markieren",
                            "flag" if !bulk && state.flagged => "Markierung entfernen",
                            "flag" => "Markieren",
                            "move" => "Verschieben …",
                            "label" => "Label …",
                            "snooze" => "Später …",
                            "spam" if state.in_junk => "Kein Spam",
                            _ => "Als Spam markieren",
                        };
                        entry(label, Image::default(), *action == "spam")
                    })
                    .collect();
                ("Aktionen".to_string(), entries, Choice::More { threads, actions })
            }
        };
        app.choice = choice;
        drop(app);
        ui.set_choice_title(title.into());
        ui.set_choice_entries(ModelRc::new(VecModel::from(entries)));
        ui.invoke_show_choice();
    }

    fn chosen(&self, index: usize) {
        let choice = std::mem::replace(&mut self.app.borrow_mut().choice, Choice::None);
        let result = {
            let mut app = self.app.borrow_mut();
            match choice {
                Choice::Move { threads, folders } => {
                    folders.get(index).map(|folder| app.mailbox.move_to(&threads, folder))
                }
                Choice::Label { threads, labels } => {
                    labels.get(index).map(|(keyword, name)| app.mailbox.toggle_label(&threads, keyword, name))
                }
                Choice::Snooze { threads, options } => options.get(index).map(|(name, until)| {
                    let when = name.split(" (").next().unwrap_or(name).to_lowercase();
                    let when =
                        name.split_once('(').map(|(_, rest)| rest.trim_end_matches(')').to_string()).unwrap_or(when);
                    app.mailbox.snooze(&threads, *until, &when)
                }),
                Choice::More { threads, actions } => {
                    drop(app);
                    let Some(action) = actions.get(index).copied() else { return };
                    // The next dialog opens once this one is gone.
                    let ctx = self.clone();
                    slint::Timer::single_shot(Duration::from_millis(10), move || {
                        let bulk = !ctx.app.borrow().checked.is_empty();
                        match action {
                            "move" | "label" | "snooze" => ctx.ask(action, threads, bulk),
                            _ => ctx.action(action, bulk),
                        }
                    });
                    return;
                }
                Choice::SearchHelp => {
                    drop(app);
                    if let Some(operator) = SEARCH_OPERATORS.get(index)
                        && let Some(ui) = self.ui()
                    {
                        let text = with_search_term(&ui.get_search_text(), operator.example);
                        ui.set_search_text(text.into());
                        ui.invoke_focus_search();
                    }
                    return;
                }
                Choice::Shortcuts | Choice::None => return,
            }
        };
        if let Some(result) = result {
            self.finish(result, true);
        }
    }

    fn delete_for_good(&self) {
        let doomed = std::mem::take(&mut self.app.borrow_mut().doomed);
        let result = self.app.borrow().mailbox.delete_forever(&doomed);
        self.finish(result, false);
    }

    /// After an action: the list and counts follow the store, the toast says what happened.
    fn finish(&self, result: uwumail_core::Result<Done>, undoable: bool) {
        let Some(ui) = self.ui() else { return };
        // Which conversation was open before the action: the engine's change may reload the list first.
        let open = ui.get_current_thread();
        let open_id = self.app.borrow().open.clone();
        // Mail on a server: the engine changes it there and in the store, then the page follows.
        if let Ok(Done { remote: Some(_), .. }) = &result {
            let Ok(mut done) = result else { return };
            let remote = done.remote.take().expect("checked above");
            return self.remote(
                move |engine| async move { remote.run(&engine).await },
                move |ctx, sent| ctx.settle(sent.map(|()| done), undoable, open, open_id),
            );
        }
        self.settle(result, undoable, open, open_id);
    }

    fn settle(&self, result: uwumail_core::Result<Done>, undoable: bool, open: i32, open_id: Option<String>) {
        let Some(ui) = self.ui() else { return };
        match result {
            Ok(done) => {
                let mut app = self.app.borrow_mut();
                app.checked.clear();
                app.undo = if undoable { done.undo } else { None };
                let can_undo = app.undo.is_some();
                reload(&ui, &mut app);
                // The open conversation left: on to the one now in its place (none on a phone).
                let still = open_id.as_ref().and_then(|id| app.listing.threads.iter().position(|t| &t.id == id));
                drop(app);
                match still {
                    Some(index) => {
                        ui.set_current_thread(index as i32);
                        let mut app = self.app.borrow_mut();
                        show_reader(&ui, &mut app, &self.body);
                    }
                    None if done.left_view && open >= 0 => {
                        let count = self.app.borrow().listing.threads.len() as i32;
                        if ui.get_form() == Form::Phone || count == 0 {
                            ui.set_current_thread(-1);
                        } else {
                            let next = open.min(count - 1);
                            ui.set_current_thread(next);
                            self.open_thread(next);
                        }
                    }
                    None => {}
                }
                self.show_toast(&done.text, if can_undo { "Rückgängig" } else { "" }, false);
            }
            Err(err) => self.show_toast(&err.message, "", true),
        }
    }

    /// A clicked `mailto:` link (Windows). The composer takes it over once it is part of the app;
    /// until then the window says whom the new mail would be for.
    #[cfg(windows)]
    fn mailto(&self, draft: uwumail_core::mailto::MailtoDraft) {
        let to: Vec<&str> = draft.to.iter().map(|address| address.email.as_str()).collect();
        let text = if to.is_empty() { "Neue Mail".to_string() } else { format!("Neue Mail an {}", to.join(", ")) };
        self.show_toast(&text, "", false);
    }

    fn show_toast(&self, text: &str, action: &str, error: bool) {
        let Some(ui) = self.ui() else { return };
        ui.set_toast_text(text.into());
        ui.set_toast_action(action.into());
        ui.set_toast_error(error);
        let weak = self.ui.clone();
        self.toast.start(slint::TimerMode::SingleShot, Duration::from_secs(if error { 9 } else { 5 }), move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_toast_text(SharedString::new());
            }
        });
    }

    fn hide_toast(&self) {
        self.toast.stop();
        if let Some(ui) = self.ui() {
            ui.set_toast_text(SharedString::new());
        }
    }

    /// The toast's button: undo, or install the update it announced.
    fn toast_acted(&self) {
        let update = self.ui().is_some_and(|ui| ui.get_toast_action() == UPDATE_ACTION);
        if update {
            self.hide_toast();
            shell::send(Command::InstallUpdate);
        } else if !sections::take_undo() {
            self.undo();
        }
    }

    /// Carries out what came from outside the window (menu bar, Dock, a link, the updater).
    fn command(&self, command: Command, composer: &composer::Composer) {
        let Some(ui) = self.ui() else { return };
        match command {
            Command::Show => self.show_window(),
            Command::Section(section) => {
                self.show_window();
                ui.set_section(section);
            }
            Command::NewMail | Command::Reply | Command::ReplyAll | Command::Forward => {
                let mode = match command {
                    Command::Reply => 1,
                    Command::ReplyAll => 2,
                    Command::Forward => 3,
                    _ => 0,
                };
                self.show_window();
                ui.set_section(0);
                ui.invoke_compose(mode);
            }
            Command::Mailto(url) => match uwumail_core::mailto::from_args([url.as_str()]) {
                Some(draft) => {
                    self.show_window();
                    ui.set_section(0);
                    composer.mailto(draft);
                }
                None => body::log("not a mailto: link"),
            },
            Command::Action("undo") => self.undo(),
            Command::Action(name) => {
                ui.set_section(0);
                self.action(name, false);
            }
            Command::Go(place) => {
                let (view, name) = match place {
                    "sent" => (MailboxView::Unified { role: UnifiedRole::Sent }, "Gesendet"),
                    "drafts" => (MailboxView::Unified { role: UnifiedRole::Drafts }, "Entwürfe"),
                    "flagged" => (MailboxView::Unified { role: UnifiedRole::Flagged }, "Markiert"),
                    _ => (MailboxView::Unified { role: UnifiedRole::Inbox }, "Alle Posteingänge"),
                };
                self.show_window();
                ui.set_section(0);
                self.open_view(view, name);
            }
            Command::Refresh => self.refresh(true),
            Command::Search => {
                self.show_window();
                ui.set_section(0);
                ui.invoke_focus_search();
            }
            Command::Shortcuts => {
                self.show_window();
                self.shortcuts();
            }
            Command::Open(url) => {
                if let Err(err) = open_externally(url) {
                    self.show_toast(&format!("Nicht geöffnet: {err}"), "", true);
                }
            }
            Command::CheckUpdates => self.check_updates(),
            Command::Notice(text) => self.show_toast(&text, "", false),
            Command::UpdateReady(version) => {
                #[cfg(target_os = "macos")]
                macos::update_ready(&version);
                self.show_toast(&format!("UwUMail {version} ist bereit"), UPDATE_ACTION, false);
            }
            Command::InstallUpdate =>
            {
                #[cfg(all(feature = "self-update", target_os = "macos"))]
                match updates::install_now() {
                    Ok(()) => {
                        let _ = slint::quit_event_loop();
                    }
                    Err(err) => self.show_toast(&err, "", true),
                }
            }
            Command::Quit => {
                let _ = slint::quit_event_loop();
            }
        }
    }

    /// New mail rings while UwUMail isn't in front (macOS; elsewhere with the desktop packages).
    fn notify(&self, event: &uwumail_core::model::EngineEvent) {
        #[cfg(target_os = "macos")]
        if let Some(online) = &self.app.borrow().online {
            for (tag, title, body) in notifications::for_event(&online.engine, event, macos::is_active()) {
                macos::notify(&tag, &title, &body);
            }
        }
        #[cfg(not(target_os = "macos"))]
        let _ = event;
    }

    fn show_window(&self) {
        let Some(ui) = self.ui() else { return };
        if let Err(err) = ui.show() {
            body::log(&format!("no window: {err}"));
        }
        #[cfg(target_os = "macos")]
        macos::activate();
    }

    /// "Nach Updates suchen …" in the app menu.
    fn check_updates(&self) {
        #[cfg(all(feature = "self-update", target_os = "macos"))]
        {
            if !updates::available() {
                self.show_toast("Diese UwUMail aktualisiert sich nicht selbst", "", false);
                return;
            }
            self.show_toast("Suche nach Updates …", "", false);
            std::thread::spawn(|| {
                shell::send(match updates::check(updates::Channel::default()) {
                    Ok(Some(update)) => Command::UpdateReady(update.version),
                    Ok(None) => Command::Notice("UwUMail ist auf dem neuesten Stand".into()),
                    Err(err) => Command::Notice(err),
                })
            });
        }
        #[cfg(not(all(feature = "self-update", target_os = "macos")))]
        self.show_toast(
            if cfg!(feature = "store") {
                "Updates kommen aus dem App Store"
            } else {
                "Diese UwUMail aktualisiert sich nicht selbst"
            },
            "",
            false,
        );
    }

    fn undo(&self) {
        let undo = self.app.borrow_mut().undo.take();
        let Some(undo) = undo else { return };
        let result = self.app.borrow_mut().mailbox.undo(undo);
        self.hide_toast();
        if let Ok(Some(remote)) = result {
            return self.remote(move |engine| async move { remote.run(&engine).await }, |ctx, sent| ctx.undone(sent));
        }
        self.undone(result.map(drop));
    }

    fn undone(&self, result: uwumail_core::Result<()>) {
        match result {
            Ok(()) => {
                if let Some(ui) = self.ui() {
                    let mut app = self.app.borrow_mut();
                    reload(&ui, &mut app);
                    if ui.get_current_thread() >= 0 {
                        show_reader(&ui, &mut app, &self.body);
                    }
                }
                self.show_toast("Rückgängig gemacht", "", false);
            }
            Err(err) => self.show_toast(&err.message, "", true),
        }
    }

    fn refresh(&self, said: bool) {
        let Some(ui) = self.ui() else { return };
        if said && let Some(online) = &self.app.borrow().online {
            online.engine.sync_now(None);
        }
        let mut app = self.app.borrow_mut();
        app.refreshed = Local::now();
        reload(&ui, &mut app);
        // A mailbox added before its first sync had no folders yet: once they are here, its inbox opens.
        let first_inbox = (ui.get_current_folder() < 0
            && matches!(app.view, MailboxView::Unified { role: UnifiedRole::Inbox }))
        .then(|| app.entries.iter().position(|e| e.role == Some(FolderRole::Inbox)))
        .flatten();
        drop(app);
        if let Some(index) = first_inbox {
            ui.set_current_folder(index as i32);
            self.open_place(index);
        }
        if said {
            self.show_toast("Aktualisiert", "", false);
        }
    }

    fn tick(&self) {
        let now = Local::now().timestamp();
        let wakeups = self.app.borrow().mailbox.wakeups.clone();
        if let Some(file) = wakeups {
            // The engine moves the mail back on the server; its change reloads the list.
            return self.remote(
                move |engine| async move { wakeups::wake(&engine, &file, now).await },
                |ctx, woke| ctx.woke(woke),
            );
        }
        let woke = self.app.borrow_mut().mailbox.wake_snoozed(now);
        self.woke(woke);
    }

    fn woke(&self, woke: uwumail_core::Result<usize>) {
        match woke {
            Ok(0) => {}
            Ok(n) => {
                self.refresh(false);
                self.show_toast(
                    &if n == 1 {
                        "Eine zurückgestellte Mail ist zurück".to_string()
                    } else {
                        format!("{n} zurückgestellte Mails sind zurück")
                    },
                    "",
                    false,
                );
            }
            Err(err) => body::log(&format!("snooze: {err}")),
        }
    }

    fn search(&self, text: &str) {
        let Some(ui) = self.ui() else { return };
        let mut app = self.app.borrow_mut();
        app.listing = Listing::new(app.view.clone(), Some(text.to_string()));
        show_list(&ui, &mut app);
        ui.invoke_focus_list();
    }

    fn search_help(&self) {
        let Some(ui) = self.ui() else { return };
        let entries: Vec<MenuEntry> = SEARCH_OPERATORS
            .iter()
            .map(|operator| MenuEntry {
                label: format!("{}  ·  {}", operator.example, operator_help(operator.key)).into(),
                icon: Image::default(),
                danger: false,
                heading: false,
                disabled: false,
            })
            .collect();
        self.app.borrow_mut().choice = Choice::SearchHelp;
        ui.set_choice_title("Suchoperatoren".into());
        ui.set_choice_entries(ModelRc::new(VecModel::from(entries)));
        ui.invoke_show_choice();
    }

    fn shortcuts(&self) {
        let Some(ui) = self.ui() else { return };
        let entries: Vec<MenuEntry> = SHORTCUTS
            .iter()
            .map(|(keys, what)| MenuEntry {
                label: format!("{keys}  ·  {what}").into(),
                icon: Image::default(),
                danger: false,
                heading: false,
                disabled: false,
            })
            .collect();
        self.app.borrow_mut().choice = Choice::Shortcuts;
        ui.set_choice_title("Tastenkürzel".into());
        ui.set_choice_entries(ModelRc::new(VecModel::from(entries)));
        ui.invoke_show_choice();
    }

    /// The mail shortcuts of the Tauri app (commands.ts). Answers whether `text` was one.
    fn key(&self, text: &str, ctrl: bool, shift: bool, alt: bool) -> bool {
        let Some(ui) = self.ui() else { return false };
        if alt {
            return false;
        }
        let key = |k: slint::platform::Key| SharedString::from(k);
        let lower = text.to_lowercase();
        if ctrl && lower == "k" {
            palette::open(&ui);
            return true;
        }
        // Outside the mail page only the palette and the shortcut list.
        if ui.get_section() != 0 && text != "?" {
            return false;
        }
        if ctrl {
            if lower == "a" {
                let mut app = self.app.borrow_mut();
                let ids: Vec<String> = app.listing.threads.iter().map(|t| t.id.clone()).collect();
                app.checked.extend(ids);
                show_checks(&ui, &app);
                return true;
            }
            return false;
        }
        // g, then i/s/d/f within a second.
        let after_g = self.app.borrow_mut().g_at.take().is_some_and(|at| at.elapsed() < Duration::from_secs(1));
        if after_g {
            let place = match lower.as_str() {
                "i" => Some((MailboxView::Unified { role: UnifiedRole::Inbox }, "Alle Posteingänge")),
                "s" => Some((MailboxView::Unified { role: UnifiedRole::Sent }, "Gesendet")),
                "d" => Some((MailboxView::Unified { role: UnifiedRole::Drafts }, "Entwürfe")),
                "f" => Some((MailboxView::Unified { role: UnifiedRole::Flagged }, "Markiert")),
                "p" | "b" if workspaces::enabled() => {
                    use uwumail_core::workspaces::Workspace;
                    workspaces::switch(if lower == "b" { Workspace::Business } else { Workspace::Private });
                    return true;
                }
                _ => None,
            };
            if let Some((view, name)) = place {
                self.open_view(view, name);
                return true;
            }
        }
        let count = self.app.borrow().listing.threads.len() as i32;
        let current = ui.get_current_thread();
        match text {
            "j" | "k" => {
                let next = if text == "j" { current + 1 } else { current - 1 };
                if (0..count).contains(&next) {
                    ui.invoke_select_thread(next);
                }
            }
            "g" => self.app.borrow_mut().g_at = Some(Instant::now()),
            "e" => self.action("archive", false),
            "#" => self.action("delete", false),
            "v" => self.action("move", false),
            "b" => self.action("snooze", false),
            "l" => self.action("label", false),
            "!" => self.action("spam", false),
            "s" => self.action("flag", false),
            "u" => self.action("unread", false),
            "z" => self.undo(),
            "/" => ui.invoke_focus_search(),
            "?" => self.shortcuts(),
            "x" => {
                if current >= 0 {
                    self.pick(current as usize, true, false);
                }
            }
            "I" | "i" if shift || text == "I" => {
                let result = {
                    let app = self.app.borrow();
                    app.mailbox.mark_all_read(&app.view)
                };
                self.finish(result, true);
            }
            _ if text == key(slint::platform::Key::Delete).as_str() => self.action("delete", false),
            _ if text == key(slint::platform::Key::Escape).as_str() => {
                let mut app = self.app.borrow_mut();
                if !app.checked.is_empty() {
                    app.checked.clear();
                    show_checks(&ui, &app);
                } else if app.listing.query.search.is_some() || !ui.get_search_text().is_empty() {
                    ui.set_search_text(SharedString::new());
                    app.listing = Listing::new(app.view.clone(), None);
                    show_list(&ui, &mut app);
                } else if current >= 0 {
                    ui.set_current_thread(-1);
                } else {
                    return false;
                }
            }
            _ => return false,
        }
        true
    }

    /// A link in the page was clicked: an attachment of ours, or a link to check and ask about.
    fn clicked_link(&self, url: &str) {
        if let Some((action, id)) = reader::attachment_action(url) {
            self.attachment(&action, &id);
            return;
        }
        let Some(ui) = self.ui() else { return };
        let warning = reader::link_warning(url, &self.app.borrow().link_texts);
        let Some(warning) = warning else { return };
        let openable = uwumail_core::links::external_url(&warning.check.href).is_ok();
        self.app.borrow_mut().link = openable.then(|| warning.check.href.clone());
        // On a phone a link with nothing to warn about opens at once, like in any mail app; the
        // question is for the links the check has doubts about.
        if cfg!(any(target_os = "android", target_os = "ios")) && openable && warning.reasons.is_empty() {
            self.open_link();
            return;
        }
        ui.set_link_address(warning.address.into());
        ui.set_link_reasons(warning.reasons.join("\n").into());
        ui.set_link_openable(openable);
        ui.invoke_show_link();
    }

    fn open_link(&self) {
        let Some(link) = self.app.borrow_mut().link.take() else { return };
        match uwumail_core::links::external_url(&link) {
            Ok(url) => {
                if let Err(err) = open_externally(&url) {
                    self.show_toast(&format!("Der Link ließ sich nicht öffnen: {err}"), "", true);
                }
            }
            Err(err) => self.show_toast(&err.message, "", true),
        }
    }

    fn attachment(&self, action: &str, id: &str) {
        if self.app.borrow().online.is_some() {
            let (action, id) = (action.to_string(), id.to_string());
            let wanted = id.clone();
            return self.remote(
                move |engine| async move { engine.attachment(&wanted).await },
                move |ctx, file| ctx.use_attachment(&action, &id, file),
            );
        }
        let file = self.app.borrow().mailbox.attachment(id);
        self.use_attachment(action, id, file);
    }

    fn use_attachment(
        &self,
        action: &str,
        id: &str,
        file: uwumail_core::Result<uwumail_core::attachments::AttachmentFile>,
    ) {
        match file {
            Ok(file) => extras::attachment(self, action, id, file),
            Err(err) => self.show_toast(&err.message, "", true),
        }
    }

    /// Opens an attachment with the system's app or saves it to Downloads, once it may (see
    /// `extras::attachment`).
    fn deliver(&self, action: &str, file: &uwumail_core::attachments::AttachmentFile) {
        if action == "open" {
            if let Err(err) = open_externally(&file.path.to_string_lossy()) {
                self.show_toast(&format!("Der Anhang ließ sich nicht öffnen: {err}"), "", true);
            }
            return;
        }
        match save_download(&file.path, &file.filename) {
            Ok(saved) => self.show_toast(
                &format!(
                    "Gespeichert: {}",
                    saved.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
                ),
                "",
                false,
            ),
            Err(err) => self.show_toast(&format!("Nicht gespeichert: {err}"), "", true),
        }
    }
}

/// The search operators in German, for the help.
fn operator_help(key: &str) -> &'static str {
    match key {
        "from" => "von wem",
        "to" => "an wen (An oder Cc)",
        "subject" => "im Betreff",
        "phrase" => "genau diese Wörter",
        "hasAttachment" => "mit Anhang",
        "unread" => "ungelesen",
        "flagged" => "markiert",
        "after" => "ab einem Tag (JJJJ-MM-TT)",
        "before" => "vor einem Tag (JJJJ-MM-TT)",
        _ => "",
    }
}

/// The keys `?` lists (as `commands.ts` of the Tauri app).
const SHORTCUTS: [(&str, &str); 21] = [
    ("j / k, ↓ / ↑", "nächste / vorige Unterhaltung"),
    ("Umschalt+↓ / ↑", "Auswahl erweitern"),
    ("Pos1 / Ende", "zum Anfang / ans Ende (lädt den Rest)"),
    ("x", "auswählen"),
    ("Strg+A", "alle geladenen auswählen"),
    ("e", "archivieren"),
    ("# / Entf", "löschen"),
    ("v", "verschieben"),
    ("l", "Label"),
    ("b", "später"),
    ("!", "Spam"),
    ("s", "markieren"),
    ("u", "als ungelesen markieren"),
    ("Umschalt+I", "alles als gelesen markieren"),
    ("z", "rückgängig"),
    ("/", "suchen"),
    ("g i/s/d/f", "Eingang, Gesendet, Entwürfe, Markiert"),
    ("g p / g b", "Privat / Business (wenn getrennt)"),
    ("Esc", "Auswahl, Suche oder Mail schließen"),
    ("Strg+K", "Befehlspalette"),
    ("?", "diese Liste"),
];

fn same_view(a: &MailboxView, b: &MailboxView) -> bool {
    format!("{a:?}") == format!("{b:?}")
}

/// The sidebar's rows from `app.entries`.
fn show_sidebar(ui: &AppWindow, app: &mut App) {
    if let Ok(entries) = mail::sidebar(&app.mailbox.store) {
        app.entries = entries;
    }
    app.label_names = app
        .mailbox
        .store
        .assist_labels()
        .map(|labels| labels.into_iter().map(|l| (l.keyword, l.name)).collect())
        .unwrap_or_default();
    let rows: Vec<SidebarRow> = app
        .entries
        .iter()
        .map(|entry| SidebarRow {
            heading: entry.view.is_none(),
            label: entry.label.clone().into(),
            unread: entry.unread as i32,
            dot: entry.color.map(rgb).unwrap_or(slint::Color::from_argb_u8(0, 0, 0, 0)),
            icon: entry.icon.index(),
            depth: entry.depth as i32,
        })
        .collect();
    let row = app.entries.iter().position(|e| e.view.as_ref().is_some_and(|v| same_view(v, &app.view)));
    ui.set_sidebar(ModelRc::new(VecModel::from(rows)));
    ui.set_current_folder(row.map_or(-1, |i| i as i32));
    show_unread(ui, mail::inbox_unread(&app.mailbox.store).unwrap_or_default());
}

/// The inbox's unread count: the Mail tab's badge, and on macOS the Dock icon's.
fn show_unread(ui: &AppWindow, count: u32) {
    ui.set_unread(count as i32);
    #[cfg(target_os = "macos")]
    macos::set_badge(count as usize);
}

/// Only the counts changed: the sidebar's numbers and the Mail tab's badge.
fn show_counts(ui: &AppWindow, app: &mut App) {
    let Ok(entries) = mail::sidebar(&app.mailbox.store) else { return };
    if entries.len() != app.entries.len() {
        return show_sidebar(ui, app);
    }
    let model = ui.get_sidebar();
    for (i, entry) in entries.iter().enumerate() {
        if let Some(mut row) = model.row_data(i)
            && row.unread != entry.unread as i32
        {
            row.unread = entry.unread as i32;
            model.set_row_data(i, row);
        }
    }
    app.entries = entries;
    show_unread(ui, mail::inbox_unread(&app.mailbox.store).unwrap_or_default());
}

/// Opens `app.view` from its top, without a search.
fn show_view(ui: &AppWindow, app: &mut App) {
    app.listing = Listing::new(app.view.clone(), None);
    app.checked.clear();
    app.anchor = None;
    show_list(ui, app);
}

/// A fresh list for `app.listing` (a view or a search), from its first page.
fn show_list(ui: &AppWindow, app: &mut App) {
    let App { listing, mailbox, .. } = &mut *app;
    if let Err(err) = listing.load_page(&mailbox.store) {
        body::log(&format!("list: {err}"));
    }
    // A new model per list, so it starts at its top.
    app.rows = Rc::new(VecModel::default());
    append_rows(app);
    let name = match &app.listing.query.search {
        Some(search) => format!("Suche: {search}"),
        None => app.view_name.clone(),
    };
    ui.set_folder_name(name.into());
    ui.set_searching(app.listing.query.search.is_some());
    ui.set_threads(ModelRc::from(app.rows.clone()));
    ui.set_current_thread(-1);
    app.open = None;
    close_assist(ui, app);
    show_checks(ui, app);
    show_status(ui, app);
}

/// The same list again after a change, as far as it was loaded; the open row stays open.
fn reload(ui: &AppWindow, app: &mut App) {
    let open = app.open.clone();
    let App { listing, mailbox, .. } = &mut *app;
    if let Err(err) = listing.reload(&mailbox.store) {
        body::log(&format!("list: {err}"));
    }
    let now = Local::now();
    let rows = rows_for(&app.listing.threads, &app.checked, &app.label_names, now);
    app.rows.set_vec(rows);
    let index = open.as_ref().and_then(|id| app.listing.threads.iter().position(|t| &t.id == id));
    ui.set_current_thread(index.map_or(-1, |i| i as i32));
    if index.is_none() {
        app.open = None;
        close_assist(ui, app);
    }
    show_counts(ui, app);
    show_checks(ui, app);
    show_status(ui, app);
}

/// Adds the threads loaded since the last call to the rows.
fn append_rows(app: &mut App) {
    let start = app.rows.row_count();
    let now = Local::now();
    let before = start.checked_sub(1).and_then(|i| app.listing.threads.get(i));
    let mut previous = before.map(|t| mail::day_group(&t.last_date, now));
    for thread in app.listing.threads.iter().skip(start) {
        let group = mail::day_group(&thread.last_date, now);
        app.rows.push(thread_row(thread, &app.checked, &app.label_names, now, previous != Some(group), group));
        previous = Some(group);
    }
}

fn rows_for(
    threads: &[ThreadSummary],
    checked: &HashSet<String>,
    labels: &HashMap<String, String>,
    now: chrono::DateTime<Local>,
) -> Vec<ThreadRow> {
    let mut previous = None;
    threads
        .iter()
        .map(|thread| {
            let group = mail::day_group(&thread.last_date, now);
            let row = thread_row(thread, checked, labels, now, previous != Some(group), group);
            previous = Some(group);
            row
        })
        .collect()
}

fn show_checks(ui: &AppWindow, app: &App) {
    for (i, thread) in app.listing.threads.iter().enumerate() {
        let checked = app.checked.contains(&thread.id);
        if let Some(mut row) = app.rows.row_data(i)
            && row.checked != checked
        {
            row.checked = checked;
            app.rows.set_row_data(i, row);
        }
    }
    ui.set_checked_count(app.checked.len() as i32);
}

fn show_status(ui: &AppWindow, app: &App) {
    let count = app.listing.threads.len();
    let more = if app.listing.has_more() { "+" } else { "" };
    let status = match &app.listing.query.search {
        Some(_) if count == 1 => "1 Treffer".to_string(),
        Some(_) => format!("{count}{more} Treffer"),
        None if app.online.is_some() => format!("{count}{more} · Stand {}", app.refreshed.format("%H:%M")),
        None => format!("{count}{more} · Demo-Daten, Stand {}", app.refreshed.format("%H:%M")),
    };
    ui.set_sync_status(status.into());
}

/// The open conversation in the reader: its state above, its page in the web view.
fn show_reader(ui: &AppWindow, app: &mut App, body: &body::Body) {
    let index = ui.get_current_thread();
    let Some(summary) = app.listing.threads.get(index.max(0) as usize).filter(|_| index >= 0).cloned() else { return };
    let Ok(detail) = app.mailbox.thread(&summary.id) else { return };
    app.open = Some(summary.id.clone());
    let allowed = app.pictures.contains(&summary.id) && body::pictures_supported();
    let page = reader::page(&detail, allowed.then_some(body::picture_address as fn(&str) -> String));
    let roles: HashMap<String, Option<FolderRole>> =
        app.mailbox.store.folders(None).map(|f| f.into_iter().map(|f| (f.id, f.role)).collect()).unwrap_or_default();
    let role_of = |role| detail.messages.iter().all(|m| roles.get(&m.folder_id).copied().flatten() == Some(role));
    ui.set_reader_state(ReaderState {
        subject: if detail.thread.subject.is_empty() {
            "(Kein Betreff)".into()
        } else {
            detail.thread.subject.clone().into()
        },
        labels: label_text(&detail.thread.keywords, &app.label_names).into(),
        count: detail.messages.len() as i32,
        flagged: detail.thread.flagged,
        unread: detail.thread.unread_count > 0,
        in_trash: role_of(FolderRole::Trash),
        in_junk: role_of(FolderRole::Junk),
        warning: page.warning.clone().unwrap_or_default().into(),
        pictures_blocked: page.remote_pictures && !allowed && body::pictures_supported(),
    });
    app.link_texts = page.link_texts;
    body.show(ui, &page.html, allowed);
    show_invitation(ui, app, &detail.messages);
    extras::show(ui, app, &detail, ui.get_reader_state().in_junk);
    // Only a conversation newly opened resets the assistant: a reload keeps its summary running.
    if let Some(assist) = &app.assist
        && app.assisted.as_deref() != Some(summary.id.as_str())
    {
        let own = detail
            .messages
            .last()
            .and_then(|m| app.mailbox.store.account(&m.account_id).ok())
            .map(|a| a.email.to_lowercase())
            .unwrap_or_default();
        assist.open(ui, open_thread(&summary.id, &own, &detail.messages));
        app.assisted = Some(summary.id.clone());
    }
}

/// The reader closed: the assistant forgets the conversation (its answers stay for later).
fn close_assist(ui: &AppWindow, app: &mut App) {
    if app.assisted.take().is_some()
        && let Some(assist) = &app.assist
    {
        assist.close_thread(ui);
    }
}

/// The invitation card of the open conversation: asked of the engine once per mail, shown when
/// that mail is still the one open.
fn show_invitation(ui: &AppWindow, app: &App, messages: &[uwumail_core::model::Message]) {
    let wanted = app.online.as_ref().zip(invitation::newest_carrying(messages));
    let id = wanted.map(|(_, m)| m.id.clone()).unwrap_or_default();
    if ui.get_invitation_for() == id.as_str() {
        return;
    }
    ui.set_invitation_for(id.clone().into());
    ui.set_invitation(Invitation::default());
    ui.set_invitation_status(SharedString::new());
    ui.set_invitation_busy(false);
    if let Some((online, _)) = wanted {
        load_invitation(ui.as_weak(), online, id);
    }
}

fn load_invitation(weak: slint::Weak<AppWindow>, online: &Arc<engine::Online>, id: String) {
    invitation::load(online, &id.clone(), move |found| {
        if let Some(ui) = weak.upgrade()
            && ui.get_invitation_for() == id.as_str()
        {
            ui.set_invitation(found.unwrap_or_default());
        }
    });
}

fn label_text(keywords: &[String], names: &HashMap<String, String>) -> String {
    keywords.iter().filter_map(|k| names.get(k)).cloned().collect::<Vec<_>>().join(" · ")
}

fn thread_row(
    t: &ThreadSummary,
    checked: &HashSet<String>,
    labels: &HashMap<String, String>,
    now: chrono::DateTime<Local>,
    first_of_day: bool,
    group: DayGroup,
) -> ThreadRow {
    let first = t.participants.first();
    let sender = first.map(|a| a.name.clone().unwrap_or_else(|| a.email.clone())).unwrap_or_default();
    ThreadRow {
        initials: initials(&sender).into(),
        color: avatar_color(first.map(|a| a.email.as_str()).unwrap_or(&sender)),
        sender: sender.into(),
        subject: if t.subject.is_empty() { "(Kein Betreff)".into() } else { t.subject.clone().into() },
        snippet: t.snippet.clone().into(),
        date: mail::list_date(&t.last_date, now).into(),
        unread: t.unread_count > 0,
        flagged: t.flagged,
        attachment: t.has_attachments,
        checked: checked.contains(&t.id),
        day: group.label().into(),
        first_of_day,
        labels: label_text(&t.keywords, labels).into(),
        count: t.message_count as i32,
    }
}

/// Theme, motion and form factor for a new window (before it is shown).
fn apply_look(ui: &AppWindow, look: &Look) {
    let tokens = ui.global::<Tokens>();
    tokens.set_theme(look.theme_for(tokens.get_theme()));
    ui.global::<Motion>().set_reduced(look.reduced_motion);
    if let Some(form) = look.form {
        ui.set_forced_form(form.index());
        ui.global::<Metrics>().set_touch(form.touch());
        let (width, height) = form.size();
        ui.window().set_size(slint::LogicalSize::new(width, height));
    }
}

/// The native title bar in the window's theme (see `look::title_bar`).
pub(crate) fn follow_theme(window: &slint::Window, tokens: &Tokens<'_>) {
    look::title_bar(window, tokens.get_theme(), tokens.get_surface(), tokens.get_ink());
}

/// Nyu's poses: `UWUMAIL_NYU_DIR`, else `nyu/` next to the program, where a release build puts
/// them (the `nyu-assets` action, docs/design-export.md). Builds without them show no Nyu.
pub(crate) fn nyu_dir() -> Option<String> {
    std::env::var("UWUMAIL_NYU_DIR").ok().or_else(|| {
        let dir = std::env::current_exe().ok()?.parent()?.join("nyu");
        dir.is_dir().then(|| dir.to_string_lossy().into_owned())
    })
}

/// A pose that is missing or fails to load means no Nyu, never a broken image (Design 2.1).
pub(crate) fn nyu_pose(dir: &str, name: &str) -> Image {
    Image::load_from_path(&Path::new(dir).join(format!("{name}.webp"))).unwrap_or_default()
}

/// Follows the engine: synced or pushed changes reach the list, the counts and the sidebar.
fn follow_engine(ctx: &Ctx, mut events: tokio::sync::broadcast::Receiver<uwumail_core::model::EngineEvent>) {
    use tokio::sync::broadcast::error::{RecvError, TryRecvError};
    use uwumail_core::model::EngineEvent;
    let ctx = ctx.clone();
    let follow = slint::spawn_local(async move {
        loop {
            let mut changed = match events.recv().await {
                Ok(event) => {
                    ctx.notify(&event);
                    matches!(event, EngineEvent::MailChanged { .. } | EngineEvent::MailReceived { .. })
                }
                Err(RecvError::Lagged(_)) => true,
                Err(RecvError::Closed) => return,
            };
            // A sync sends many at once: one reload for all that are waiting.
            loop {
                match events.try_recv() {
                    Ok(event) => {
                        ctx.notify(&event);
                        changed |= matches!(event, EngineEvent::MailChanged { .. } | EngineEvent::MailReceived { .. });
                    }
                    Err(TryRecvError::Lagged(_)) => changed = true,
                    Err(_) => break,
                }
            }
            if changed {
                ctx.refresh(false);
            }
        }
    });
    if let Err(err) = follow {
        body::log(&format!("no event loop: {err}"));
    }
}

/// The file name the engine keeps its database under in its data folder.
const ENGINE_DB: &str = "uwumail.db";

/// The engine's database, the demo store, or a migrated copy of a real one in a temporary folder,
/// and the folder an engine of the assistant's own can open it in (`None` online, or for a
/// `UWUMAIL_DEMO_DB` file not named `uwumail.db`).
fn open_store(
    online: Option<&engine::Online>,
) -> Result<(tempfile::TempDir, Store, Option<std::path::PathBuf>), Box<dyn Error>> {
    let dir = tempfile::tempdir()?;
    if let Some(online) = online {
        return Ok((dir, Store::open(&online.database())?, None));
    }
    let own = dir.path().to_path_buf();
    let (store, data_dir) = match std::env::var_os("UWUMAIL_NATIVE_STORE") {
        Some(path) => {
            let copy = own.join(ENGINE_DB);
            std::fs::copy(&path, &copy)?;
            (Store::open(&copy)?, Some(own))
        }
        None => {
            // UWUMAIL_DEMO_DB keeps the demo store in a file, e.g. to give the Tauri app the same mail.
            let (store, data_dir) = match std::env::var_os("UWUMAIL_DEMO_DB") {
                Some(path) => {
                    let path = Path::new(&path);
                    let engine = path.file_name().is_some_and(|name| name == ENGINE_DB);
                    (Store::open(path)?, engine.then(|| path.parent().unwrap_or(Path::new(".")).to_path_buf()))
                }
                None => (Store::open(&own.join(ENGINE_DB))?, Some(own)),
            };
            if store.accounts()?.is_empty() {
                let count = std::env::var("UWUMAIL_DEMO_COUNT").ok().and_then(|n| n.parse().ok()).unwrap_or(5000);
                demo::seed(&store, count, uwumail_core::mime::now())?;
            }
            (store, data_dir)
        }
    };
    Ok((dir, store, data_dir))
}

/// The engine over the same database. Keys live in memory only: the native app has no keychain
/// yet, so providers with a key are set up again per start (Phase 4 brings the settings).
fn open_engine(runtime: &tokio::runtime::Runtime, data_dir: &Path) -> Result<Engine, Box<dyn Error>> {
    let _inside = runtime.enter();
    let engine = Engine::new(EngineOptions {
        data_dir: data_dir.to_path_buf(),
        secrets: Arc::new(uwumail_core::secrets::MemorySecrets::default()),
        open_url: Arc::new(|_| {}),
        recognizer: None,
    })?;
    let demo = std::env::var_os("UWUMAIL_NATIVE_STORE").is_none()
        && std::env::var("UWUMAIL_DEMO_AI").map_or(true, |value| value != "0");
    if demo && let Err(err) = runtime.block_on(demo_model(&engine)) {
        body::log(&format!("no demo model: {err}"));
    }
    Ok(engine)
}

/// The demo's model on this computer, set up as this device's provider (its port changes per start).
async fn demo_model(engine: &Engine) -> Result<(), Box<dyn Error>> {
    const NAME: &str = "Demo-Modell";
    // UWUMAIL_DEMO_AI_URL points it at a real model instead, e.g. Ollama on http://127.0.0.1:11434
    // (its model then comes from UWUMAIL_DEMO_AI_MODEL).
    let base_url = match std::env::var("UWUMAIL_DEMO_AI_URL") {
        Ok(url) => url,
        Err(_) => format!("http://127.0.0.1:{}/v1", demo::model_server().await?),
    };
    let model = std::env::var("UWUMAIL_DEMO_AI_MODEL").unwrap_or_else(|_| "demo".into());
    let providers = engine.assist_providers("device").await?;
    let existing = providers.as_array().into_iter().flatten().find(|p| p["name"] == NAME);
    match existing.and_then(|p| p["id"].as_str()) {
        Some(id) => {
            let patch = serde_json::json!({ "baseUrl": base_url, "model": model });
            engine.assist_update_provider("device", id, patch).await?
        }
        None => {
            let input = serde_json::json!({ "name": NAME, "kind": "ollama", "baseUrl": base_url, "model": model });
            engine.assist_create_provider("device", input).await?;
        }
    }
    Ok(())
}

/// The conversation as the assistant needs it: "Summarize" alone means its newest mail that came
/// in (not one of the account's own), or else its newest mail at all; drafts are left out.
fn open_thread(thread_id: &str, own: &str, messages: &[uwumail_core::model::Message]) -> assist::OpenThread {
    let sent: Vec<_> = messages.iter().filter(|m| !m.flags.draft).collect();
    let received = sent.iter().rev().find(|m| m.from.email.to_lowercase() != own);
    let mail = received.or(sent.last()).map(|m| m.id.clone()).unwrap_or_default();
    assist::OpenThread {
        thread_id: thread_id.to_string(),
        account_id: messages.first().map(|m| m.account_id.clone()).unwrap_or_default(),
        mail_id: mail,
        count: sent.len(),
    }
}

/// Opens a web address or a file with what the system has for it.
pub(crate) fn open_externally(target: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
        let (verb, file) = (wide("open"), wide(target));
        // SAFETY: both strings are NUL-terminated and live across the call.
        let result = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                verb.as_ptr(),
                file.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            )
        };
        if result as isize > 32 { Ok(()) } else { Err(format!("Fehler {}", result as isize)) }
    }
    #[cfg(target_os = "macos")]
    {
        macos::open(target)
    }
    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("xdg-open").arg(target).spawn().map(drop).map_err(|e| e.to_string())
    }
    // Web and mail addresses go to the system; files (attachments) wait for a share sheet.
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        if target.contains("://") || target.starts_with("mailto:") {
            body::open_url(target)
        } else {
            Err("auf diesem Gerät noch nicht".into())
        }
    }
}

/// Copies a file into the Downloads folder under a name that is free there.
fn save_download(source: &Path, name: &str) -> std::io::Result<PathBuf> {
    let home =
        std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from).unwrap_or_default();
    let folder = home.join("Downloads");
    std::fs::create_dir_all(&folder)?;
    let clean = uwumail_core::attachments::safe_filename(name);
    let (stem, extension) = match clean.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => (stem.to_string(), format!(".{extension}")),
        _ => (clean.clone(), String::new()),
    };
    let mut target = folder.join(&clean);
    let mut n = 2;
    while target.exists() {
        target = folder.join(format!("{stem} ({n}){extension}"));
        n += 1;
    }
    std::fs::copy(source, &target)?;
    uwumail_core::attachments::mark_from_internet(&target);
    Ok(target)
}

fn rgb(color: u32) -> slint::Color {
    slint::Color::from_argb_encoded(0xff00_0000 | color)
}

/// One of the six avatar tints, stable per address: `avatarColor()` of UwUSuite Design (a Java
/// string hash over UTF-16 code units of the lower-cased seed).
fn avatar_color(seed: &str) -> i32 {
    let hash =
        seed.to_lowercase().encode_utf16().fold(0i32, |hash, unit| hash.wrapping_mul(31).wrapping_add(i32::from(unit)));
    (hash.unsigned_abs() % 6) as i32
}

fn initials(name: &str) -> String {
    name.split_whitespace().filter_map(|w| w.chars().next()).take(2).flat_map(char::to_uppercase).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The engine summarizes a demo mail with the demo model, streamed piece by piece, and the
    /// demo mailbox's features say it can.
    #[test]
    fn the_demo_model_summarizes_through_the_engine() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join(ENGINE_DB)).unwrap();
        demo::seed(&store, 3, uwumail_core::mime::now()).unwrap();
        let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
        let engine = open_engine(&runtime, dir.path()).unwrap();
        let view = mail::sidebar(&store).unwrap().into_iter().find(|e| e.label == "Posteingang").unwrap().view.unwrap();
        let MailboxView::Folder { account_id, .. } = &view else { panic!("{view:?}") };
        let account_id = account_id.clone();
        let features = runtime.block_on(engine.assist_features(&account_id)).unwrap().unwrap();
        assert_eq!(features["summarize"], true);

        let mut listing = Listing::new(view, None);
        listing.load_page(&store).unwrap();
        let thread = listing.threads.iter().find(|t| t.message_count == 1).unwrap().id.clone();
        let detail = store.get_thread(&thread, false).unwrap();
        let open = open_thread(&thread, "mini@example.com", &detail.messages);
        assert_eq!((open.count, open.mail_id.as_str()), (1, detail.messages[0].id.as_str()));

        let pieces = Arc::new(std::sync::Mutex::new(Vec::new()));
        let sink: uwumail_core::assist::StreamSink = {
            let pieces = pieces.clone();
            Arc::new(move |event| {
                if let uwumail_core::assist::StreamEvent::Delta { text } = event {
                    pieces.lock().unwrap().push(text);
                }
            })
        };
        let request = serde_json::json!({ "threadId": thread, "language": "de" });
        let answer = runtime.block_on(engine.assist_summarize(request, Some("t"), Some(sink))).unwrap();
        assert_eq!(answer["summary"], demo::DEMO_SUMMARY);
        assert_eq!(answer["providerName"], "Demo-Modell");
        let pieces = pieces.lock().unwrap();
        assert!(pieces.len() > 10, "streamed in pieces: {pieces:?}");
        assert_eq!(pieces.concat(), demo::DEMO_SUMMARY);
        // On 127.0.0.1: no consent was asked for, and the request counts in the usage.
        let usage = runtime.block_on(engine.assist_usage("device", Some(30), None)).unwrap();
        assert_eq!(usage["days"][0]["requests"], 1);
        // A second start finds the demo provider and points it at the new port instead of adding one.
        runtime.block_on(demo_model(&engine)).unwrap();
        let providers = runtime.block_on(engine.assist_providers("device")).unwrap();
        assert_eq!(providers.as_array().unwrap().len(), 1);

        // The checks of a mail: a new label proposed, made and then found fitting; the coffee as a
        // date, with the words it rests on.
        let mail = detail.messages[0].id.clone();
        let labels = runtime.block_on(engine.assist_suggest_labels(&mail, Some("de"), Some(true))).unwrap();
        assert_eq!(labels["newLabels"][0]["name"], demo::DEMO_LABEL, "{labels}");
        let input = serde_json::json!({ "name": demo::DEMO_LABEL, "description": "Treffen", "color": "#7c3aed" });
        runtime.block_on(engine.assist_create_label("device", input, Some("de"))).unwrap();
        let labels = runtime.block_on(engine.assist_suggest_labels(&mail, Some("de"), Some(true))).unwrap();
        let fits: Vec<_> = labels["verdicts"].as_array().unwrap().iter().filter(|v| v["fits"] == true).collect();
        assert_eq!(fits.len(), 1, "{labels}");
        assert_eq!(fits[0]["name"], demo::DEMO_LABEL);
        let events = runtime.block_on(engine.assist_extract_events(&mail, false)).unwrap();
        assert_eq!(events["events"][0]["title"], "Kaffee im Café Lindenblatt", "{events}");
        assert_eq!(events["events"][0]["start"], "2027-01-15T15:00:00");
    }

    #[test]
    fn initials_of_names() {
        assert_eq!(initials("leni lange"), "LL");
        assert_eq!(initials(""), "");
    }

    #[test]
    fn avatar_colors_match_the_design_package() {
        // Values of avatarColor() in @uwusuite/design 2.1 (node: AVATAR_COLORS.indexOf(...)).
        assert_eq!(avatar_color("leni@example.com"), avatar_color("LENI@example.com"));
        for seed in ["", "a", "mini@example.com", "Ünïcödé 🐱"] {
            assert!((0..6).contains(&avatar_color(seed)), "{seed}");
        }
        assert_eq!(avatar_color(""), 0);
        // "a" = 97, 97 % 6 = 1 (violet); "ab" = 97 * 31 + 98 = 3105, 3105 % 6 = 3 (mint).
        assert_eq!(avatar_color("a"), 1);
        assert_eq!(avatar_color("ab"), 3);
    }

    #[test]
    fn rows_group_by_day_and_carry_labels() {
        let store = Store::open_in_memory().unwrap();
        demo::seed(&store, 400, uwumail_core::mime::now()).unwrap();
        let view = mail::sidebar(&store).unwrap().into_iter().find(|e| e.label == "Posteingang").unwrap().view.unwrap();
        let mut listing = Listing::new(view, None);
        listing.load_until(&store, usize::MAX).unwrap();
        let labels: HashMap<String, String> = [("rechnung".to_string(), "Rechnung".to_string())].into();
        let rows = rows_for(&listing.threads, &HashSet::new(), &labels, Local::now());
        // 400 mails seven minutes apart reach back two days: at least today and yesterday.
        let starts: Vec<&str> = rows.iter().filter(|r| r.first_of_day).map(|r| r.day.as_str()).collect();
        assert!(starts.len() >= 2, "{starts:?}");
        assert_eq!(starts[0], "Heute");
        assert!(rows[0].first_of_day);
        assert!(rows.iter().any(|r| r.labels == "Rechnung"));
        assert!(rows.iter().any(|r| r.attachment));
        assert!(rows.iter().any(|r| r.count == 2));
    }

    #[test]
    fn every_search_operator_has_help() {
        for operator in SEARCH_OPERATORS {
            assert!(!operator_help(operator.key).is_empty(), "{}", operator.key);
        }
    }
}
