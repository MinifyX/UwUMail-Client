//! Spike: UwUMail with a native Slint interface over `uwumail-core`, no Tauri and no web view
//! for the interface. Only the mail body is HTML, shown by the system web view (wry) laid over
//! the reader pane as a child window.
//!
//! Data: a demo store made in memory (`UWUMAIL_DEMO_COUNT` mails, default 5000), or a copy of an
//! existing store (`UWUMAIL_NATIVE_STORE=<path to the app's database>`; the copy is migrated, the
//! original is never opened). `UWUMAIL_THEME=light|dark|high-light|high-dark` overrides the
//! system's scheme, `UWUMAIL_NYU_DIR` names a folder with Nyu's poses (`schlaeft.webp`,
//! `brief.webp`; without it there is no Nyu), `UWUMAIL_NATIVE_OPEN=1` opens the first mail
//! (for measuring), `UWUMAIL_DEMO_DB=<file>` keeps the demo store in that file.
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

mod body;
mod demo;

use std::cell::RefCell;
use std::error::Error;
use std::path::Path;
use std::rc::Rc;
use std::time::Instant;

use slint::{ComponentHandle, Image, ModelRc, VecModel};
use uwumail_core::model::{FolderRole, ListFilter, MailboxView, ThreadQuery};
use uwumail_core::store::Store;

slint::include_modules!();

struct State {
    store: Store,
    /// Per sidebar row: the account and folder it opens, `None` for headings.
    folders: Vec<Option<(String, String)>>,
    threads: Vec<String>,
}

/// Starts the app and runs it until its window closes (on a phone: for as long as the app lives).
pub fn run() -> Result<(), Box<dyn Error>> {
    let started = Instant::now();
    let (_dir, store) = open_store()?;
    let ui = AppWindow::new()?;
    if let Ok(theme) = std::env::var("UWUMAIL_THEME") {
        let index = ["light", "dark", "high-light", "high-dark"].iter().position(|t| *t == theme);
        ui.global::<Tokens>().set_theme(index.unwrap_or(0) as i32);
    }
    if let Ok(dir) = std::env::var("UWUMAIL_NYU_DIR") {
        // A pose that is missing or fails to load means no Nyu, never a broken image (Design 2.1).
        let pose =
            |name: &str| Image::load_from_path(&Path::new(&dir).join(format!("{name}.webp"))).unwrap_or_default();
        ui.set_nyu(pose("schlaeft"));
        ui.set_nyu_idle(pose("brief"));
    }

    let (rows, folders) = sidebar(&store)?;
    ui.set_sidebar(ModelRc::new(VecModel::from(rows)));
    let first = folders.iter().position(Option::is_some).unwrap_or(0);
    let state = Rc::new(RefCell::new(State { store, folders, threads: Vec::new() }));
    ui.set_current_folder(first as i32);
    show_folder(&ui, &mut state.borrow_mut(), first);

    let body = body::Body::new(&ui)?;

    ui.on_folder_activated({
        let (ui, state) = (ui.as_weak(), state.clone());
        move |index| {
            let ui = ui.unwrap();
            show_folder(&ui, &mut state.borrow_mut(), index as usize);
        }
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

    if std::env::var("UWUMAIL_NATIVE_OPEN").is_ok() {
        ui.set_current_thread(0);
        ui.invoke_thread_activated(0);
    }
    slint::Timer::single_shot(std::time::Duration::ZERO, move || {
        body::log(&format!("ready after {} ms", started.elapsed().as_millis()));
    });
    ui.run()?;
    Ok(())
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

type Sidebar = (Vec<SidebarRow>, Vec<Option<(String, String)>>);

fn sidebar(store: &Store) -> Result<Sidebar, Box<dyn Error>> {
    let (mut rows, mut targets) = (Vec::new(), Vec::new());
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
            rows.push(SidebarRow {
                heading: false,
                label: folder.name.into(),
                unread: folder.unread as i32,
                dot: Default::default(),
            });
            targets.push(Some((account.id.clone(), folder.id)));
        }
    }
    Ok((rows, targets))
}

fn show_folder(ui: &AppWindow, state: &mut State, index: usize) {
    let Some(Some((account_id, folder_id))) = state.folders.get(index).cloned() else { return };
    let query = ThreadQuery {
        view: MailboxView::Folder { account_id, folder_id },
        filter: ListFilter::All,
        search: None,
        conversations: true,
        account_ids: None,
        cursor: None,
        // shortcut: the whole folder at once (fine for 10k rows, the list view only draws what
        // is in view); a real client pages with `cursor` and a lazy slint::Model.
        limit: 100_000,
        labels: Vec::new(),
        include_folder_ids: Vec::new(),
        show_reports: false,
    };
    let threads = state.store.list_threads(&query).map(|page| page.threads).unwrap_or_default();
    state.threads = threads.iter().map(|t| t.id.clone()).collect();
    let rows: Vec<ThreadRow> = threads
        .iter()
        .map(|t| {
            let sender =
                t.participants.first().map(|a| a.name.clone().unwrap_or_else(|| a.email.clone())).unwrap_or_default();
            ThreadRow {
                initials: initials(&sender).into(),
                sender: sender.into(),
                subject: t.subject.clone().into(),
                snippet: t.snippet.clone().into(),
                date: short_date(&t.last_date).into(),
                unread: t.unread_count > 0,
                flagged: t.flagged,
                attachment: t.has_attachments,
            }
        })
        .collect();
    ui.set_threads(ModelRc::new(VecModel::from(rows)));
    ui.set_current_thread(-1);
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
    fn demo_store_lists_its_mail() {
        let store = Store::open_in_memory().unwrap();
        demo::seed(&store, 30).unwrap();
        let (rows, targets) = sidebar(&store).unwrap();
        assert_eq!(rows.len(), targets.len());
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
}
