//! UwUMail with a native Slint interface over `uwumail-core`, no Tauri and no web view for the
//! interface. Only the mail body is HTML, shown by the system web view (wry) laid over the reader
//! pane as a child window. The components (UwUSuite Design 2.1) live in `ui/components`, the shell
//! and the mail page in `ui/app.slint`, a gallery of all components in `ui/gallery.slint`
//! (`--bin gallery`).
//!
//! Data: a demo store made in memory (`UWUMAIL_DEMO_COUNT` mails, default 5000), or a copy of an
//! existing store (`UWUMAIL_NATIVE_STORE=<path to the app's database>`; the copy is migrated, the
//! original is never opened). `UWUMAIL_NYU_DIR` names a folder with Nyu's poses (`schlaeft.webp`,
//! `brief.webp`; without it there is no Nyu), `UWUMAIL_NATIVE_OPEN=1` opens the first mail
//! (for measuring), `UWUMAIL_DEMO_DB=<file>` keeps the demo store in that file,
//! `UWUMAIL_SHOT=<file.png>` saves a picture of the window after a second (`UWUMAIL_SHOT_MS`
//! milliseconds) and quits, `UWUMAIL_SECTION=<0..4>` opens Mail, Kalender, Kontakte, Assistent or
//! Einstellungen. Theme,
//! motion and form factor: see `look`.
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

mod accounts;
mod body;
mod contacts;
mod demo;
/// The engine of uwumail-core for what needs the servers (calendars, invitations, sending).
pub mod engine;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub mod gallery;
pub mod look;
mod settings;

use std::cell::RefCell;
use std::error::Error;
use std::path::Path;
use std::rc::Rc;
use std::time::Instant;

use slint::{ComponentHandle, Image, ModelRc, VecModel};

use look::Look;
use uwumail_core::model::{FolderRole, ListFilter, MailboxView, ThreadQuery, ThreadSummary};
use uwumail_core::store::{MAX_PAGE, Store};

slint::include_modules!();

struct State {
    store: Store,
    /// Per sidebar row: the account and folder it opens, `None` for headings.
    folders: Vec<Option<(String, String)>>,
    /// Per sidebar row: the folder's name.
    names: Vec<String>,
    threads: Vec<String>,
    /// The open folder's list: its query, the cursor of the next page (`None` at the end) and the
    /// rows shown so far, which later pages are appended to.
    query: Option<ThreadQuery>,
    cursor: Option<String>,
    rows: Rc<VecModel<ThreadRow>>,
}

/// Starts the app and runs it until its window closes (on a phone: for as long as the app lives).
pub fn run() -> Result<(), Box<dyn Error>> {
    let started = Instant::now();
    let (_dir, store) = open_store()?;
    let ui = AppWindow::new()?;
    let look = Look::from_env();
    apply_look(&ui, &look);
    if let Ok(dir) = std::env::var("UWUMAIL_NYU_DIR") {
        ui.set_nyu(nyu_pose(&dir, "schlaeft"));
        ui.set_nyu_idle(nyu_pose(&dir, "brief"));
    }

    let (rows, folders, unread) = sidebar(&store)?;
    let names = rows.iter().map(|row| row.label.to_string()).collect();
    ui.set_sidebar(ModelRc::new(VecModel::from(rows)));
    ui.set_unread(unread);
    let first = folders.iter().position(Option::is_some).unwrap_or(0);
    let state = Rc::new(RefCell::new(State {
        store,
        folders,
        names,
        threads: Vec::new(),
        query: None,
        cursor: None,
        rows: Rc::new(VecModel::default()),
    }));
    ui.set_current_folder(first as i32);
    show_folder(&ui, &mut state.borrow_mut(), first);

    let body = body::Body::new(&ui)?;
    settings::attach(&ui, settings::Settings::from_env(), &look, &state.borrow().store);
    // With UWUMAIL_NATIVE_DATA the engine: the accounts' contacts and adding mailboxes. Without,
    // a demo address book.
    let online = engine::Online::from_env().unwrap_or_else(|problem| {
        body::log(&format!("the engine didn't start: {problem}"));
        None
    });
    accounts::attach(&ui, online.clone());
    let contacts = match online {
        Some(online) => contacts::Contacts::online(online),
        None => contacts::Contacts::new(contacts::demo_book()),
    };
    contacts::attach(&ui, contacts);

    ui.on_folder_activated({
        let (ui, state) = (ui.as_weak(), state.clone());
        move |index| {
            let ui = ui.unwrap();
            show_folder(&ui, &mut state.borrow_mut(), index as usize);
        }
    });
    ui.on_more_threads({
        let state = state.clone();
        move || more_threads(&mut state.borrow_mut())
    });
    ui.on_thread_activated({
        let (weak, state) = (ui.as_weak(), state.clone());
        let body = body.clone();
        move |index| {
            let ui = weak.unwrap();
            let state = state.borrow();
            let Some(id) = state.threads.get(index as usize) else { return };
            let Ok(detail) = state.store.get_thread(id, false) else { return };
            let Some(message) = detail.messages.last() else { return };
            let sender = message.from.name.clone().unwrap_or_else(|| message.from.email.clone());
            ui.set_subject(message.subject.clone().into());
            ui.set_from(format!("{sender} <{}>", message.from.email).into());
            ui.set_date(short_date(&message.date).into());
            let html = match (&message.body_html, &message.body_text) {
                (Some(html), _) => html.clone(),
                (None, Some(text)) => uwumail_core::mime::text_to_html(text),
                (None, None) => String::new(),
            };
            body.show(&ui, &html);
        }
    });

    if let Some(section) = std::env::var("UWUMAIL_SECTION").ok().and_then(|s| s.parse::<i32>().ok()) {
        ui.set_section(section.clamp(0, 4));
    }
    if std::env::var("UWUMAIL_NATIVE_OPEN").is_ok() {
        ui.set_current_thread(0);
        ui.invoke_thread_activated(0);
    }
    let weak = ui.as_weak();
    slint::Timer::single_shot(std::time::Duration::ZERO, move || {
        body::log(&format!("ready after {} ms", started.elapsed().as_millis()));
        if let Some(ui) = weak.upgrade() {
            follow_theme(ui.window(), &ui.global::<Tokens>());
        }
    });
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    if let Some(path) = std::env::var_os("UWUMAIL_SHOT") {
        let weak = ui.as_weak();
        let after = std::env::var("UWUMAIL_SHOT_MS").ok().and_then(|ms| ms.parse().ok()).unwrap_or(1200);
        slint::Timer::single_shot(std::time::Duration::from_millis(after), move || {
            let Some(ui) = weak.upgrade() else { return };
            if let Err(err) = gallery::save_snapshot(ui.window(), Path::new(&path)) {
                body::log(&format!("no picture: {err}"));
            }
            let _ = slint::quit_event_loop();
        });
    }
    ui.run()?;
    contacts::detach();
    Ok(())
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

/// A pose that is missing or fails to load means no Nyu, never a broken image (Design 2.1).
pub(crate) fn nyu_pose(dir: &str, name: &str) -> Image {
    Image::load_from_path(&Path::new(dir).join(format!("{name}.webp"))).unwrap_or_default()
}

/// The demo store, or a migrated copy of a real one in a temporary folder.
fn open_store() -> Result<(tempfile::TempDir, Store), Box<dyn Error>> {
    let dir = tempfile::tempdir()?;
    let store = match std::env::var_os("UWUMAIL_NATIVE_STORE") {
        Some(path) => {
            let copy = dir.path().join("store.db");
            std::fs::copy(&path, &copy)?;
            Store::open(&copy)?
        }
        None => {
            // UWUMAIL_DEMO_DB keeps the demo store in a file, e.g. to give the Tauri app the same mail.
            let store = match std::env::var_os("UWUMAIL_DEMO_DB") {
                Some(path) => Store::open(Path::new(&path))?,
                None => Store::open_in_memory()?,
            };
            if !store.accounts()?.is_empty() {
                return Ok((dir, store));
            }
            let count = std::env::var("UWUMAIL_DEMO_COUNT").ok().and_then(|n| n.parse().ok()).unwrap_or(5000);
            demo::seed(&store, count)?;
            store
        }
    };
    Ok((dir, store))
}

/// The sidebar's rows, the folder each row opens, and the unread mail of all inboxes.
type Sidebar = (Vec<SidebarRow>, Vec<Option<(String, String)>>, i32);

fn sidebar(store: &Store) -> Result<Sidebar, Box<dyn Error>> {
    let (mut rows, mut targets, mut unread) = (Vec::new(), Vec::new(), 0);
    for account in store.accounts()? {
        rows.push(SidebarRow {
            heading: true,
            label: account.name.clone().into(),
            unread: 0,
            dot: account_color(account.color.as_str()),
        });
        targets.push(None);
        let mut folders: Vec<_> = store.folders(Some(&account.id))?.into_iter().filter(|f| f.selectable).collect();
        // The inbox first, the rest as the store sorts them.
        folders.sort_by_key(|f| f.role != Some(FolderRole::Inbox));
        for folder in folders {
            if folder.role == Some(FolderRole::Inbox) {
                unread += folder.unread as i32;
            }
            rows.push(SidebarRow {
                heading: false,
                label: folder.name.into(),
                unread: folder.unread as i32,
                dot: Default::default(),
            });
            targets.push(Some((account.id.clone(), folder.id)));
        }
    }
    Ok((rows, targets, unread))
}

fn show_folder(ui: &AppWindow, state: &mut State, index: usize) {
    let Some(Some((account_id, folder_id))) = state.folders.get(index).cloned() else { return };
    state.query = Some(ThreadQuery {
        view: MailboxView::Folder { account_id, folder_id },
        filter: ListFilter::All,
        search: None,
        conversations: true,
        account_ids: None,
        cursor: None,
        limit: MAX_PAGE,
        labels: Vec::new(),
        include_folder_ids: Vec::new(),
        show_reports: false,
    });
    state.cursor = None;
    state.threads.clear();
    // A new model per folder, so the list starts at its top.
    state.rows = Rc::new(VecModel::default());
    ui.set_folder_name(state.names.get(index).cloned().unwrap_or_default().into());
    ui.set_threads(ModelRc::from(state.rows.clone()));
    ui.set_current_thread(-1);
    load_page(state, None);
}

/// Appends the next page of the open folder, if there is one.
fn more_threads(state: &mut State) {
    if let Some(cursor) = state.cursor.take() {
        load_page(state, Some(cursor));
    }
}

fn load_page(state: &mut State, cursor: Option<String>) {
    let Some(mut query) = state.query.clone() else { return };
    query.cursor = cursor;
    let Ok(page) = state.store.list_threads(&query) else { return };
    state.cursor = page.next_cursor;
    state.threads.extend(page.threads.iter().map(|t| t.id.clone()));
    state.rows.extend(page.threads.iter().map(thread_row));
    body::log(&format!("list: {} rows, more: {}", state.threads.len(), state.cursor.is_some()));
}

fn thread_row(t: &ThreadSummary) -> ThreadRow {
    let first = t.participants.first();
    let sender = first.map(|a| a.name.clone().unwrap_or_else(|| a.email.clone())).unwrap_or_default();
    ThreadRow {
        initials: initials(&sender).into(),
        color: avatar_color(first.map(|a| a.email.as_str()).unwrap_or(&sender)),
        sender: sender.into(),
        subject: t.subject.clone().into(),
        snippet: t.snippet.clone().into(),
        date: short_date(&t.last_date).into(),
        unread: t.unread_count > 0,
        flagged: t.flagged,
        attachment: t.has_attachments,
    }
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

/// `2026-12-03T09:15:00Z` → `03.12. 09:15`.
fn short_date(iso: &str) -> String {
    match (iso.get(5..7), iso.get(8..10), iso.get(11..16)) {
        (Some(month), Some(day), Some(time)) => format!("{day}.{month}. {time}"),
        _ => iso.to_string(),
    }
}

fn account_color(name: &str) -> slint::Color {
    let hex = match name {
        "violet" => 0x8b5cf6,
        "sky" => 0x0ea5e9,
        "mint" => 0x10b981,
        "amber" => 0xf59e0b,
        "coral" => 0xf97360,
        _ => 0xff4d8d,
    };
    slint::Color::from_argb_encoded(0xff00_0000 | hex)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_and_initials() {
        assert_eq!(short_date("2026-12-03T09:15:00Z"), "03.12. 09:15");
        assert_eq!(short_date("?"), "?");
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
    fn demo_store_lists_its_mail() {
        let store = Store::open_in_memory().unwrap();
        demo::seed(&store, 30).unwrap();
        let (rows, targets, unread) = sidebar(&store).unwrap();
        assert_eq!(rows.len(), targets.len());
        // Every third demo mail is unread: 30 in the first inbox, 40 in the second.
        assert_eq!(unread, 10 + 14);
        assert!(rows[0].heading && targets[0].is_none());
        let inbox = targets.iter().flatten().next().unwrap().clone();
        let page = store
            .list_threads(&ThreadQuery {
                view: MailboxView::Folder { account_id: inbox.0, folder_id: inbox.1 },
                filter: ListFilter::All,
                search: None,
                conversations: true,
                account_ids: None,
                cursor: None,
                limit: 1000,
                labels: Vec::new(),
                include_folder_ids: Vec::new(),
                show_reports: false,
            })
            .unwrap();
        assert_eq!(page.threads.len(), 30);
        let detail = store.get_thread(&page.threads[0].id, false).unwrap();
        let html = detail.messages[0].body_html.as_deref().unwrap();
        // The core sanitizer already took the script out.
        assert!(!html.contains("<script"), "{html}");
    }

    #[test]
    fn the_list_pages_with_the_cursor() {
        use slint::Model;
        let store = Store::open_in_memory().unwrap();
        demo::seed(&store, 30).unwrap();
        let (_, targets, _) = sidebar(&store).unwrap();
        let (account_id, folder_id) = targets.iter().flatten().next().unwrap().clone();
        let mut state = State {
            store,
            folders: Vec::new(),
            names: Vec::new(),
            threads: Vec::new(),
            query: Some(ThreadQuery {
                view: MailboxView::Folder { account_id, folder_id },
                filter: ListFilter::All,
                search: None,
                conversations: true,
                account_ids: None,
                cursor: None,
                limit: 7,
                labels: Vec::new(),
                include_folder_ids: Vec::new(),
                show_reports: false,
            }),
            cursor: None,
            rows: Rc::new(VecModel::default()),
        };
        load_page(&mut state, None);
        assert_eq!(state.rows.row_count(), 7);
        let mut pages = 1;
        while state.cursor.is_some() {
            more_threads(&mut state);
            pages += 1;
        }
        // 30 threads in pages of 7: 7, 7, 7, 7, 2, each thread once.
        assert_eq!(pages, 5);
        assert_eq!(state.rows.row_count(), 30);
        let unique: std::collections::HashSet<_> = state.threads.iter().collect();
        assert_eq!(unique.len(), 30);
        // At the end, asking for more changes nothing.
        more_threads(&mut state);
        assert_eq!(state.rows.row_count(), 30);
    }
}
