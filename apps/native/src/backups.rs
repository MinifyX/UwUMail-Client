//! Searching the own deleted mail in the server's backups and taking it back (the Tauri app's
//! `backups/BackupSearch.tsx`; `Engine::search_backups`, `preview_backup_mail`,
//! `restore_backup_mail`). Only mailboxes on a UwUMail server that offers it
//! (`ServerAccountFeatures::backups`).

use std::cell::RefCell;
use std::collections::HashSet;
use std::sync::Arc;

use chrono::{DateTime, Local, NaiveDate, TimeZone};
use slint::{ComponentHandle, ModelRc, VecModel};
use uwumail_core::ErrorCode;
use uwumail_core::jmap_backups::{BackupAddress, BackupEmail, BackupFilter, BackupSearch, RestoreOutcome};

use crate::engine::Online;
use crate::{AppWindow, BackupRow, BackupsData, MenuEntry};

/// The server takes at most this many mails per restore.
const RESTORE_BATCH: usize = 50;

struct State {
    ui: slint::Weak<AppWindow>,
    online: Option<Arc<Online>>,
    accounts: Vec<String>,
    found: Option<BackupSearch>,
    chosen: HashSet<String>,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn with<R>(work: impl FnOnce(&mut State, &AppWindow) -> R) -> Option<R> {
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        let state = state.as_mut()?;
        let ui = state.ui.upgrade()?;
        Some(work(state, &ui))
    })
}

/// "14.12.2026" as the local midnight, `days` later, in RFC 3339. Empty is no limit; `Err` for
/// what isn't a date.
fn midnight(text: &str, days: i64) -> Result<Option<String>, ()> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let date = NaiveDate::parse_from_str(text, "%d.%m.%Y")
        .or_else(|_| NaiveDate::parse_from_str(text, "%Y-%m-%d"))
        .map_err(|_| ())?;
    let at = (date + chrono::Duration::days(days)).and_hms_opt(0, 0, 0).ok_or(())?;
    let local = Local.from_local_datetime(&at).earliest().ok_or(())?;
    Ok(Some(local.to_rfc3339()))
}

fn day(iso: &str) -> String {
    DateTime::parse_from_rfc3339(iso)
        .map(|d| d.with_timezone(&Local).format("%d.%m.%Y").to_string())
        .or_else(|_| {
            NaiveDate::parse_from_str(iso.get(..10).unwrap_or(iso), "%Y-%m-%d")
                .map(|d| d.format("%d.%m.%Y").to_string())
        })
        .unwrap_or_else(|_| iso.to_string())
}

fn sender(from: &[BackupAddress]) -> String {
    from.first()
        .map(|a| a.name.clone().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| a.email.clone()))
        .unwrap_or_else(|| "Unbekannter Absender".into())
}

fn subject(mail: &BackupEmail) -> String {
    if mail.subject.trim().is_empty() { "(Kein Betreff)".into() } else { mail.subject.clone() }
}

/// The row of a hit: sender and date, the folder it was in and the backups it is in.
pub fn row(mail: &BackupEmail, chosen: bool) -> BackupRow {
    let mut line = sender(&mail.from);
    if let Some(at) = &mail.received_at {
        line = format!("{line} · {}", day(at));
    }
    let dates: Vec<String> = mail.snapshots.iter().map(|s| day(s)).collect();
    let backups = match dates.len() {
        0 => String::new(),
        1..=3 => format!("In Backups vom {}", dates.join(", ")),
        n => format!("In Backups vom {} und {} weiteren", dates[..2].join(", "), n - 2),
    };
    let mut detail = format!("war in {}", mail.folder);
    if !backups.is_empty() {
        detail = format!("{detail} · {backups}");
    }
    BackupRow {
        subject: subject(mail).into(),
        line: line.into(),
        detail: detail.into(),
        in_mailbox: mail.in_mailbox,
        chosen: chosen && !mail.in_mailbox,
    }
}

fn count(n: usize, one: &str, other: &str) -> String {
    if n == 1 { one.replace("{}", "1") } else { other.replace("{}", &n.to_string()) }
}

/// What a restore did, one line each.
pub fn outcome_text(outcome: &RestoreOutcome) -> String {
    let mut lines = Vec::new();
    if !outcome.restored.is_empty() {
        lines.push(count(
            outcome.restored.len(),
            "{} Mail zurückgeholt, im Ordner „Restored“ mit dem Datum des Backups",
            "{} Mails zurückgeholt, im Ordner „Restored“ mit dem Datum des Backups",
        ));
    }
    if !outcome.already_there.is_empty() {
        lines.push(count(
            outcome.already_there.len(),
            "{} Mail war schon im Postfach",
            "{} Mails waren schon im Postfach",
        ));
    }
    if let Some(first) = outcome.not_restored.first() {
        let reason = match first.reason.as_str() {
            "notFound" => "nicht mehr im Backup",
            "overQuota" => "Postfach ist voll",
            "invalidEmail" => "Mail ist beschädigt",
            _ => "Fehler beim Server",
        };
        let n = outcome.not_restored.len();
        lines.push(format!(
            "{} nicht zurückgeholt: {reason}",
            if n == 1 { "1 Mail".to_string() } else { format!("{n} Mails") }
        ));
    }
    lines.join("\n")
}

fn error_text(err: &uwumail_core::Error) -> &'static str {
    match err.code {
        ErrorCode::Forbidden => "Dein Server lässt das gerade nicht zu.",
        ErrorCode::ConnectionFailed => "Der Server ist gerade nicht erreichbar.",
        _ => "Das hat nicht geklappt. Versuch es gleich noch mal.",
    }
}

impl State {
    fn account(&self, ui: &AppWindow) -> Option<String> {
        self.accounts.get(ui.global::<BackupsData>().get_account().max(0) as usize).cloned()
    }

    fn say(&self, ui: &AppWindow, text: &str, tone: i32) {
        let data = ui.global::<BackupsData>();
        data.set_status(text.into());
        data.set_status_tone(tone);
    }

    fn show(&self, ui: &AppWindow) {
        let data = ui.global::<BackupsData>();
        let Some(found) = &self.found else {
            data.set_rows(ModelRc::default());
            data.set_found("".into());
            data.set_indexing("".into());
            data.set_chosen(0);
            return;
        };
        data.set_found(count(found.list.len(), "{} Mail gefunden", "{} Mails gefunden").into());
        data.set_indexing(if found.indexing.done < found.indexing.total {
            format!(
                "Die Backups werden noch durchsucht ({} von {}). Es können noch Treffer dazukommen.",
                found.indexing.done, found.indexing.total
            )
            .into()
        } else {
            "".into()
        });
        let rows: Vec<BackupRow> = found.list.iter().map(|m| row(m, self.chosen.contains(&m.id))).collect();
        data.set_rows(ModelRc::new(VecModel::from(rows)));
        data.set_chosen(self.chosen.len() as i32);
    }
}

pub fn attach(ui: &AppWindow, online: Option<Arc<Online>>) {
    STATE.with(|s| {
        *s.borrow_mut() =
            Some(State { ui: ui.as_weak(), online, accounts: Vec::new(), found: None, chosen: HashSet::new() })
    });
    let data = ui.global::<BackupsData>();
    data.on_account_chosen(|_| {
        with(|s, ui| {
            s.found = None;
            s.chosen.clear();
            ui.global::<BackupsData>().set_outcome("".into());
            s.show(ui);
        });
    });
    data.on_toggle(|index| {
        with(|s, ui| {
            let Some(mail) = s.found.as_ref().and_then(|f| f.list.get(index as usize)) else { return };
            if mail.in_mailbox {
                return;
            }
            let id = mail.id.clone();
            if !s.chosen.remove(&id) {
                s.chosen.insert(id);
            }
            s.show(ui);
        });
    });
    data.on_back(|| {
        with(|_, ui| ui.global::<BackupsData>().set_previewing(false));
    });
    data.on_search(|| {
        with(search);
    });
    data.on_preview(|index| {
        with(|s, ui| preview(s, ui, index as usize));
    });
    data.on_restore(|| {
        with(restore);
    });
}

/// Opens the dialog for the mailboxes whose server keeps backups.
pub fn open(ui: &AppWindow) {
    let data = ui.global::<BackupsData>();
    data.set_open(true);
    data.set_previewing(false);
    data.set_outcome("".into());
    with(|s, ui| {
        s.found = None;
        s.chosen.clear();
        s.show(ui);
        let Some(online) = s.online.clone() else {
            s.accounts.clear();
            ui.global::<BackupsData>().set_accounts(ModelRc::default());
            return s.say(ui, "Keins deiner Postfächer liegt auf einem Server mit Backups.", 0);
        };
        s.say(ui, "Wird geladen …", 0);
        let engine = online.engine.clone();
        online.run(
            async move {
                let features = engine.server_account_features().await?;
                let accounts = engine.list_accounts()?;
                Ok::<_, uwumail_core::Error>(
                    features
                        .into_iter()
                        .filter(|f| f.backups)
                        .map(|f| {
                            let email = accounts
                                .iter()
                                .find(|a| a.id == f.account_id)
                                .map_or(f.account_id.clone(), |a| a.email.clone());
                            (f.account_id, email)
                        })
                        .collect::<Vec<_>>(),
                )
            },
            |result| {
                with(|s, ui| {
                    let data = ui.global::<BackupsData>();
                    match result {
                        Ok(list) => {
                            s.accounts = list.iter().map(|(id, _)| id.clone()).collect();
                            let entries: Vec<MenuEntry> = list
                                .iter()
                                .map(|(_, email)| MenuEntry { label: email.as_str().into(), ..Default::default() })
                                .collect();
                            data.set_accounts(ModelRc::new(VecModel::from(entries)));
                            data.set_account(0);
                            if list.is_empty() {
                                s.say(ui, "Keins deiner Postfächer liegt auf einem Server mit Backups.", 0);
                            } else {
                                s.say(ui, "", 0);
                            }
                        }
                        Err(err) => s.say(ui, error_text(&err), 2),
                    }
                });
            },
        );
    });
}

fn search(s: &mut State, ui: &AppWindow) {
    let data = ui.global::<BackupsData>();
    let (Some(online), Some(account)) = (s.online.clone(), s.account(ui)) else { return };
    if data.get_busy() != 0 {
        return;
    }
    let (Ok(after), Ok(before)) = (midnight(&data.get_from(), 0), midnight(&data.get_to(), 1)) else {
        return s.say(ui, "Gib die Daten als Tag.Monat.Jahr ein, etwa 14.12.2026.", 2);
    };
    let text = data.get_text().trim().to_string();
    let filter = BackupFilter { text: (!text.is_empty()).then_some(text), after, before };
    data.set_busy(1);
    data.set_outcome("".into());
    s.say(ui, "", 0);
    let engine = online.engine.clone();
    let asked = account.clone();
    online.run(async move { engine.search_backups(&account, &filter).await }, move |result| {
        with(|s, ui| {
            ui.global::<BackupsData>().set_busy(0);
            // Hits of a mailbox no longer chosen would be restored into the wrong one.
            if s.account(ui).as_deref() != Some(asked.as_str()) {
                return;
            }
            match result {
                Ok(found) => {
                    s.found = Some(found);
                    s.chosen.clear();
                }
                Err(err) => s.say(ui, error_text(&err), 2),
            }
            s.show(ui);
        });
    });
}

fn preview(s: &mut State, ui: &AppWindow, index: usize) {
    let (Some(online), Some(account)) = (s.online.clone(), s.account(ui)) else { return };
    let Some(mail) = s.found.as_ref().and_then(|f| f.list.get(index)).cloned() else { return };
    let data = ui.global::<BackupsData>();
    data.set_previewing(true);
    data.set_preview_subject(subject(&mail).into());
    data.set_preview_line(row(&mail, false).line);
    data.set_preview_text("Mail wird geladen …".into());
    data.set_preview_attachments("".into());
    let engine = online.engine.clone();
    let id = mail.id.clone();
    online.run(async move { engine.preview_backup_mail(&account, &[id]).await }, move |result| {
        with(|_, ui| {
            let data = ui.global::<BackupsData>();
            if data.get_preview_subject() != subject(&mail).as_str() {
                return;
            }
            match result.map(|mut list| list.pop()) {
                Ok(Some(found)) => {
                    let text = if found.text_body.trim().is_empty() { "(Kein Text)".into() } else { found.text_body };
                    data.set_preview_text(text.into());
                    let names: Vec<String> = found
                        .attachments
                        .iter()
                        .map(|a| a.name.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| "Ohne Namen".into()))
                        .collect();
                    data.set_preview_attachments(names.join(", ").into());
                }
                Ok(None) => data.set_preview_text("(Kein Text)".into()),
                Err(err) => data.set_preview_text(error_text(&err).into()),
            }
        });
    });
}

fn restore(s: &mut State, ui: &AppWindow) {
    let (Some(online), Some(account)) = (s.online.clone(), s.account(ui)) else { return };
    let data = ui.global::<BackupsData>();
    if s.chosen.is_empty() || data.get_busy() != 0 {
        return;
    }
    // In the list's order.
    let ids: Vec<String> = s
        .found
        .as_ref()
        .map(|f| f.list.iter().filter(|m| s.chosen.contains(&m.id)).map(|m| m.id.clone()).collect())
        .unwrap_or_default();
    data.set_busy(2);
    let engine = online.engine.clone();
    online.run(
        async move {
            let mut total = RestoreOutcome::default();
            for part in ids.chunks(RESTORE_BATCH) {
                match engine.restore_backup_mail(&account, part).await {
                    Ok(done) => {
                        total.restored.extend(done.restored);
                        total.already_there.extend(done.already_there);
                        total.not_restored.extend(done.not_restored);
                    }
                    // Whatever got through before a failure is shown too.
                    Err(err) => return (total, Some(err)),
                }
            }
            (total, None)
        },
        |(total, failed)| {
            with(|s, ui| {
                let data = ui.global::<BackupsData>();
                data.set_busy(0);
                if let Some(found) = &mut s.found {
                    for mail in &mut found.list {
                        if total.restored.contains(&mail.id) || total.already_there.contains(&mail.id) {
                            mail.in_mailbox = true;
                        }
                    }
                }
                s.chosen.clear();
                data.set_outcome(outcome_text(&total).into());
                match failed {
                    Some(err) => s.say(ui, error_text(&err), 2),
                    None => s.say(ui, "", 0),
                }
                s.show(ui);
            });
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use uwumail_core::jmap_backups::NotRestored;

    #[test]
    fn dates_are_typed_the_german_way() {
        assert_eq!(midnight("", 0), Ok(None));
        assert!(midnight("14.12.2026", 0).unwrap().unwrap().starts_with("2026-12-14T00:00:00"));
        assert!(midnight("2026-12-31", 1).unwrap().unwrap().starts_with("2027-01-01T00:00:00"));
        assert_eq!(midnight("gestern", 0), Err(()));
        assert_eq!(day("2026-11-03T09:00:00Z"), "03.11.2026");
    }

    #[test]
    fn rows_and_outcomes_read_well() {
        let mail = BackupEmail {
            id: "m1".into(),
            subject: " ".into(),
            from: vec![BackupAddress { name: Some("Leni".into()), email: "leni@example.org".into() }],
            to: Vec::new(),
            received_at: None,
            size: 10,
            folder: "Inbox".into(),
            snapshots: vec!["2026-12-01".into(), "2026-12-02".into(), "2026-12-03".into(), "2026-12-04".into()],
            in_mailbox: true,
        };
        let shown = row(&mail, true);
        assert_eq!(shown.subject, "(Kein Betreff)");
        assert_eq!(shown.line, "Leni");
        assert_eq!(shown.detail, "war in Inbox · In Backups vom 01.12.2026, 02.12.2026 und 2 weiteren");
        // Already in the mailbox: not chosen.
        assert!(!shown.chosen);

        let outcome = RestoreOutcome {
            restored: vec!["a".into(), "b".into()],
            already_there: vec!["c".into()],
            not_restored: vec![NotRestored { id: "d".into(), reason: "overQuota".into() }],
        };
        assert_eq!(
            outcome_text(&outcome),
            "2 Mails zurückgeholt, im Ordner „Restored“ mit dem Datum des Backups\n1 Mail war schon im Postfach\n1 Mail nicht zurückgeholt: Postfach ist voll"
        );
    }
}
