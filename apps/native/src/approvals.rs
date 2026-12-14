//! Approvals of AI assistants (the Tauri app's `approvals/*`; `Engine::mcp_approvals`,
//! `mcp_approval`, `mcp_decide`): a banner while one waits, and a dialog that shows exactly what
//! would happen before the person says yes or no. The texts in an approval come from others (a
//! mail's subject and text) or from the assistant; the page shows them as plain text only.

use std::cell::RefCell;
use std::sync::Arc;

use chrono::{DateTime, Local};
use slint::{ComponentHandle, ModelRc, VecModel};
use uwumail_core::jmap_mcp::{Approval, Person};
use uwumail_core::model::EngineEvent;

use crate::engine::Online;
use crate::{AppWindow, ApprovalRow, ApprovalsData, DetailLine};

struct State {
    ui: slint::Weak<AppWindow>,
    online: Option<Arc<Online>>,
    list: Vec<Approval>,
    /// The approval shown in detail.
    open: Option<Approval>,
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

pub fn kind_name(kind: &str) -> &str {
    match kind {
        "send" => "Mail senden",
        "delete" => "Mails löschen",
        "emptyTrash" => "Papierkorb leeren",
        "vacation" => "Abwesenheitsnotiz ändern",
        "vacationOff" => "Abwesenheitsnotiz ausschalten",
        "invite" => "Einladung senden",
        "respond" => "Einladung beantworten",
        "cancel" => "Termin absagen",
        "prmDelete" => "Kontaktnotizen löschen",
        other => other,
    }
}

fn status_name(status: &str) -> &str {
    match status {
        "pending" => "Wartet",
        "approved" => "Erledigt",
        "declined" => "Abgelehnt",
        "expired" => "Verfallen",
        "changed" => "Geändert",
        "failed" => "Fehlgeschlagen",
        other => other,
    }
}

fn when(iso: &str) -> String {
    DateTime::parse_from_rfc3339(iso)
        .map(|d| d.with_timezone(&Local).format("%d.%m.%Y, %H:%M").to_string())
        .unwrap_or_else(|_| iso.to_string())
}

fn person(p: &Person) -> String {
    let name = match &p.name {
        Some(name) if !name.trim().is_empty() => format!("{name} <{}>", p.email),
        _ => p.email.clone(),
    };
    match p.known {
        Some(true) => format!("{name} (Bekannt)"),
        Some(false) => format!("{name} (Nicht bekannt)"),
        None => name,
    }
}

fn people(list: &[Person]) -> String {
    list.iter().map(person).collect::<Vec<_>>().join("\n")
}

fn count(n: usize, one: &str, other: &str) -> String {
    if n == 1 { one.to_string() } else { other.replace("{}", &n.to_string()) }
}

/// Exactly what would happen, as label and value, by the approval's kind.
pub fn lines(a: &Approval) -> Vec<(String, String)> {
    let d = &a.details;
    let mut out: Vec<(String, String)> = Vec::new();
    let mut push = |label: &str, value: String| {
        if !value.trim().is_empty() {
            out.push((label.to_string(), value));
        }
    };
    match a.kind.as_str() {
        "send" => {
            push("Von", d.from.as_ref().map(person).unwrap_or_default());
            let send_as = match d.send_as.as_deref() {
                Some("shared") => "Ein geteiltes Postfach",
                Some("alias") => "Ein Alias",
                Some("masked") => "Eine maskierte Adresse",
                _ => "",
            };
            push("Gesendet als", send_as.into());
            push("An", people(&d.to));
            push("Cc", people(&d.cc));
            push("Bcc", people(&d.bcc));
            push(
                "Betreff",
                d.subject.clone().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| "(Kein Betreff)".into()),
            );
            let files: Vec<String> = d
                .attachments
                .iter()
                .map(|f| if f.name.trim().is_empty() { "Datei ohne Namen".to_string() } else { f.name.clone() })
                .collect();
            push("Anhänge", files.join("\n"));
            push("Text", d.text.clone().unwrap_or_default());
        }
        "delete" => {
            let mails: Vec<String> = d
                .emails
                .iter()
                .map(|m| {
                    let from = m.from.as_ref().map(person).unwrap_or_default();
                    let subject = if m.subject.trim().is_empty() { "(Kein Betreff)" } else { &m.subject };
                    if from.is_empty() { subject.to_string() } else { format!("{from} – {subject}") }
                })
                .collect();
            push(&count(d.emails.len(), "1 Mail", "{} Mails"), mails.join("\n"));
        }
        "emptyTrash" => push(
            "Papierkorb",
            count(
                d.count.unwrap_or(0) as usize,
                "Löscht 1 Mail im Papierkorb endgültig.",
                "Löscht {} Mails im Papierkorb endgültig.",
            ),
        ),
        "vacation" => {
            push("Abwesenheitsnotiz", if d.is_enabled == Some(false) { "Ausschalten" } else { "Einschalten" }.into());
            let period = match (&d.from_date, &d.to_date) {
                (Some(from), Some(to)) => format!("Von {} bis {}", when(from), when(to)),
                _ => "Ab jetzt, bis sie ausgeschaltet wird".into(),
            };
            push("Wann", period);
            push("Betreff", d.subject.clone().unwrap_or_default());
            push("Text", d.text_body.clone().unwrap_or_default());
        }
        "vacationOff" => push("Abwesenheitsnotiz", "Die Abwesenheitsnotiz wird ausgeschaltet.".into()),
        "invite" | "respond" | "cancel" => {
            push("Termin", d.title.clone().filter(|t| !t.trim().is_empty()).unwrap_or_else(|| "(Kein Titel)".into()));
            push("Beginn", d.start.as_deref().map(when).unwrap_or_default());
            let answer = match d.participation.as_deref() {
                Some("accepted") => "Zusagen",
                Some("declined") => "Absagen",
                Some("tentative") => "Vielleicht",
                _ => "",
            };
            push("Antwort", answer.into());
            push("Teilnehmende", people(&d.attendees));
            push("Notiz", d.note.clone().unwrap_or_default());
            let changes: Vec<String> = d
                .changes
                .iter()
                .map(|c| {
                    format!(
                        "{}: {} → {}",
                        c.property,
                        c.old.as_deref().unwrap_or("(nichts)"),
                        c.new.as_deref().unwrap_or("(nichts)")
                    )
                })
                .collect();
            push("Änderungen", changes.join("\n"));
        }
        "prmDelete" => {
            let entries: Vec<String> = d.entries.iter().map(|e| format!("{} – {}", e.contact_name, e.title)).collect();
            push(&count(d.entries.len(), "1 Eintrag", "{} Einträge"), entries.join("\n"));
        }
        _ => {}
    }
    out
}

/// What can't be shown in full, so that only "Ablehnen" is offered.
fn warning(a: &Approval) -> &'static str {
    let d = &a.details;
    if d.changes_cut {
        "Nicht jede Änderung an diesem Termin lässt sich hier zeigen. Du kannst nur ablehnen; lass den Assistenten neu fragen oder ändere den Termin selbst."
    } else if d.lists_cut {
        "Nicht alles, was hier passieren würde, lässt sich zeigen: Eine Liste ist zu lang oder hat Einträge, die UwUMail nicht lesen kann. Du kannst nur ablehnen."
    } else if d.text_cut {
        "Der Text ist zu lang, um ihn hier ganz zu zeigen. Sieh dir den Entwurf an, bevor du ihn sendest."
    } else {
        ""
    }
}

pub fn may_approve(a: &Approval) -> bool {
    a.is_pending() && !a.details.lists_cut && !a.details.changes_cut
}

/// What became of it, and its tone (2 error, 3 success, 1 warning).
pub fn result(a: &Approval) -> (String, i32) {
    match a.status.as_str() {
        "approved" if a.kind == "send" => ("Gesendet.".into(), 3),
        "approved" => ("Erledigt.".into(), 3),
        "declined" => ("Abgelehnt. Es ist nichts passiert.".into(), 0),
        "expired" => ("Zu spät: Die Anfrage ist verfallen. Es ist nichts passiert.".into(), 1),
        "changed" => (
            "Es hat sich geändert, nachdem der Assistent gefragt hat. Darum ist nichts passiert. Der Assistent kann neu fragen."
                .into(),
            1,
        ),
        "failed" if a.outcome.as_deref() == Some("scopeRemoved") => (
            "Es ist nichts passiert: Der Assistent darf das nicht mehr, oder es ist für dieses Postfach ausgeschaltet."
                .into(),
            2,
        ),
        "failed" => match &a.outcome {
            Some(why) => (format!("Das hat nicht geklappt ({why})."), 2),
            None => ("Das hat nicht geklappt.".into(), 2),
        },
        _ => (String::new(), 0),
    }
}

fn row(a: &Approval) -> ApprovalRow {
    let meta = if a.is_pending() { "Wartet auf dich".to_string() } else { status_name(&a.status).to_string() };
    ApprovalRow {
        title: kind_name(&a.kind).into(),
        summary: format!("{} · {}", a.summary, a.connection_name).into(),
        meta: meta.into(),
    }
}

impl State {
    fn show(&self, ui: &AppWindow) {
        let data = ui.global::<ApprovalsData>();
        let (waiting, earlier): (Vec<&Approval>, Vec<&Approval>) = self.list.iter().partition(|a| a.is_pending());
        data.set_pending(waiting.len() as i32);
        data.set_waiting(ModelRc::new(VecModel::from(waiting.iter().map(|a| row(a)).collect::<Vec<_>>())));
        data.set_earlier(ModelRc::new(VecModel::from(earlier.iter().map(|a| row(a)).collect::<Vec<_>>())));
        if data.get_open() && self.list.is_empty() && data.get_status().is_empty() {
            data.set_status("Nichts wartet auf deine Freigabe.".into());
            data.set_status_tone(0);
        }
        let Some(a) = &self.open else {
            data.set_detail(false);
            return;
        };
        data.set_detail(true);
        data.set_d_title(kind_name(&a.kind).into());
        data.set_d_summary(a.summary.as_str().into());
        data.set_d_asked(format!("{} hat gefragt · {}", a.connection_name, when(&a.created_at)).into());
        data.set_d_expires(if a.is_pending() {
            format!("Verfällt {}, wenn du nicht entscheidest.", when(&a.expires_at)).into()
        } else {
            "".into()
        });
        let lines: Vec<DetailLine> = lines(a)
            .into_iter()
            .map(|(label, value)| DetailLine { label: label.into(), value: value.into() })
            .collect();
        data.set_d_lines(ModelRc::new(VecModel::from(lines)));
        data.set_d_warning(warning(a).into());
        data.set_d_can_reject(a.is_pending());
        data.set_d_can_approve(may_approve(a));
        data.set_d_approve(if a.kind == "send" { "Senden" } else { "Freigeben" }.into());
        let (said, tone) = result(a);
        data.set_d_result(said.into());
        data.set_d_result_tone(tone);
    }

    fn reload(&self) {
        let Some(online) = self.online.clone() else { return };
        let engine = online.engine.clone();
        online.run(async move { engine.mcp_approvals().await }, |found| {
            with(|s, ui| match found {
                Ok(list) => {
                    s.list = list;
                    // The open one as it is now.
                    if let Some(open) = &s.open
                        && let Some(fresh) = s.list.iter().find(|a| a.id == open.id && a.account_id == open.account_id)
                    {
                        s.open = Some(fresh.clone());
                    }
                    let data = ui.global::<ApprovalsData>();
                    data.set_status("".into());
                    s.show(ui);
                }
                Err(err) => {
                    let data = ui.global::<ApprovalsData>();
                    data.set_status(
                        format!("Der Server ist nicht erreichbar. Versuch es noch mal. ({})", err.message).into(),
                    );
                    data.set_status_tone(2);
                }
            });
        });
    }
}

pub fn attach(ui: &AppWindow, online: Option<Arc<Online>>) {
    let events = online.as_ref().map(|o| o.engine.subscribe());
    STATE.with(|s| *s.borrow_mut() = Some(State { ui: ui.as_weak(), online, list: Vec::new(), open: None }));
    let data = ui.global::<ApprovalsData>();
    data.on_show_list(|| {
        if let Some(ui) = STATE.with(|s| s.borrow().as_ref().and_then(|s| s.ui.upgrade())) {
            open(&ui);
        }
    });
    data.on_back(|| {
        with(|s, ui| {
            s.open = None;
            s.show(ui);
        });
    });
    data.on_pick(|waiting, index| {
        with(|s, ui| {
            let picked = s.list.iter().filter(|a| a.is_pending() == waiting).nth(index as usize).cloned();
            s.open = picked;
            s.show(ui);
            // Read again, so the decision is about what the server has now.
            let (Some(online), Some(a)) = (s.online.clone(), s.open.clone()) else { return };
            let engine = online.engine.clone();
            online.run(async move { engine.mcp_approval(&a.account_id, &a.id).await }, |fresh| {
                with(|s, ui| {
                    if let Ok(fresh) = fresh
                        && s.open.as_ref().is_some_and(|o| o.id == fresh.id)
                    {
                        s.open = Some(fresh);
                        s.show(ui);
                    }
                });
            });
        });
    });
    data.on_decide(|approve| {
        with(|s, ui| {
            let (Some(online), Some(a)) = (s.online.clone(), s.open.clone()) else { return };
            if !a.is_pending() || (approve && !may_approve(&a)) {
                return;
            }
            let data = ui.global::<ApprovalsData>();
            data.set_busy(true);
            let engine = online.engine.clone();
            online.run(async move { engine.mcp_decide(&a.account_id, &a.id, approve).await }, |decided| {
                with(|s, ui| {
                    let data = ui.global::<ApprovalsData>();
                    data.set_busy(false);
                    match decided {
                        Ok(decided) => {
                            if let Some(old) =
                                s.list.iter_mut().find(|x| x.id == decided.id && x.account_id == decided.account_id)
                            {
                                *old = decided.clone();
                            }
                            s.open = Some(decided);
                            s.show(ui);
                        }
                        Err(err) => {
                            let said = match err.code {
                                uwumail_core::ErrorCode::NotFound => "Diese Freigabe gibt es nicht mehr.".to_string(),
                                uwumail_core::ErrorCode::NotSupported => {
                                    "KI-Assistenten sind für dieses Postfach ausgeschaltet.".to_string()
                                }
                                _ => "Der Server ist nicht erreichbar. Versuch es noch mal.".to_string(),
                            };
                            data.set_d_result(said.into());
                            data.set_d_result_tone(2);
                        }
                    }
                });
            });
        });
    });

    // The list follows the engine: at the first sync and whenever a push says it changed.
    let Some(mut events) = events else { return };
    with(|s, _| s.reload());
    let follow = slint::spawn_local(async move {
        use tokio::sync::broadcast::error::RecvError;
        loop {
            match events.recv().await {
                Ok(EngineEvent::ApprovalsChanged { .. }) | Err(RecvError::Lagged(_)) => {
                    with(|s, _| s.reload());
                }
                Ok(_) => {}
                Err(RecvError::Closed) => return,
            }
        }
    });
    if let Err(err) = follow {
        crate::body::log(&format!("no event loop: {err}"));
    }
}

pub fn open(ui: &AppWindow) {
    let data = ui.global::<ApprovalsData>();
    data.set_open(true);
    data.set_status("".into());
    with(|s, ui| {
        s.open = None;
        if s.online.is_none() {
            let data = ui.global::<ApprovalsData>();
            data.set_status("Nichts wartet auf deine Freigabe.".into());
            data.set_status_tone(0);
        } else {
            let data = ui.global::<ApprovalsData>();
            data.set_status("Wird geladen …".into());
            data.set_status_tone(0);
            s.reload();
        }
        s.show(ui);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use uwumail_core::jmap_mcp::Details;

    fn approval(kind: &str, details: Details) -> Approval {
        Approval {
            id: "q1".into(),
            account_id: "a".into(),
            connection_id: "c".into(),
            connection_name: "Claude".into(),
            kind: kind.into(),
            status: "pending".into(),
            summary: "Sendet eine Mail an Leni".into(),
            details,
            created_at: "2026-12-14T09:00:00Z".into(),
            expires_at: "2026-12-15T09:00:00Z".into(),
            decided_at: None,
            outcome: None,
        }
    }

    #[test]
    fn a_mail_to_send_shows_everything_that_goes_out() {
        let details = Details {
            to: vec![Person { name: Some("Leni".into()), email: "leni@example.org".into(), known: Some(false) }],
            subject: None,
            text: Some("Hallo".into()),
            ..Details::default()
        };
        let a = approval("send", details);
        assert_eq!(
            lines(&a),
            [
                ("An".to_string(), "Leni <leni@example.org> (Nicht bekannt)".to_string()),
                ("Betreff".into(), "(Kein Betreff)".into()),
                ("Text".into(), "Hallo".into()),
            ]
        );
        assert!(may_approve(&a));
        assert_eq!(warning(&a), "");
    }

    #[test]
    fn what_cannot_be_shown_can_only_be_rejected() {
        let a = approval("delete", Details { lists_cut: true, ..Details::default() });
        assert!(!may_approve(&a));
        assert!(warning(&a).starts_with("Nicht alles"));
        let done = Approval { status: "failed".into(), outcome: Some("quota".into()), ..a };
        assert_eq!(result(&done), ("Das hat nicht geklappt (quota).".into(), 2));
        assert!(!may_approve(&done));
    }
}
