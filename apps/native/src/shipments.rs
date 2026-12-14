//! The parcels page (Tauri: features/shipments): the shipments of every mailbox from
//! `Engine::shipments`, grouped by `uwumail_core::shipments::group`, and what can be done with
//! them (mark a status, rename, hide, merge, look up, delete, add by hand). Without an engine the
//! page shows a few demo parcels and can't change them.

use std::cell::RefCell;
use std::collections::HashSet;
use std::sync::Arc;

use chrono::{Local, Utc};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use uwumail_core::shipments::{self, Carrier, Shipment, ShipmentStatus};
use uwumail_core::{Error, ErrorCode};

use crate::engine::Online;
use crate::sections::{day_text, time_text, toast, when_text};
use crate::{AppWindow, MenuEntry, ShipmentCard, ShipmentLine, ShipmentsData};

/// The carriers one may pick for a parcel added by hand, as the Tauri app lists them.
const CARRIERS: [&str; 9] = ["dhl", "deutschePost", "dpd", "hermes", "gls", "ups", "amazonLogistics", "fedex", "other"];

pub fn carrier_name(id: &str) -> &'static str {
    match id {
        "dhl" => "DHL",
        "deutschePost" => "Deutsche Post",
        "dpd" => "DPD",
        "hermes" => "Hermes",
        "gls" => "GLS",
        "ups" => "UPS",
        "amazonLogistics" => "Amazon Logistics",
        "fedex" => "FedEx",
        _ => "Anderer Versand",
    }
}

pub fn status_name(id: &str) -> &'static str {
    match id {
        "ordered" => "Bestellt",
        "shipped" => "Versendet",
        "inTransit" => "Unterwegs",
        "outForDelivery" => "In Zustellung",
        "delivered" => "Zugestellt",
        "readyForPickup" => "Abholbereit",
        "deliveryFailed" => "Zustellung fehlgeschlagen",
        "returned" => "Zurück an Absender",
        "cancelled" => "Storniert",
        _ => "Unterwegs",
    }
}

fn source_name(source: &str, client: Option<&str>) -> String {
    match (source, client) {
        ("mail", _) => "Aus E-Mail".into(),
        ("ai", _) => "Vom Assistenten gelesen".into(),
        ("carrier", _) => "Beim Paketdienst abgefragt".into(),
        (_, Some(name)) if !name.is_empty() => format!("Von {name}"),
        _ => "Von Hand".into(),
    }
}

/// What went wrong, as the Tauri app says it.
fn error_text(error: &Error) -> &'static str {
    match error.code {
        ErrorCode::InvalidInput => "Das passt nicht. Prüfe die Sendungsnummer, vielleicht gibt es sie schon.",
        ErrorCode::NotFound => "Das Paket gibt es nicht mehr.",
        ErrorCode::ConnectionFailed => "Keine Verbindung zum Server. Versuch es gleich noch mal.",
        _ => "Das hat nicht geklappt. Versuch es noch mal.",
    }
}

fn refused_text(reason: &str) -> &'static str {
    match reason {
        "tooSoon" => "Gerade erst abgefragt. Versuch es in ein paar Minuten noch mal.",
        "notSupported" => "Für dieses Paket fragt der Server nicht beim Versanddienst nach.",
        "notFound" => "Der Versanddienst kennt diese Nummer nicht.",
        _ => "Der Versanddienst antwortet gerade nicht.",
    }
}

/// The card's name: its own, the shop's, else carrier and number.
fn card_title(shipment: &Shipment) -> String {
    let name = shipment.display_name();
    if name.is_empty() { carrier_name(&shipment.carrier).into() } else { name }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Action {
    Mark(ShipmentStatus),
    Rename,
    Hide,
    Merge,
    Delete,
}

/// The card's menu, as the Tauri app builds it: statuses to set, then rename, hide, merge, delete.
fn menu_of(shipment: &Shipment, can_merge: bool) -> Vec<(MenuEntry, Option<Action>)> {
    let entry = |label: &str, danger: bool, heading: bool| MenuEntry {
        label: label.into(),
        danger,
        heading,
        ..Default::default()
    };
    let mut menu = Vec::new();
    let marks = shipments::markable(&shipment.status);
    if !marks.is_empty() {
        menu.push((entry("Status setzen", false, true), None));
        for status in marks {
            menu.push((entry(status_name(status.id()), false, false), Some(Action::Mark(status))));
        }
    }
    menu.push((entry("Umbenennen", false, false), Some(Action::Rename)));
    if !shipment.hidden {
        menu.push((entry("Ausblenden", false, false), Some(Action::Hide)));
    }
    if can_merge {
        menu.push((entry("Mit anderem Paket zusammenführen", false, false), Some(Action::Merge)));
    }
    let delete = if shipment.merged.is_some() { "Kein Paket" } else { "Löschen" };
    menu.push((entry(delete, true, false), Some(Action::Delete)));
    menu
}

struct Page {
    online: Option<Arc<Online>>,
    weak: slint::Weak<AppWindow>,
    /// The cards in their order, and the hidden ones.
    cards: Vec<Shipment>,
    shown: Vec<Shipment>,
    hidden: Vec<Shipment>,
    menus: Vec<Vec<Option<Action>>>,
    expanded: HashSet<String>,
    show_hidden: bool,
    /// Mailboxes that have parcels: id and name.
    accounts: Vec<(String, String)>,
    /// Mailboxes whose server refused a merge: no more offers.
    merge_refused: HashSet<String>,
    /// The parcel a dialog is for (not its card: a reload may reorder them), and the parcels the
    /// merge dialog offers.
    dialog_for: Option<Shipment>,
    merge_options: Vec<Shipment>,
    loading: bool,
}

thread_local! {
    static PAGE: RefCell<Option<Page>> = const { RefCell::new(None) };
}

fn with_page<T>(f: impl FnOnce(&mut Page) -> T) -> Option<T> {
    PAGE.with(|page| page.borrow_mut().as_mut().map(f))
}

fn key(shipment: &Shipment) -> String {
    format!("{}:{}", shipment.account_id, shipment.id)
}

pub fn attach(ui: &AppWindow, online: Option<Arc<Online>>) {
    let data = ui.global::<ShipmentsData>();
    data.set_carriers(ModelRc::new(VecModel::from(
        CARRIERS
            .iter()
            .map(|id| MenuEntry { label: carrier_name(id).into(), ..Default::default() })
            .collect::<Vec<_>>(),
    )));
    let demo = online.is_none();
    PAGE.with(|page| {
        *page.borrow_mut() = Some(Page {
            online,
            weak: ui.as_weak(),
            cards: Vec::new(),
            shown: Vec::new(),
            hidden: Vec::new(),
            menus: Vec::new(),
            expanded: HashSet::new(),
            show_hidden: false,
            accounts: Vec::new(),
            merge_refused: HashSet::new(),
            dialog_for: None,
            merge_options: Vec::new(),
            loading: false,
        })
    });
    data.on_reload(load);
    data.on_toggle_hidden(|| {
        with_page(|page| {
            page.show_hidden = !page.show_hidden;
            show(page);
        });
    });
    data.on_toggle_history(|index| {
        with_page(|page| {
            if let Some(shipment) = page.cards.get(index as usize) {
                let key = key(shipment);
                if !page.expanded.remove(&key) {
                    page.expanded.insert(key);
                }
                show(page);
            }
        });
    });
    data.on_open_link(|url| crate::sections::open_link(&url));
    data.on_menu(menu);
    data.on_look_up(|index| {
        let Some(shipment) = card(index) else { return };
        run(
            move |engine| async move { engine.refresh_shipment(&shipment.account_id, &shipment.id).await },
            |result| match result {
                Ok(None) => toast("Beim Versanddienst nachgefragt", false, None),
                Ok(Some(reason)) => toast(refused_text(&reason), false, None),
                Err(error) => toast(error_text(&error), true, None),
            },
        );
    });
    data.on_unhide(|index| {
        if let Some(shipment) = card(index) {
            set_hidden(shipment, false, None);
        }
    });
    data.on_unmerge(|index, part| {
        let Some(shipment) = card(index) else { return };
        let Some(other) = shipment.merged.as_ref().and_then(|m| m.get(part as usize)).map(|m| m.id.clone()) else {
            return;
        };
        run(
            move |engine| async move { engine.merge_shipment(&shipment.account_id, &shipment.id, &other, true).await },
            |result| done(result, "Paket wieder getrennt"),
        );
    });
    data.on_add(|| {
        with_page(|page| {
            let Some(ui) = page.weak.upgrade() else { return };
            let data = ui.global::<ShipmentsData>();
            page.dialog_for = None;
            data.set_dialog_title("Sendung hinzufügen".into());
            data.set_dialog_body(SharedString::new());
            data.set_field_name(SharedString::new());
            data.set_field_number(SharedString::new());
            data.set_number_error(SharedString::new());
            data.set_field_account(0);
            data.set_field_carrier(0);
            data.set_dialog(1);
        });
    });
    data.on_confirm(confirm);
    data.on_close_dialog(|| {
        with_page(|page| {
            page.dialog_for = None;
            if let Some(ui) = page.weak.upgrade() {
                ui.global::<ShipmentsData>().set_dialog(0);
            }
        });
    });

    if demo {
        data.set_available(true);
        with_page(|page| {
            page.accounts = vec![("demo".into(), "Demo".into())];
            page.cards = Vec::new();
            let (shown, hidden) = demo_shipments();
            page.shown = shown;
            page.hidden = hidden;
            show(page);
        });
    } else {
        load();
    }
}

/// The shipment behind a card, cloned for the engine's runtime.
fn card(index: i32) -> Option<Shipment> {
    with_page(|page| page.cards.get(index as usize).cloned()).flatten()
}

/// Runs `work` with the engine and hands its result to `then` on the page; in the demo it says
/// it can't.
fn run<T, F>(work: impl FnOnce(uwumail_core::Engine) -> F, then: impl FnOnce(T) + Send + 'static)
where
    T: Send + 'static,
    F: std::future::Future<Output = T> + Send + 'static,
{
    let Some(online) = with_page(|page| page.online.clone()).flatten() else {
        toast("In der Demo lassen sich Pakete nicht ändern.", true, None);
        return;
    };
    online.run(work(online.engine.clone()), then);
}

/// After a change: the toast, and the list again.
fn done(result: uwumail_core::Result<()>, said: &'static str) {
    match result {
        Ok(()) => {
            toast(said, false, None);
            load();
        }
        Err(error) => toast(error_text(&error), true, None),
    }
}

fn load() {
    let Some(online) = with_page(|page| {
        page.loading = true;
        show(page);
        page.online.clone()
    })
    .flatten() else {
        return;
    };
    let engine = online.engine.clone();
    online.run(
        async move {
            let accounts = engine.shipment_accounts().await;
            let names = engine.list_accounts();
            let shown = engine.shipments(false).await;
            let hidden = engine.shipments(true).await;
            (accounts, names, shown, hidden)
        },
        |(accounts, names, shown, hidden)| {
            with_page(|page| {
                page.loading = false;
                let names = names.unwrap_or_default();
                page.accounts = accounts
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|a| a.on)
                    .map(|a| {
                        let name = names.iter().find(|n| n.id == a.account_id).map(|n| n.email.clone());
                        (a.account_id.clone(), name.unwrap_or(a.account_id))
                    })
                    .collect();
                if let Some(ui) = page.weak.upgrade() {
                    let data = ui.global::<ShipmentsData>();
                    data.set_available(!page.accounts.is_empty());
                    data.set_error(match &shown {
                        Err(error) => format!("Die Pakete konnten nicht geladen werden: {error}").into(),
                        Ok(_) => SharedString::new(),
                    });
                }
                page.shown = shown.unwrap_or_default();
                page.hidden = hidden.unwrap_or_default();
                show(page);
            });
        },
    );
}

/// Fills `ShipmentsData` from the page.
fn show(page: &mut Page) {
    let Some(ui) = page.weak.upgrade() else { return };
    let data = ui.global::<ShipmentsData>();
    let now = Utc::now();
    let groups = shipments::group(page.shown.clone(), now, &Local);
    let mut sections = vec![
        ("Heute", groups.today),
        ("Unterwegs", groups.on_the_way),
        ("Zugestellt (letzte 7 Tage)", groups.delivered),
    ];
    if page.show_hidden {
        sections.push(("Ausgeblendet", page.hidden.clone()));
    }
    page.cards.clear();
    page.menus.clear();
    let mut cards = Vec::new();
    for (name, list) in sections {
        let count = list.len();
        for (i, shipment) in list.into_iter().enumerate() {
            let heading = if i == 0 { format!("{name} ({count})") } else { String::new() };
            let can_merge = !page.merge_refused.contains(&shipment.account_id)
                && !shipments::merge_candidates(&shipment, &page.shown).is_empty();
            let menu = menu_of(&shipment, can_merge);
            let expanded = page.expanded.contains(&key(&shipment));
            cards.push(card_of(&shipment, heading, expanded, &menu));
            page.menus.push(menu.into_iter().map(|(_, action)| action).collect());
            page.cards.push(shipment);
        }
    }
    data.set_cards(ModelRc::new(VecModel::from(cards)));
    data.set_hidden_count(page.hidden.len() as i32);
    data.set_show_hidden(page.show_hidden);
    data.set_loading(page.loading);
    data.set_can_add(!page.accounts.is_empty());
    data.set_accounts(ModelRc::new(VecModel::from(
        page.accounts
            .iter()
            .map(|(_, name)| MenuEntry { label: name.into(), ..Default::default() })
            .collect::<Vec<_>>(),
    )));
}

fn card_of(shipment: &Shipment, heading: String, expanded: bool, menu: &[(MenuEntry, Option<Action>)]) -> ShipmentCard {
    let today = Local::now().date_naive();
    let status = shipment.status.as_str();
    let active = !ShipmentStatus::from_id(status).is_some_and(|s| s.is_done());
    let expected = shipment
        .expected
        .as_ref()
        .filter(|_| active && status != "readyForPickup")
        .and_then(|e| {
            let day = day_text(shipments::local_day(e.from.as_deref()?, &Local)?, today);
            let from = e.from.as_deref().map(time_text).unwrap_or_default();
            let to = e.to.as_deref().map(time_text).unwrap_or_default();
            Some(match (e.all_day || from.is_empty(), to.is_empty()) {
                (true, _) => day,
                (false, true) => format!("{day}, ab {from}"),
                (false, false) => format!("{day}, {from}–{to}"),
            })
        })
        .unwrap_or_default();
    let finished = if active {
        String::new()
    } else {
        let day = shipments::local_day(shipments::finished_at(shipment), &Local).map(|d| day_text(d, today));
        let verb = match status {
            "returned" => "Zurückgeschickt",
            "cancelled" => "Storniert",
            _ => "Zugestellt",
        };
        format!("{verb}: {}", day.unwrap_or_default())
    };
    let step = shipments::step_of(status);
    let steps = ["ordered", "shipped", "inTransit", "outForDelivery", "delivered"]
        .iter()
        .enumerate()
        .map(|(i, id)| {
            let shown = if i == step && matches!(status, "readyForPickup" | "deliveryFailed") { status } else { id };
            SharedString::from(status_name(shown))
        })
        .collect::<Vec<_>>();
    let pickup = shipment
        .pickup
        .as_ref()
        .filter(|_| status == "readyForPickup")
        .map(|p| {
            let kind = match p.kind.as_str() {
                "packstation" => "Packstation",
                "postOffice" => "Postfiliale",
                "accessPoint" => "Abholstelle",
                _ => "Paketshop",
            };
            let mut lines = vec![match &p.name {
                Some(name) => format!("{kind}: {name}"),
                None => kind.to_string(),
            }];
            lines.extend(p.address.clone());
            if let Some(until) = p.until.as_deref().and_then(|d| shipments::local_day(d, &Local)) {
                lines.push(format!("Abholen bis {}", crate::calendar::long_day(&until.format("%Y-%m-%d").to_string())));
            }
            lines.join("\n")
        })
        .unwrap_or_default();
    let latest = shipment.events.last();
    let hint = if status == "deliveryFailed" {
        latest.and_then(|e| e.text.clone()).unwrap_or_else(|| "Der Zusteller hat dich nicht angetroffen.".into())
    } else {
        String::new()
    };
    let sub = [
        Some(carrier_name(&shipment.carrier).to_string()),
        shipment.title.as_ref().and(shipment.merchant.clone()),
        shipment.order_ref.as_ref().map(|r| format!("Bestellung {r}")),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ");
    let history = shipment
        .events
        .iter()
        .rev()
        .map(|e| ShipmentLine {
            when: when_text(&e.at).into(),
            status: status_name(&e.status).into(),
            text: [e.text.clone(), e.location.clone()].into_iter().flatten().collect::<Vec<_>>().join(" · ").into(),
            source: source_name(&e.source, e.client_name.as_deref()).into(),
        })
        .collect::<Vec<_>>();
    let merged = shipment
        .merged
        .iter()
        .flatten()
        .map(|m| {
            let name = [Some(carrier_name(&m.carrier).to_string()), m.number.clone(), m.merchant.clone()];
            SharedString::from(name.into_iter().flatten().collect::<Vec<_>>().join(" "))
        })
        .collect::<Vec<_>>();
    ShipmentCard {
        heading: heading.into(),
        title: card_title(shipment).into(),
        sub: sub.into(),
        status: status_name(status).into(),
        tone: match status {
            "delivered" => 1,
            "deliveryFailed" | "returned" => 2,
            "cancelled" => 3,
            _ => 0,
        },
        expected: expected.into(),
        finished: finished.into(),
        progress: !matches!(status, "returned" | "cancelled"),
        step: step as i32,
        failed: status == "deliveryFailed",
        steps: ModelRc::new(VecModel::from(steps)),
        pickup: pickup.into(),
        hint: hint.into(),
        number: shipment.number.clone().unwrap_or_default().into(),
        looked_up: shipment
            .looked_up_at
            .as_deref()
            .map(|at| format!("Zuletzt abgefragt {}", when_text(at)))
            .unwrap_or_default()
            .into(),
        lookup_error: match shipment.lookup_error.as_deref() {
            Some("notFound") => "Der Versanddienst kennt die Nummer nicht.",
            Some("unavailable") => "Der Versanddienst hat zuletzt nicht geantwortet.",
            Some("rateLimited") => "Der Versanddienst war zuletzt ausgelastet.",
            _ => "",
        }
        .into(),
        history: ModelRc::new(VecModel::from(history)),
        expanded,
        merged: ModelRc::new(VecModel::from(merged)),
        tracking: shipment.tracking_url.clone().unwrap_or_default().into(),
        shop_tracking: shipment.shop_tracking_url.clone().unwrap_or_default().into(),
        refreshable: shipment.refreshable,
        hidden: shipment.hidden,
        menu: ModelRc::new(VecModel::from(menu.iter().map(|(entry, _)| entry.clone()).collect::<Vec<_>>())),
    }
}

fn menu(index: i32, entry: i32) {
    let Some((shipment, action)) = with_page(|page| {
        let action = page.menus.get(index as usize)?.get(entry as usize).copied().flatten()?;
        Some((page.cards.get(index as usize)?.clone(), action))
    })
    .flatten() else {
        return;
    };
    match action {
        Action::Mark(status) => mark(shipment, status),
        Action::Hide => set_hidden(shipment, true, Some("Paket ausgeblendet")),
        Action::Rename | Action::Delete | Action::Merge => open_dialog(shipment, action),
    }
}

fn open_dialog(shipment: Shipment, action: Action) {
    with_page(|page| {
        let Some(ui) = page.weak.upgrade() else { return };
        let data = ui.global::<ShipmentsData>();
        let name = card_title(&shipment);
        page.dialog_for = Some(shipment.clone());
        let not_parcel = shipment.merged.is_some();
        data.set_not_parcel(not_parcel);
        data.set_ignore_senders(false);
        match action {
            Action::Rename => {
                data.set_dialog_title("Umbenennen".into());
                data.set_dialog_body(SharedString::new());
                data.set_field_name(shipment.title.clone().unwrap_or_default().into());
                data.set_dialog(2);
            }
            Action::Delete => {
                let (title, body) = if not_parcel {
                    (
                        "Kein Paket?",
                        format!(
                            "„{name}“ verschwindet aus der Liste. Mails zu dieser Sendung legen keine neue Karte mehr an."
                        ),
                    )
                } else {
                    ("Paket löschen?", format!("„{name}“ verschwindet aus der Liste und wird nicht mehr verfolgt."))
                };
                data.set_dialog_title(title.into());
                data.set_dialog_body(body.into());
                data.set_dialog(3);
            }
            _ => {
                page.merge_options = shipments::merge_candidates(&shipment, &page.shown).into_iter().cloned().collect();
                data.set_dialog_title("Zusammenführen mit …".into());
                data.set_dialog_body(format!("Das gewählte Paket wird Teil von „{name}“, sein Verlauf kommt mit. Du kannst es jederzeit wieder trennen.").into());
                data.set_merge_options(ModelRc::new(VecModel::from(
                    page.merge_options
                        .iter()
                        .map(|s| MenuEntry { label: card_title(s).into(), ..Default::default() })
                        .collect::<Vec<_>>(),
                )));
                data.set_merge_choice(0);
                data.set_dialog(4);
            }
        }
    });
}

/// The dialog's button.
fn confirm() {
    let Some((kind, card, ui)) = with_page(|page| {
        let ui = page.weak.upgrade()?;
        let kind = ui.global::<ShipmentsData>().get_dialog();
        Some((kind, page.dialog_for.clone(), ui))
    })
    .flatten() else {
        return;
    };
    let data = ui.global::<ShipmentsData>();
    let name = data.get_field_name().trim().to_string();
    match (kind, card) {
        (1, _) => {
            let number = data.get_field_number().trim().to_string();
            if number.is_empty() {
                data.set_number_error("Bitte gib die Sendungsnummer ein.".into());
                // The dialog closed itself; it opens again with what was typed.
                data.set_dialog(0);
                let weak = ui.as_weak();
                slint::Timer::single_shot(std::time::Duration::ZERO, move || {
                    if let Some(ui) = weak.upgrade() {
                        ui.global::<ShipmentsData>().set_dialog(1);
                    }
                });
                return;
            }
            let account =
                with_page(|page| page.accounts.get(data.get_field_account() as usize).map(|a| a.0.clone())).flatten();
            let carrier = CARRIERS.get(data.get_field_carrier() as usize).copied().unwrap_or("other");
            let Some(account) = account else { return };
            let title = (!name.is_empty()).then_some(name);
            run(
                move |engine| async move {
                    engine.create_shipment(&account, carrier, &number, title.as_deref()).await.map(|_| ())
                },
                |result| done(result, "Sendung hinzugefügt"),
            );
        }
        (2, Some(shipment)) => {
            run(
                move |engine| async move {
                    engine.update_shipment(&shipment.account_id, &shipment.id, Some(Some(name.as_str())), None).await
                },
                |result| done(result, "Paket umbenannt"),
            );
        }
        (3, Some(shipment)) => {
            let not_parcel = shipment.merged.is_some();
            let ignore = not_parcel && data.get_ignore_senders();
            run(
                move |engine| async move { engine.delete_shipment(&shipment.account_id, &shipment.id, ignore).await },
                move |result| done(result, if not_parcel { "Als „Kein Paket“ entfernt" } else { "Paket gelöscht" }),
            );
        }
        (4, Some(shipment)) => {
            let Some(other) =
                with_page(|page| page.merge_options.get(data.get_merge_choice() as usize).cloned()).flatten()
            else {
                return;
            };
            let account = shipment.account_id.clone();
            run(
                move |engine| async move {
                    engine.merge_shipment(&shipment.account_id, &shipment.id, &other.id, false).await
                },
                move |result| match result {
                    Err(error) if error.code == ErrorCode::InvalidInput => {
                        with_page(|page| page.merge_refused.insert(account));
                        toast("Dein Server kann diese Pakete nicht zusammenführen.", true, None);
                        load();
                    }
                    other => done(other, "Pakete zusammengeführt"),
                },
            );
        }
        _ => {}
    }
    with_page(|page| page.dialog_for = None);
    data.set_dialog(0);
}

fn mark(shipment: Shipment, status: ShipmentStatus) {
    // Whole seconds, as the server keeps it: the same `at` takes the mark back.
    let at = shipments::format_time(Utc::now());
    let set = move |undo: bool, shipment: Shipment, at: String| {
        run(
            move |engine| async move {
                engine.mark_shipment(&shipment.account_id, &shipment.id, &at, status.id(), undo).await
            },
            move |result| {
                if undo {
                    done(result, "Rückgängig gemacht");
                    return;
                }
                match result {
                    Ok(()) => load(),
                    Err(error) => toast(error_text(&error), true, None),
                }
            },
        );
    };
    let (again, again_at) = (shipment.clone(), at.clone());
    set(false, shipment, at);
    toast(
        &format!("Als „{}“ markiert", status_name(status.id())),
        false,
        Some(Box::new(move || set(true, again, again_at))),
    );
}

fn set_hidden(shipment: Shipment, hidden: bool, said: Option<&'static str>) {
    let change = |shipment: Shipment, hidden: bool| {
        run(
            move |engine| async move {
                engine.update_shipment(&shipment.account_id, &shipment.id, None, Some(hidden)).await
            },
            |result| match result {
                Ok(()) => load(),
                Err(error) => toast(error_text(&error), true, None),
            },
        );
    };
    change(shipment.clone(), hidden);
    if let Some(said) = said {
        toast(said, false, Some(Box::new(move || change(shipment, !hidden))));
    }
}

/// A few parcels for the demo: one today, one on its way, one waiting, one delivered, one hidden.
fn demo_shipments() -> (Vec<Shipment>, Vec<Shipment>) {
    let now = Utc::now();
    let at = |hours: i64| shipments::format_time(now - chrono::Duration::hours(hours));
    let event = |hours: i64, status: &str, text: &str| shipments::ShipmentEvent {
        at: at(hours),
        status: status.into(),
        text: (!text.is_empty()).then(|| text.into()),
        source: "mail".into(),
        ..Default::default()
    };
    let parcel = |id: &str, carrier: Carrier, merchant: &str, status: &str, events: Vec<shipments::ShipmentEvent>| {
        let status_at = events.last().map(|e| e.at.clone()).unwrap_or_default();
        Shipment {
            account_id: "demo".into(),
            id: id.into(),
            carrier: carrier.id().into(),
            number: Some(format!("00340434{id}0042557")),
            tracking_url: Some("https://example.com/sendung".into()),
            merchant: Some(merchant.into()),
            order_ref: Some(format!("A-{id}7731")),
            status: status.into(),
            status_at: status_at.clone(),
            updated: status_at.clone(),
            created: at(96),
            delivered_at: (status == "delivered").then(|| status_at.clone()),
            events,
            ..Default::default()
        }
    };
    let today = (now.with_timezone(&Local).date_naive()).format("%Y-%m-%d").to_string();
    let later = (now.with_timezone(&Local).date_naive() + chrono::Days::new(3)).format("%Y-%m-%d").to_string();
    let mut coming = parcel(
        "1",
        Carrier::Dhl,
        "Bücherhaus Lindenblatt",
        "outForDelivery",
        vec![
            event(40, "shipped", "Die Sendung wurde verladen."),
            event(3, "outForDelivery", "Die Sendung ist in Zustellung."),
        ],
    );
    coming.expected = Some(shipments::Expected { from: Some(today), to: None, all_day: true });
    let mut later_one = parcel("2", Carrier::Dpd, "Tee & Kanne", "inTransit", vec![event(20, "inTransit", "")]);
    later_one.expected = Some(shipments::Expected { from: Some(later), to: None, all_day: true });
    let mut waiting =
        parcel("3", Carrier::Hermes, "Fahrradladen Speiche", "readyForPickup", vec![event(5, "readyForPickup", "")]);
    waiting.pickup = Some(shipments::Pickup {
        kind: "parcelShop".into(),
        name: Some("Kiosk am Markt".into()),
        address: Some("Marktplatz 3".into()),
        until: None,
    });
    let delivered = parcel(
        "4",
        Carrier::Ups,
        "Nähwerk",
        "delivered",
        vec![event(72, "shipped", ""), event(30, "delivered", "An Nachbarn übergeben.")],
    );
    let hidden = Shipment {
        hidden: true,
        ..parcel("5", Carrier::Gls, "Werbegeschenk", "inTransit", vec![event(50, "inTransit", "")])
    };
    (vec![coming, later_one, waiting, delivered], vec![hidden])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menus_offer_what_the_status_allows() {
        let (shown, _) = demo_shipments();
        let delivered = shown.iter().find(|s| s.status == "delivered").unwrap();
        let menu = menu_of(delivered, false);
        let actions: Vec<_> = menu.iter().filter_map(|(_, a)| *a).collect();
        assert!(!actions.contains(&Action::Mark(ShipmentStatus::Shipped)), "never backwards");
        assert!(actions.contains(&Action::Mark(ShipmentStatus::Returned)));
        assert_eq!(actions.last(), Some(&Action::Delete));
        assert!(!actions.contains(&Action::Merge));
        assert_eq!(menu[0].0.label, "Status setzen");
        assert!(menu[0].0.heading);
    }
}
