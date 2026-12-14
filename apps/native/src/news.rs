//! News (Tauri: features/news): the sources and items of a mailbox's News through the typed
//! engine methods (`Engine::news_sources`, `news_items` … over `uwumail_core::news_view`). The
//! article shows as text (`mime::html_to_text`); pictures and the newsletter's mail stay out.
//! Without an engine the page shows a few demo articles.

use std::cell::RefCell;
use std::sync::Arc;

use chrono::Utc;
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use uwumail_core::news_view::{NewsCollection, NewsFilter, NewsItem, NewsSource};
use uwumail_core::{Error, ErrorCode};

use crate::engine::Online;
use crate::sections::{toast, when_text};
use crate::{AppWindow, MenuEntry, NewsArticle, NewsData, NewsItemRow, NewsViewRow};

const RETENTION: [u64; 7] = [7, 14, 30, 60, 90, 180, 365];

/// What went wrong, as the Tauri app says it.
fn error_text(error: &Error) -> &'static str {
    match (error.code, error.message.as_str()) {
        (_, "feedNotFound") => "Dort wurde kein Feed gefunden.",
        (_, "alreadyExists") => "Diese Quelle hast du schon.",
        (_, "overQuota") => "Du hast schon so viele Quellen, wie der Server erlaubt.",
        (_, "multipleFeeds") => "Die Seite hat mehrere Feeds. Gib die Adresse des Feeds selbst ein.",
        (_, "invalidProperties") => "Das passt so nicht.",
        (ErrorCode::NotFound, _) => "Den Artikel gibt es nicht mehr.",
        (ErrorCode::ConnectionFailed, _) => "Der Server ist gerade nicht erreichbar.",
        _ => "Das hat nicht geklappt.",
    }
}

/// A row of the views list: a view, or a heading.
#[derive(Clone, Debug, PartialEq)]
enum Row {
    View(NewsFilter, String),
    Heading(String),
}

/// All, unread, starred, the collections, then the sources without a folder and each folder
/// (by name) with its sources.
fn rows(sources: &[NewsSource], collections: &[NewsCollection]) -> Vec<Row> {
    let mut rows = vec![
        Row::View(NewsFilter::All, "Alle".into()),
        Row::View(NewsFilter::Unread, "Ungelesen".into()),
        Row::View(NewsFilter::Starred, "Gemerkt".into()),
    ];
    if !collections.is_empty() {
        rows.push(Row::Heading("Sammlungen".into()));
        rows.extend(collections.iter().map(|c| Row::View(NewsFilter::Collection(c.id.clone()), c.name.clone())));
    }
    if !sources.is_empty() {
        rows.push(Row::Heading("Quellen".into()));
    }
    let mut folders: Vec<&str> = sources.iter().filter_map(|s| s.folder.as_deref()).filter(|f| !f.is_empty()).collect();
    folders.sort_by_key(|f| f.to_lowercase());
    folders.dedup();
    let source_row = |s: &NewsSource| Row::View(NewsFilter::Source(s.id.clone()), s.name());
    rows.extend(sources.iter().filter(|s| s.folder.as_deref().unwrap_or_default().is_empty()).map(source_row));
    for folder in folders {
        rows.push(Row::Heading(folder.to_string()));
        rows.extend(sources.iter().filter(|s| s.folder.as_deref() == Some(folder)).map(source_row));
    }
    rows
}

#[derive(Default)]
struct Page {
    online: Option<Arc<Online>>,
    weak: slint::Weak<AppWindow>,
    accounts: Vec<String>,
    account: usize,
    sources: Vec<NewsSource>,
    collections: Vec<NewsCollection>,
    rows: Vec<Row>,
    counts: Vec<u64>,
    view: usize,
    items: Vec<NewsItem>,
    /// The open article, with its HTML, and whether the whole article is shown.
    open: Option<NewsItem>,
    full: bool,
    /// When the list was loaded: "mark all read" leaves later items alone.
    loaded_at: String,
}

thread_local! {
    static PAGE: RefCell<Option<Page>> = const { RefCell::new(None) };
}

fn with_page<T>(f: impl FnOnce(&mut Page) -> T) -> Option<T> {
    PAGE.with(|page| page.borrow_mut().as_mut().map(f))
}

fn data_of(page: &Page) -> Option<AppWindow> {
    page.weak.upgrade()
}

/// Runs `work` with the engine and the chosen mailbox, then `then` on the page.
fn run<T, F>(work: impl FnOnce(uwumail_core::Engine, String) -> F, then: impl FnOnce(T) + Send + 'static)
where
    T: Send + 'static,
    F: std::future::Future<Output = T> + Send + 'static,
{
    let Some((online, account)) =
        with_page(|page| page.online.clone().zip(page.accounts.get(page.account).cloned())).flatten()
    else {
        toast("In der Demo lassen sich News nicht ändern.", true, None);
        return;
    };
    online.run(work(online.engine.clone(), account), then);
}

pub fn attach(ui: &AppWindow, online: Option<Arc<Online>>) {
    let data = ui.global::<NewsData>();
    data.set_retention_options(ModelRc::new(VecModel::from(
        RETENTION
            .iter()
            .map(|d| MenuEntry {
                label: if *d == 1 { "1 Tag".into() } else { format!("{d} Tage").into() },
                ..Default::default()
            })
            .collect::<Vec<_>>(),
    )));
    let in_demo = online.is_none();
    PAGE.with(|page| {
        *page.borrow_mut() = Some(Page { online: online.clone(), weak: ui.as_weak(), ..Default::default() })
    });
    data.on_reload(|| load(true));
    data.on_set_account(|index| {
        with_page(|page| {
            page.account = index.max(0) as usize;
            page.view = 0;
            page.open = None;
        });
        load(true);
    });
    data.on_pick_view(|index| {
        let changed = with_page(|page| {
            let index = index.max(0) as usize;
            if !matches!(page.rows.get(index), Some(Row::View(..))) || index == page.view {
                return false;
            }
            page.view = index;
            page.open = None;
            true
        });
        if changed == Some(true) {
            load(false);
        }
    });
    data.on_open_item(open_item);
    data.on_back(|| {
        with_page(|page| {
            page.open = None;
            show(page);
        });
    });
    data.on_toggle_star(|| toggle(true));
    data.on_toggle_read(|| toggle(false));
    data.on_toggle_full(|| {
        with_page(|page| {
            page.full = !page.full;
            show(page);
        });
    });
    data.on_open_browser(|| {
        if let Some(link) = with_page(|page| page.open.as_ref().and_then(|i| i.link.clone())).flatten() {
            crate::sections::open_link(&link);
        }
    });
    data.on_mark_all_read(mark_all_read);
    data.on_add_source(|| {
        with_page(|page| {
            let Some(ui) = data_of(page) else { return };
            let data = ui.global::<NewsData>();
            data.set_field_url(SharedString::new());
            data.set_field_folder(SharedString::new());
            data.set_url_error(SharedString::new());
            data.set_dialog(1);
        });
    });
    data.on_remove_source(|| {
        with_page(|page| {
            let Some(ui) = data_of(page) else { return };
            if let Some(Row::View(NewsFilter::Source(_), name)) = page.rows.get(page.view) {
                ui.global::<NewsData>().set_remove_title(format!("{name} entfernen?").into());
                ui.global::<NewsData>().set_dialog(2);
            }
        });
    });
    data.on_settings(|| {
        with_page(|page| {
            if let Some(ui) = data_of(page) {
                ui.global::<NewsData>().set_settings_note(SharedString::new());
                ui.global::<NewsData>().set_dialog(3);
            }
        });
        run(
            |engine, account| async move { engine.news_retention(&account).await },
            |days| {
                if let Ok(days) = days {
                    let index = RETENTION.iter().position(|d| *d >= days).unwrap_or(RETENTION.len() - 1);
                    with_page(|page| data_of(page).map(|ui| ui.global::<NewsData>().set_retention(index as i32)));
                }
            },
        );
    });
    data.on_set_retention(|index| {
        let days = RETENTION.get(index as usize).copied().unwrap_or(30);
        run(
            move |engine, account| async move { engine.set_news_retention(&account, days).await },
            |result| note(result.map(|()| "Gespeichert.".to_string())),
        );
    });
    data.on_export_opml(|| {
        run(
            |engine, account| async move { engine.news_opml_export(&account).await },
            |file| {
                note(file.and_then(|file| {
                    crate::save_download(&file.path, &file.filename)
                        .map(|path| format!("OPML gespeichert: {}", path.display()))
                        .map_err(|err| Error::internal(err.to_string()))
                }))
            },
        );
    });
    data.on_import_opml(|| {
        let Some(path) =
            with_page(|page| data_of(page).map(|ui| ui.global::<NewsData>().get_opml_path().to_string())).flatten()
        else {
            return;
        };
        let bytes = match std::fs::metadata(path.trim()) {
            Ok(meta) if meta.len() > 2 * 1024 * 1024 => return note(Ok("Die Datei ist größer als 2 MB.".into())),
            _ => std::fs::read(path.trim()),
        };
        let bytes = match bytes {
            Ok(bytes) => bytes,
            Err(err) => return note(Ok(format!("Die Datei ließ sich nicht lesen: {err}"))),
        };
        run(
            move |engine, account| async move { engine.news_opml_import_bytes(&account, bytes).await },
            |result| {
                let said = result.map(|(created, failed)| format!("{created} Quellen abonniert, {failed} nicht"));
                note(said);
                load(true);
            },
        );
    });
    data.on_confirm(confirm);
    data.on_close_dialog(|| {
        with_page(|page| data_of(page).map(|ui| ui.global::<NewsData>().set_dialog(0)));
    });

    if in_demo {
        data.set_available(true);
        with_page(|page| {
            let (sources, items) = demo();
            page.rows = rows(&sources, &[]);
            page.counts = page.rows.iter().map(|row| demo_count(row, &items)).collect();
            page.sources = sources;
            page.items = items;
            if std::env::var_os("UWUMAIL_NEWS_OPEN").is_some() {
                page.open = page.items.first().cloned();
            }
            show(page);
        });
    } else {
        let engine = online.as_ref().map(|o| o.engine.clone());
        if let (Some(online), Some(engine)) = (online, engine) {
            online.run(async move { engine.news_accounts().await }, |accounts| {
                with_page(|page| {
                    page.accounts = accounts.unwrap_or_default().into_iter().map(|a| a.account_id).collect();
                    if let Some(ui) = data_of(page) {
                        ui.global::<NewsData>().set_available(!page.accounts.is_empty());
                    }
                });
                load(true);
            });
        }
    }
}

/// The settings dialog's line: what happened, or what went wrong.
fn note(result: uwumail_core::Result<String>) {
    let text = result.unwrap_or_else(|error| error_text(&error).to_string());
    with_page(|page| data_of(page).map(|ui| ui.global::<NewsData>().set_settings_note(text.into())));
}

/// Loads the views (with `all`) and the chosen view's items.
fn load(all: bool) {
    let Some((online, account, filter)) = with_page(|page| {
        let account = page.accounts.get(page.account)?.clone();
        let filter = match page.rows.get(page.view) {
            Some(Row::View(filter, _)) => filter.clone(),
            _ => NewsFilter::All,
        };
        if let Some(ui) = data_of(page) {
            ui.global::<NewsData>().set_loading(true);
            ui.global::<NewsData>().set_accounts(ModelRc::new(VecModel::from(
                page.accounts
                    .iter()
                    .map(|id| {
                        let name = page
                            .online
                            .as_ref()
                            .and_then(|o| o.engine.list_accounts().ok())
                            .and_then(|list| list.into_iter().find(|a| &a.id == id).map(|a| a.email))
                            .unwrap_or_else(|| id.clone());
                        MenuEntry { label: name.into(), ..Default::default() }
                    })
                    .collect::<Vec<_>>(),
            )));
        }
        Some((page.online.clone()?, account, filter))
    })
    .flatten() else {
        return;
    };
    let engine = online.engine.clone();
    online.run(
        async move {
            let lists = if all {
                let sources = engine.news_sources(&account).await;
                let collections = engine.news_collections(&account).await.unwrap_or_default();
                Some(sources.map(|s| (s, collections)))
            } else {
                None
            };
            let items = engine.news_items(&account, &filter).await;
            (lists, items, Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
        },
        |(lists, items, at)| {
            with_page(|page| {
                let mut error = None;
                match lists {
                    Some(Ok((sources, collections))) => {
                        let before = page.rows.get(page.view).cloned();
                        page.rows = rows(&sources, &collections);
                        page.view = before.and_then(|b| page.rows.iter().position(|r| *r == b)).unwrap_or(0);
                        page.sources = sources;
                        page.collections = collections;
                    }
                    Some(Err(e)) => error = Some(e),
                    None => {}
                }
                match items {
                    Ok(items) => page.items = items,
                    Err(e) => error = Some(e),
                }
                page.loaded_at = at;
                if let Some(ui) = data_of(page) {
                    let data = ui.global::<NewsData>();
                    data.set_loading(false);
                    data.set_error(error.map(|e| error_text(&e).to_string()).unwrap_or_default().into());
                }
                show(page);
            });
            counts();
        },
    );
}

/// The unread counts of the views.
fn counts() {
    let Some(filters) = with_page(|page| {
        page.rows
            .iter()
            .map(|row| match row {
                Row::View(NewsFilter::Starred, _) | Row::Heading(_) => None,
                Row::View(filter, _) => Some(filter.clone()),
            })
            .collect::<Vec<_>>()
    }) else {
        return;
    };
    let asked: Vec<NewsFilter> = filters.iter().flatten().cloned().collect();
    run(
        move |engine, account| async move { engine.news_unread(&account, &asked).await },
        move |counts| {
            let Ok(counts) = counts else { return };
            let mut counts = counts.into_iter();
            let all: Vec<u64> =
                filters.iter().map(|f| if f.is_some() { counts.next().unwrap_or(0) } else { 0 }).collect();
            with_page(|page| {
                page.counts = all;
                show(page);
            });
        },
    );
}

fn open_item(index: i32) {
    let Some(item) = with_page(|page| page.items.get(index.max(0) as usize).cloned()).flatten() else { return };
    with_page(|page| {
        page.open = Some(item.clone());
        page.full = false;
        if let Some(open) = page.items.iter_mut().find(|i| i.id == item.id) {
            open.is_read = true;
        }
        show(page);
    });
    if with_page(|page| page.online.is_none()).unwrap_or(true) {
        return;
    }
    let id = item.id.clone();
    run(
        move |engine, account| async move {
            let read = if item.is_read {
                Ok(())
            } else {
                engine.news_set_items(&account, std::slice::from_ref(&id), Some(true), None).await
            };
            (engine.news_item(&account, &id).await, read)
        },
        |(item, read)| {
            if let Err(error) = read {
                toast(error_text(&error), true, None);
            }
            match item {
                Ok(item) => with_page(|page| {
                    if page.open.as_ref().is_some_and(|open| open.id == item.id) {
                        page.open = Some(item);
                        show(page);
                    }
                }),
                Err(error) => {
                    toast(error_text(&error), true, None);
                    None
                }
            };
            counts();
        },
    );
}

/// Stars or reads the open article, or takes that back.
fn toggle(star: bool) {
    let Some((id, value)) = with_page(|page| {
        let open = page.open.as_mut()?;
        let value = if star { !open.is_starred } else { !open.is_read };
        if star {
            open.is_starred = value
        } else {
            open.is_read = value
        }
        let id = open.id.clone();
        if let Some(item) = page.items.iter_mut().find(|i| i.id == id) {
            if star { item.is_starred = value } else { item.is_read = value }
        }
        show(page);
        Some((id, value))
    })
    .flatten() else {
        return;
    };
    if with_page(|page| page.online.is_none()).unwrap_or(true) {
        return;
    }
    let (read, starred) = if star { (None, Some(value)) } else { (Some(value), None) };
    run(
        move |engine, account| async move { engine.news_set_items(&account, &[id], read, starred).await },
        |result| {
            if let Err(error) = result {
                toast(error_text(&error), true, None);
            }
            counts();
        },
    );
}

fn mark_all_read() {
    let Some((filter, before)) = with_page(|page| match page.rows.get(page.view) {
        Some(Row::View(filter, _)) => Some((filter.clone(), page.loaded_at.clone())),
        _ => None,
    })
    .flatten() else {
        return;
    };
    run(
        move |engine, account| async move { engine.news_mark_all_read(&account, &filter, &before).await },
        |marked| match marked {
            Ok(ids) => {
                let count = ids.len();
                let undo = move || {
                    run(
                        move |engine, account| async move { engine.news_set_items(&account, &ids, Some(false), None).await },
                        |_| load(false),
                    )
                };
                toast(&format!("{count} Artikel als gelesen markiert"), false, Some(Box::new(undo)));
                load(false);
            }
            Err(error) => toast(error_text(&error), true, None),
        },
    );
}

fn confirm() {
    let Some((kind, url, folder, source)) = with_page(|page| {
        let ui = data_of(page)?;
        let data = ui.global::<NewsData>();
        let source = match page.rows.get(page.view) {
            Some(Row::View(NewsFilter::Source(id), name)) => Some((id.clone(), name.clone())),
            _ => None,
        };
        Some((
            data.get_dialog(),
            data.get_field_url().trim().to_string(),
            data.get_field_folder().trim().to_string(),
            source,
        ))
    })
    .flatten() else {
        return;
    };
    let reopen = |kind: i32, error: &str| {
        with_page(|page| {
            let Some(ui) = data_of(page) else { return };
            ui.global::<NewsData>().set_url_error(error.into());
            ui.global::<NewsData>().set_dialog(0);
            let weak = ui.as_weak();
            // The dialog closed itself; it opens again with what was typed.
            slint::Timer::single_shot(std::time::Duration::ZERO, move || {
                if let Some(ui) = weak.upgrade() {
                    ui.global::<NewsData>().set_dialog(kind);
                }
            });
        });
    };
    match kind {
        1 if url.is_empty() => return reopen(1, "Gib eine Adresse ein."),
        1 => {
            let folder = (!folder.is_empty()).then_some(folder);
            run(
                move |engine, account| async move { engine.news_add_source(&account, &url, folder.as_deref()).await },
                move |result| match result {
                    Ok(_) => {
                        toast("Quelle hinzugefügt", false, None);
                        load(true);
                    }
                    Err(error) => reopen(1, error_text(&error)),
                },
            );
        }
        2 => {
            let Some((id, name)) = source else { return };
            run(
                move |engine, account| async move { engine.news_remove_source(&account, &id).await },
                move |result| match result {
                    Ok(()) => {
                        toast(&format!("{name} entfernt"), false, None);
                        with_page(|page| page.view = 0);
                        load(true);
                    }
                    Err(error) => toast(error_text(&error), true, None),
                },
            );
        }
        _ => {}
    }
    with_page(|page| data_of(page).map(|ui| ui.global::<NewsData>().set_dialog(0)));
}

fn show(page: &mut Page) {
    let Some(ui) = data_of(page) else { return };
    let data = ui.global::<NewsData>();
    let source_name = |id: &str| page.sources.iter().find(|s| s.id == id).map(NewsSource::name).unwrap_or_default();
    let views: Vec<NewsViewRow> = page
        .rows
        .iter()
        .enumerate()
        .map(|(i, row)| match row {
            Row::Heading(name) => NewsViewRow { label: name.into(), heading: true, ..Default::default() },
            Row::View(filter, name) => {
                let failing = match filter {
                    NewsFilter::Source(id) => {
                        page.sources.iter().any(|s| &s.id == id && s.last_error.is_some() && s.failures > 0)
                    }
                    _ => false,
                };
                NewsViewRow {
                    label: name.into(),
                    count: page.counts.get(i).copied().unwrap_or(0) as i32,
                    heading: false,
                    failing,
                }
            }
        })
        .collect();
    let options: Vec<MenuEntry> =
        views.iter().map(|v| MenuEntry { label: v.label.clone(), heading: v.heading, ..Default::default() }).collect();
    data.set_views(ModelRc::new(VecModel::from(views)));
    data.set_view_options(ModelRc::new(VecModel::from(options)));
    data.set_view(page.view as i32);
    let (view_name, filter) = match page.rows.get(page.view) {
        Some(Row::View(filter, name)) => (name.clone(), filter.clone()),
        _ => ("Alle".into(), NewsFilter::All),
    };
    data.set_view_name(view_name.into());
    data.set_view_is_source(matches!(filter, NewsFilter::Source(_)));
    let (title, body) = match filter {
        _ if page.sources.is_empty() => {
            ("Noch keine Quellen", "Füg einen Feed oder eine Website hinzu, dann holt der Server die Artikel.")
        }
        NewsFilter::All => ("Noch keine Artikel", ""),
        NewsFilter::Unread => ("Alles gelesen", ""),
        NewsFilter::Starred => ("Nichts gemerkt", ""),
        NewsFilter::Source(_) => ("Keine Artikel in dieser Quelle", ""),
        NewsFilter::Collection(_) => ("Nichts passt zu dieser Sammlung", ""),
    };
    data.set_empty_title(title.into());
    data.set_empty_body(body.into());
    let items: Vec<NewsItemRow> = page
        .items
        .iter()
        .map(|item| NewsItemRow {
            title: item.title.clone().into(),
            source: source_name(&item.source_id).into(),
            when: when_text(item.date()).into(),
            summary: item.summary.chars().take(200).collect::<String>().into(),
            unread: !item.is_read,
            starred: item.is_starred,
            initials: crate::initials(&source_name(&item.source_id)).into(),
            color: crate::avatar_color(&item.source_id),
        })
        .collect();
    data.set_items(ModelRc::new(VecModel::from(items)));
    let open_index = page.open.as_ref().and_then(|open| page.items.iter().position(|i| i.id == open.id));
    data.set_item(open_index.map(|i| i as i32).unwrap_or(-1));
    data.set_article(match &page.open {
        None => NewsArticle::default(),
        Some(item) => article(item, &source_name(&item.source_id), page.full),
    });
}

fn article(item: &NewsItem, source: &str, full: bool) -> NewsArticle {
    let html = if full { item.full_text_html.as_deref() } else { None }.or(item.content_html.as_deref());
    let text = match html {
        Some(html) if !html.trim().is_empty() => uwumail_core::mime::html_to_text(html),
        _ => item.summary.clone(),
    };
    let meta = [Some(source.to_string()), item.author.clone(), Some(when_text(item.date()))]
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
    let note = if item.email_id.is_some() {
        "Ein Newsletter: die ganze Mail steht in deinem Postfach im Ordner Newsletter."
    } else if text.trim().is_empty() {
        "Dieser Artikel hat keinen Text im Feed."
    } else {
        ""
    };
    NewsArticle {
        shown: true,
        title: item.title.clone().into(),
        meta: meta.into(),
        text: text.trim().to_string().into(),
        link: item.link.clone().filter(|l| uwumail_core::links::external_url(l).is_ok()).unwrap_or_default().into(),
        starred: item.is_starred,
        read: item.is_read,
        has_full_text: item.has_full_text,
        full,
        note: note.into(),
    }
}

fn demo_count(row: &Row, items: &[NewsItem]) -> u64 {
    let unread = |f: &dyn Fn(&NewsItem) -> bool| items.iter().filter(|i| !i.is_read && f(i)).count() as u64;
    match row {
        Row::View(NewsFilter::All | NewsFilter::Unread, _) => unread(&|_| true),
        Row::View(NewsFilter::Source(id), _) => unread(&|i| &i.source_id == id),
        _ => 0,
    }
}

/// Two sources and a few articles for the demo.
fn demo() -> (Vec<NewsSource>, Vec<NewsItem>) {
    let source = |id: &str, title: &str, folder: Option<&str>| NewsSource {
        id: id.into(),
        kind: "feed".into(),
        url: Some(format!("https://{id}.example.com/feed")),
        feed_title: Some(title.into()),
        folder: folder.map(Into::into),
        ..Default::default()
    };
    let now = Utc::now();
    let item = |id: &str, source: &str, hours: i64, title: &str, summary: &str, read: bool| NewsItem {
        id: id.into(),
        source_id: source.into(),
        title: title.into(),
        link: Some(format!("https://{source}.example.com/{id}")),
        received_at: (now - chrono::Duration::hours(hours)).to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        summary: summary.into(),
        content_html: Some(format!("<p>{summary}</p><p>Mehr dazu im ganzen Artikel.</p>")),
        is_read: read,
        is_starred: id == "3",
        ..Default::default()
    };
    (
        vec![source("blog", "Gartenblog", None), source("tech", "Technik-Ticker", Some("Technik"))],
        vec![
            item(
                "1",
                "tech",
                1,
                "Neue Akkus halten doppelt so lange",
                "Forscher haben eine Zelle gebaut, die nach 2.000 Ladungen noch 90 % schafft.",
                false,
            ),
            item(
                "2",
                "blog",
                5,
                "Tomaten im Dezember?",
                "Warum sich ein Wintergewächshaus auch auf dem Balkon lohnt.",
                false,
            ),
            item(
                "3",
                "tech",
                26,
                "Was ein guter Router können muss",
                "Fünf Punkte, auf die du beim Kauf achten solltest.",
                true,
            ),
            item(
                "4",
                "blog",
                50,
                "Kompost richtig ansetzen",
                "Schicht für Schicht: so wird aus Küchenresten Erde.",
                true,
            ),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn views_put_folders_after_loose_sources() {
        let (sources, _) = demo();
        let rows = rows(&sources, &[]);
        let names: Vec<_> = rows
            .iter()
            .map(|r| match r {
                Row::View(_, n) => n.clone(),
                Row::Heading(h) => format!("# {h}"),
            })
            .collect();
        assert_eq!(names, ["Alle", "Ungelesen", "Gemerkt", "# Quellen", "Gartenblog", "# Technik", "Technik-Ticker"]);
    }

    #[test]
    fn an_article_reads_as_text() {
        let (_, items) = demo();
        let shown = article(&items[0], "Technik-Ticker", false);
        assert!(shown.text.contains("2.000 Ladungen"));
        assert!(!shown.text.contains("<p>"));
        assert_eq!(shown.link, "https://tech.example.com/1");
    }
}
