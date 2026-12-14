//! The checks of one mail in the reader, like the Tauri app's `SpamCheckCard`, `LabelSuggestCard`
//! and "Termin suchen": a second opinion on spam, the labels that fit (applied only on "Apply"),
//! and the dates in the mail, to put into a calendar. One card at a time, under the summary; an
//! answer stays for the session. The calls are `Engine::assist_spam_check`,
//! `assist_suggest_labels` and `assist_extract_events`, then `set_keywords`,
//! `assist_create_label` and `create_event` for what the person decides.

use std::collections::HashMap;
use std::sync::atomic::Ordering;

use chrono::{Datelike, NaiveDateTime, TimeDelta};
use serde_json::{Value, json};
use slint::{Model, ModelRc, SharedString, VecModel};
use uwumail_core::Error;
use uwumail_core::model::EventInput;

use super::{Assist, LANGUAGE, Then, error_text, provider_label};
use crate::{
    AppWindow, CheckView, EventRow, EventsView, LabelIdea, LabelRow, LabelsView, SpamFact, SpamReason, SpamSignal,
    SpamView,
};

/// A check of the open mail.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Check {
    Spam,
    Labels,
    Events,
}

impl Check {
    /// The reader's menu: 2 spam, 3 labels, 4 dates (0 and 1 are the summaries).
    pub fn from_action(action: i32) -> Option<Self> {
        match action {
            2 => Some(Check::Spam),
            3 => Some(Check::Labels),
            4 => Some(Check::Events),
            _ => None,
        }
    }

    /// Which card the window shows: 0 spam, 1 labels, 2 dates.
    fn which(self) -> i32 {
        match self {
            Check::Spam => 0,
            Check::Labels => 1,
            Check::Events => 2,
        }
    }

    fn title(self) -> &'static str {
        match self {
            Check::Spam => "Spam-Check",
            Check::Labels => "Neu labeln",
            Check::Events => "Termine in dieser Mail",
        }
    }

    /// What the consent question says the mail is sent for.
    fn purpose(self) -> &'static str {
        match self {
            Check::Spam => "Spam-Check",
            Check::Labels => "Labels",
            Check::Events => "Termine",
        }
    }
}

/// Labels as asked: the answer, the ticks (from "fits"), the proposals made, and where they live.
#[derive(Debug, Clone)]
struct Labels {
    answer: Value,
    choice: Vec<bool>,
    made: Vec<bool>,
    /// "2 Labels geändert", after "Apply".
    done: String,
    scope: Option<String>,
}

/// Dates as found, the calendar they can go into, and those put there.
#[derive(Debug, Clone)]
struct Events {
    answer: Value,
    calendar: Option<String>,
    added: Vec<bool>,
    /// Why the last "In Kalender" failed.
    failure: String,
}

#[derive(Debug, Clone)]
enum Answer {
    Spam(Value),
    Labels(Labels),
    Events(Events),
}

/// The check on screen and the answers kept for the session, per check and mail.
#[derive(Default)]
pub struct Checks {
    shown: Option<(Check, String)>,
    working: bool,
    error: Option<String>,
    /// An "Apply", "Create" or "Add" is on its way: no second one meanwhile.
    busy: bool,
    answers: HashMap<(Check, String), Answer>,
}

impl Assist {
    pub(super) fn connect_checks(&self, ui: &AppWindow) {
        let this = self.clone();
        ui.on_assist_action(move |action| {
            let Some(ui) = this.0.ui.upgrade() else { return };
            match Check::from_action(action) {
                Some(check) => this.check(&ui, check),
                None => this.summarize(super::Kind::from_index(action)),
            }
        });
        let this = self.clone();
        ui.on_check_again(move || {
            let shown = this.0.state.lock().unwrap().checks.shown.clone();
            if let (Some((check, mail)), Some(ui)) = (shown, this.0.ui.upgrade()) {
                this.0.state.lock().unwrap().checks.answers.remove(&(check, mail));
                this.check(&ui, check);
            }
        });
        let this = self.clone();
        ui.on_check_close(move || {
            if let Some(ui) = this.0.ui.upgrade() {
                this.close_check(&ui);
            }
        });
        let this = self.clone();
        ui.on_label_toggled(move |index, on| this.toggle_label(index as usize, on));
        let this = self.clone();
        ui.on_labels_apply(move || this.apply_labels());
        let this = self.clone();
        ui.on_label_create(move |index| this.create_label(index as usize));
        let this = self.clone();
        ui.on_event_add(move |index| this.add_event(index as usize));
    }

    /// Runs `check` on the open mail, or shows its answer from before.
    pub(super) fn check(&self, ui: &AppWindow, check: Check) {
        let Some(thread) = self.0.state.lock().unwrap().open.clone() else { return };
        let mail = thread.mail_id.clone();
        let run = self.0.check_run.fetch_add(1, Ordering::SeqCst) + 1;
        let kept = {
            let mut state = self.0.state.lock().unwrap();
            let checks = &mut state.checks;
            checks.shown = Some((check, mail.clone()));
            checks.error = None;
            checks.busy = false;
            let kept = checks.answers.contains_key(&(check, mail.clone()));
            checks.working = !kept;
            kept
        };
        self.render(ui);
        if kept {
            return;
        }
        let this = self.clone();
        self.0.runtime.spawn(async move {
            let engine = &this.0.engine;
            let answer = match check {
                Check::Spam => engine.assist_spam_check(&mail, Some(LANGUAGE)).await.map(Answer::Spam),
                Check::Labels => match engine.assist_suggest_labels(&mail, Some(LANGUAGE), Some(true)).await {
                    Ok(answer) => {
                        let scope = scope_of(&this, &thread.account_id).await;
                        let verdicts = answer["verdicts"].as_array().map_or(0, Vec::len);
                        let ideas = answer["newLabels"].as_array().map_or(0, Vec::len);
                        let choice = (0..verdicts).map(|i| answer["verdicts"][i]["fits"] == true).collect();
                        Ok(Answer::Labels(Labels {
                            answer,
                            choice,
                            made: vec![false; ideas],
                            done: String::new(),
                            scope,
                        }))
                    }
                    Err(error) => Err(error),
                },
                Check::Events => match engine.assist_extract_events(&mail, false).await {
                    Ok(answer) => {
                        let calendar = calendar_for(&this, &thread.account_id).await;
                        let added = vec![false; answer["events"].as_array().map_or(0, Vec::len)];
                        Ok(Answer::Events(Events { answer, calendar, added, failure: String::new() }))
                    }
                    Err(error) => Err(error),
                },
            };
            if this.0.check_run.load(Ordering::SeqCst) != run {
                return;
            }
            match answer {
                Ok(answer) => {
                    let mut state = this.0.state.lock().unwrap();
                    state.checks.answers.insert((check, mail), answer);
                    state.checks.working = false;
                }
                Err(error) => {
                    if let Some(destination) = error.assist.as_ref().and_then(|failure| failure.consent.clone()) {
                        this.0.state.lock().unwrap().consent = Some((destination.clone(), Then::Check(check)));
                        this.ask_consent(&destination, check.purpose());
                    }
                    let mut state = this.0.state.lock().unwrap();
                    state.checks.working = false;
                    state.checks.error = Some(error_text(&error));
                }
            }
            this.render_later(run);
        });
    }

    /// A check that could not even start (the consent could not be kept).
    pub(super) fn check_failed(&self, check: Check, error: &Error) {
        {
            let mut state = self.0.state.lock().unwrap();
            let mail = state.open.as_ref().map(|thread| thread.mail_id.clone()).unwrap_or_default();
            state.checks.shown = Some((check, mail));
            state.checks.working = false;
            state.checks.error = Some(error_text(error));
        }
        if let Some(ui) = self.0.ui.upgrade() {
            self.render(&ui);
        }
    }

    /// Hides the card and drops an answer still on its way.
    pub(super) fn close_check(&self, ui: &AppWindow) {
        self.0.check_run.fetch_add(1, Ordering::SeqCst);
        let mut state = self.0.state.lock().unwrap();
        state.checks.shown = None;
        state.checks.working = false;
        state.checks.error = None;
        drop(state);
        ui.set_check(CheckView::default());
    }

    fn render_later(&self, run: u64) {
        let this = self.clone();
        let _ = self.0.ui.clone().upgrade_in_event_loop(move |ui| {
            if this.0.check_run.load(Ordering::SeqCst) == run {
                this.render(&ui);
            }
        });
    }

    /// Puts the card for the check on screen as the state has it.
    fn render(&self, ui: &AppWindow) {
        let state = self.0.state.lock().unwrap();
        let checks = &state.checks;
        let Some((check, mail)) = checks.shown.clone() else {
            ui.set_check(CheckView::default());
            return;
        };
        let answer = checks.answers.get(&(check, mail));
        let by = answer.map(|answer| match answer {
            Answer::Spam(value) => provider_label(value),
            Answer::Labels(labels) => provider_label(&labels.answer),
            Answer::Events(events) => provider_label(&events.answer["answer"]),
        });
        let state_index = if checks.working {
            0
        } else if checks.error.is_some() {
            2
        } else {
            1
        };
        ui.set_check(CheckView {
            shown: true,
            which: check.which(),
            state: state_index,
            title: check.title().into(),
            message: checks.error.clone().unwrap_or_default().into(),
            by: by.filter(|by| !by.is_empty()).unwrap_or_default().into(),
        });
        match answer {
            Some(Answer::Spam(value)) if state_index == 1 => ui.set_spam_card(spam_view(value)),
            Some(Answer::Labels(labels)) if state_index == 1 => ui.set_labels_card(labels_view(labels)),
            Some(Answer::Events(events)) if state_index == 1 => {
                let now = chrono::Local::now().naive_local();
                ui.set_events_card(events_view(events, now));
            }
            _ => {}
        }
    }

    /// The labels' answer on screen, to change.
    fn with_labels<T>(&self, change: impl FnOnce(&mut Labels) -> T) -> Option<(T, String)> {
        let mut state = self.0.state.lock().unwrap();
        let (check, mail) = state.checks.shown.clone()?;
        if check != Check::Labels || state.checks.working {
            return None;
        }
        match state.checks.answers.get_mut(&(check, mail.clone())) {
            Some(Answer::Labels(labels)) => Some((change(labels), mail)),
            _ => None,
        }
    }

    /// A tick changed: its note and the count on "Apply" follow; the rows stay (and the focus).
    fn toggle_label(&self, index: usize, on: bool) {
        let Some((labels, _)) = self.with_labels(|labels| {
            if let Some(choice) = labels.choice.get_mut(index) {
                *choice = on;
            }
            labels.done.clear();
            labels.clone()
        }) else {
            return;
        };
        let Some(ui) = self.0.ui.upgrade() else { return };
        let card = ui.get_labels_card();
        if let Some(row) = label_rows(&labels).into_iter().nth(index) {
            card.rows.set_row_data(index, row);
        }
        ui.set_labels_card(LabelsView { rows: card.rows.clone(), ideas: card.ideas.clone(), ..labels_view(&labels) });
    }

    /// "Apply": sets and takes off only the labels whose tick differs from the mail.
    fn apply_labels(&self) {
        let Some((labels, mail)) = self.with_labels(|labels| labels.clone()) else { return };
        let changes = label_changes(&labels);
        if changes.is_empty() || !self.start_busy() {
            return;
        }
        let this = self.clone();
        self.0.runtime.spawn(async move {
            let result = async {
                let scope = labels.scope.clone().ok_or_else(|| Error::assist("notFound", "No labels here."))?;
                let all = this.0.engine.assist_labels(&scope, Some(LANGUAGE)).await?;
                let keywords: HashMap<String, bool> = changes
                    .iter()
                    .filter_map(|(id, on)| {
                        let label = all.as_array()?.iter().find(|label| label["id"] == id.as_str())?;
                        Some((label["keyword"].as_str()?.to_string(), *on))
                    })
                    .collect();
                this.0.engine.set_keywords(std::slice::from_ref(&mail), &keywords).await?;
                Ok::<usize, Error>(keywords.len())
            }
            .await;
            this.finish_busy(move |state| {
                if let Some(Answer::Labels(labels)) = state.answers.get_mut(&(Check::Labels, mail)) {
                    match result {
                        Ok(count) => {
                            let choice = labels.choice.clone();
                            for (i, on) in choice.into_iter().enumerate() {
                                labels.answer["verdicts"][i]["isSet"] = json!(on);
                            }
                            labels.done = match count {
                                1 => "1 Label geändert".into(),
                                n => format!("{n} Labels geändert"),
                            };
                        }
                        Err(error) => labels.done = error_text(&error),
                    }
                }
            });
        });
    }

    /// "Create and set": makes a proposed label and puts it on the mail.
    fn create_label(&self, index: usize) {
        let Some((labels, mail)) = self.with_labels(|labels| labels.clone()) else { return };
        let idea = labels.answer["newLabels"][index].clone();
        if idea.is_null() || labels.made.get(index) == Some(&true) || !self.start_busy() {
            return;
        }
        let this = self.clone();
        self.0.runtime.spawn(async move {
            let result = async {
                let scope = labels.scope.clone().ok_or_else(|| Error::assist("notFound", "No labels here."))?;
                let input = json!({ "name": idea["name"], "description": idea["description"], "color": idea["color"] });
                let label = this.0.engine.assist_create_label(&scope, input, Some(LANGUAGE)).await?;
                let keyword = label["keyword"].as_str().unwrap_or_default().to_string();
                this.0.engine.set_keywords(std::slice::from_ref(&mail), &HashMap::from([(keyword, true)])).await
            }
            .await;
            this.finish_busy(move |state| {
                if let Some(Answer::Labels(labels)) = state.answers.get_mut(&(Check::Labels, mail)) {
                    match result {
                        Ok(()) => {
                            if let Some(made) = labels.made.get_mut(index) {
                                *made = true;
                            }
                            labels.done = format!("„{}“ angelegt und gesetzt", idea["name"].as_str().unwrap_or(""));
                        }
                        Err(error) => labels.done = error_text(&error),
                    }
                }
            });
        });
    }

    /// "In Kalender": the date goes into the mailbox's calendar as it was read.
    fn add_event(&self, index: usize) {
        let found = {
            let state = self.0.state.lock().unwrap();
            match state.checks.shown.clone().and_then(|key| state.checks.answers.get(&key).cloned().zip(Some(key))) {
                Some((Answer::Events(events), (_, mail))) => Some((events, mail)),
                _ => None,
            }
        };
        let Some((events, mail)) = found else { return };
        let (Some(calendar), event) = (events.calendar.clone(), events.answer["events"][index].clone()) else { return };
        if event.is_null() || events.added.get(index) == Some(&true) || !self.start_busy() {
            return;
        }
        let this = self.clone();
        self.0.runtime.spawn(async move {
            let result = this.0.engine.create_event(event_input(&event, &calendar, device_zone())).await;
            this.finish_busy(move |state| {
                if let Some(Answer::Events(events)) = state.answers.get_mut(&(Check::Events, mail)) {
                    match result {
                        Ok(_) => {
                            if let Some(added) = events.added.get_mut(index) {
                                *added = true;
                            }
                            events.failure.clear();
                        }
                        Err(error) => events.failure = error_text(&error),
                    }
                }
            });
        });
    }

    fn start_busy(&self) -> bool {
        let mut state = self.0.state.lock().unwrap();
        !std::mem::replace(&mut state.checks.busy, true)
    }

    /// Ends an "Apply", "Create" or "Add" and shows its outcome.
    fn finish_busy(&self, done: impl FnOnce(&mut Checks) + Send + 'static) {
        let this = self.clone();
        let _ = self.0.ui.clone().upgrade_in_event_loop(move |ui| {
            {
                let mut state = this.0.state.lock().unwrap();
                state.checks.busy = false;
                done(&mut state.checks);
            }
            this.render(&ui);
        });
    }
}

/// The place the mailbox's labels live in (the device, or its UwUMail server).
async fn scope_of(assist: &Assist, account_id: &str) -> Option<String> {
    let scopes = assist.0.engine.assist_scopes().await.ok()?;
    scopes.as_array()?.iter().find_map(|scope| {
        let mine = scope["accountIds"].as_array()?.iter().any(|id| id == account_id);
        mine.then(|| scope["id"].as_str().map(String::from)).flatten()
    })
}

/// The mailbox's calendar new dates go into: its default one it may write, else the first.
async fn calendar_for(assist: &Assist, account_id: &str) -> Option<String> {
    let calendars = assist.0.engine.calendars().await.ok()?;
    let mut usable: Vec<_> = calendars
        .into_iter()
        .filter(|calendar| calendar.account_id == account_id && calendar.may_write)
        .filter(|calendar| !calendar.is_birthdays && !calendar.is_local)
        .collect();
    usable.sort_by_key(|calendar| (!calendar.is_default, calendar.sort_order));
    usable.into_iter().next().map(|calendar| calendar.id)
}

/// This device's IANA zone, for dates the mail gives no zone for.
fn device_zone() -> Option<String> {
    iana_time_zone::get_timezone().ok()
}

fn event_input(event: &Value, calendar: &str, zone: Option<String>) -> EventInput {
    let text = |key: &str| event[key].as_str().unwrap_or_default().to_string();
    let all_day = event["allDay"] == true;
    EventInput {
        calendar_id: calendar.to_string(),
        title: text("title"),
        description: text("description"),
        location: text("location"),
        all_day,
        start: text("start"),
        end: text("end"),
        time_zone: if all_day { None } else { event["timeZone"].as_str().map(String::from).or(zone) },
        recurrence: None,
    }
}

fn model<T: Clone + 'static>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(items))
}

// ------------------------------------------------------------------ spam

const VERDICTS: [(&str, &str, &str, i32); 4] = [
    ("legitimate", "Sieht echt aus", "Nichts deutet auf Spam oder Betrug hin.", 0),
    ("suspicious", "Verdächtig", "Einiges ist merkwürdig. Sei vorsichtig mit Links und Anhängen.", 1),
    ("spam", "Spam", "Höchstwahrscheinlich unerwünschte Werbung oder Massenmail.", 2),
    (
        "phishing",
        "Phishing",
        "Vermutlich ein Versuch, an dein Passwort, Geld oder deine Daten zu kommen. Klick keine Links an und öffne keine Anhänge.",
        3,
    ),
];

const BANDS: [(&str, &str, i32); 5] = [
    ("clean", "klar unbedenklich", 0),
    ("leaningClean", "eher unbedenklich", 0),
    ("unclear", "unklar", 1),
    ("leaningSpam", "eher Spam", 2),
    ("spam", "klar Spam", 2),
];

/// The facts the core weighs, by their code, in the Tauri app's words.
const EVIDENCE: [(&str, &str); 34] = [
    ("FILTER_WANTED", "Der Spamfilter fand nichts Bedenkliches"),
    ("FILTER_OVER_LIMIT", "Über der Grenze des Spamfilters"),
    ("FILTER_SOME_POINTS", "Einige Punkte vom Spamfilter"),
    ("DMARC_PASS", "DMARC bestanden: kommt wirklich von dieser Domain"),
    ("DMARC_FAIL", "DMARC nicht bestanden: Absender womöglich gefälscht"),
    ("SPF_DKIM_PASS", "SPF oder DKIM bestanden"),
    ("SPF_DKIM_FAIL", "SPF oder DKIM nicht bestanden"),
    ("NO_AUTHENTICATION", "Gar keine Authentifizierung"),
    ("WRITTEN_TO", "Du hast diesem Absender schon geschrieben"),
    ("IN_CONTACTS", "In deinem Adressbuch"),
    ("KNOWN_SENDER", "Hat dir schon öfter geschrieben"),
    ("EARLIER_IN_JUNK", "Frühere Mails dieses Absenders landeten im Spam"),
    ("FIRST_MAIL", "Erste Mail von diesem Absender"),
    ("IN_JUNK", "Liegt im Spam-Ordner"),
    ("PAYMENT_REQUEST", "Fordert Geld oder Zahlungsdaten"),
    ("URGENCY", "Drängt zur Eile"),
    ("LOOKALIKE_BRAND_FROM", "Absenderdomain ahmt eine bekannte Marke nach"),
    ("BRAND_IN_FROM_DOMAIN", "Absenderdomain trägt einen Markennamen"),
    ("LOOKALIKE_CONTACT_FROM", "Absenderdomain ahmt einen deiner Kontakte nach"),
    ("FROM_NAME_SPOOFS_ADDRESS", "Anzeigename zeigt eine andere Adresse"),
    ("FROM_NAME_SHOWS_DOMAIN", "Anzeigename zeigt eine andere Domain"),
    ("BRAND_IN_FROM_NAME", "Markenname im Anzeigenamen, gesendet von woanders"),
    ("REPLY_TO_OTHER_SITE", "Antworten gehen an eine andere Seite"),
    ("LOOKALIKE_BRAND_LINK", "Link ahmt eine bekannte Marke nach"),
    ("BRAND_LINK_TEXT", "Linktext nennt eine Marke, der Link führt woandershin"),
    ("TRACKED_LINK_TEXT", "Linktext und Ziel unterscheiden sich (Tracking-Link)"),
    ("PHISHING_LINK_TEXT", "Linktext zeigt eine andere Adresse als das Ziel"),
    ("BRAND_IN_SUBJECT", "Markenname im Betreff mit einer Warnung"),
    ("CREDENTIAL_REQUEST", "Fragt Zugangsdaten außerhalb der Seite der Marke ab"),
    ("LOOKALIKE_LINK", "Link zu einer Doppelgänger-Domain"),
    ("LINK_TO_IP", "Link zu einer nackten IP-Adresse"),
    ("HTML_ATTACHMENT", "HTML-Anhang (oft eine gefälschte Anmeldeseite)"),
    ("MALWARE_LINK", "Link zu einer bekannten Schadsoftware-Seite"),
    ("SPAMHAUS_DBL_MALICIOUS", "Link zu einer als bösartig gelisteten Domain"),
];

/// `1.5` → `1,5`; signed: `+1,5`, `−2,0`.
fn points(value: f64, signed: bool) -> String {
    let text = format!("{:.1}", value.abs()).replace('.', ",");
    match (signed, value) {
        (true, v) if v > 0.0 => format!("+{text}"),
        (_, v) if v < 0.0 => format!("−{text}"),
        _ => text,
    }
}

/// A model's confidence in words: its numbers are no real probabilities.
fn certainty(confidence: f64) -> &'static str {
    if confidence < 0.6 {
        "unsicher"
    } else if confidence < 0.85 {
        "ziemlich sicher"
    } else {
        "sicher"
    }
}

fn verdict_words(verdict: &str) -> (&'static str, &'static str, i32) {
    let (_, name, hint, tone) = VERDICTS.iter().find(|(id, ..)| *id == verdict).copied().unwrap_or(VERDICTS[1]);
    (name, hint, tone)
}

/// `pass` is good, the failures bad, anything else neither.
fn auth_word(name: &str, value: &Value) -> String {
    match value.as_str() {
        Some(result) => format!("{name} {result}"),
        None => format!("{name} keins"),
    }
}

fn spam_view(answer: &Value) -> SpamView {
    let verdict = answer["verdict"].as_str().unwrap_or("suspicious");
    let (name, hint, tone) = verdict_words(verdict);
    let confidence = answer["confidence"].as_f64().unwrap_or(0.5).clamp(0.0, 1.0);
    let note = match answer["modelVerdict"].as_str() {
        Some(model) if model != verdict => format!(
            "Das Modell meinte „{}“, das geben die Fakten aber nicht her. Das Urteil bleibt in dem Rahmen, den sie zulassen.",
            verdict_words(model).0
        ),
        _ => String::new(),
    };
    // Older servers send the reasons only as text.
    let details = answer["reasonDetails"].as_array().filter(|details| !details.is_empty());
    let reasons: Vec<SpamReason> = match details {
        Some(details) => details
            .iter()
            .map(|reason| SpamReason {
                text: reason["text"].as_str().unwrap_or_default().into(),
                source: match (reason["quote"].as_str(), reason["fact"].as_str()) {
                    (Some(quote), _) => format!("In der Mail: „{quote}“").into(),
                    (None, Some(_)) => "Beruht auf den geprüften Fakten".into(),
                    _ => SharedString::new(),
                },
            })
            .collect(),
        None => answer["reasons"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(|text| SpamReason { text: text.into(), source: SharedString::new() })
            .collect(),
    };
    let dropped = match answer["droppedReasons"].as_u64().unwrap_or(0) {
        0 => String::new(),
        1 => "1 Grund des Modells wurde weggelassen, weil nichts in der Mail ihn belegt.".into(),
        n => format!("{n} Gründe des Modells wurden weggelassen, weil nichts in der Mail sie belegt."),
    };
    let facts = &answer["facts"];
    let (band, band_tone) = match facts["band"].as_str() {
        Some(band) => {
            let (_, words, tone) = BANDS.iter().find(|(id, ..)| *id == band).copied().unwrap_or(BANDS[2]);
            (format!("{words} · {} Punkte", points(facts["score"].as_f64().unwrap_or(0.0), true)), tone)
        }
        None => (String::new(), 1),
    };
    let mut evidence: Vec<&Value> = facts["evidence"].as_array().into_iter().flatten().collect();
    evidence.sort_by(|a, b| {
        let weight = |v: &Value| v["weight"].as_f64().unwrap_or(0.0).abs();
        weight(b).total_cmp(&weight(a))
    });
    let facts: Vec<SpamFact> = evidence
        .into_iter()
        .map(|item| {
            let code = item["code"].as_str().unwrap_or_default();
            SpamFact {
                text: EVIDENCE.iter().find(|(id, _)| *id == code).map_or(code, |(_, text)| text).into(),
                detail: item["detail"].as_str().unwrap_or_default().into(),
                points: points(item["weight"].as_f64().unwrap_or(0.0), true).into(),
                good: item["tone"] == "good",
            }
        })
        .collect();
    SpamView {
        verdict: name.into(),
        tone,
        share: confidence as f32,
        certainty: certainty(confidence).into(),
        hint: hint.into(),
        note: note.into(),
        reasons: model(reasons),
        dropped: dropped.into(),
        band: band.into(),
        band_tone,
        facts: model(facts),
        signals: model(spam_signals(&answer["signals"])),
    }
}

/// What the server found, as label and value pairs.
fn spam_signals(signals: &Value) -> Vec<SpamSignal> {
    let signal = |label: &str, value: String, detail: String| SpamSignal {
        label: label.into(),
        value: value.into(),
        detail: detail.into(),
    };
    let auth = &signals["authentication"];
    let none = ["spf", "dkim", "dmarc"].iter().all(|name| auth[name].is_null());
    let mut out = vec![signal(
        "Absenderprüfung",
        if none {
            "Nicht geprüft: Die Mail kam nicht von einem anderen Server.".into()
        } else {
            [("SPF", "spf"), ("DKIM", "dkim"), ("DMARC", "dmarc")]
                .iter()
                .map(|(name, key)| auth_word(name, &auth[key]))
                .collect::<Vec<_>>()
                .join(" · ")
        },
        auth["fromDomain"].as_str().map(|domain| format!("Absenderdomain {domain}")).unwrap_or_default(),
    )];
    let tests: Vec<&str> = signals["tests"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let tests = match tests.len() {
        0 => String::new(),
        n if n > 12 => format!("{} +{}", tests[..12].join(", "), n - 12),
        _ => tests.join(", "),
    };
    out.push(signal(
        "Spamfilter",
        match (signals["spamScore"].as_f64(), signals["spamThreshold"].as_f64()) {
            (None, _) => "Der Spamfilter hat sich diese Mail nicht angesehen.".into(),
            (Some(score), None) => format!("{} Punkte", points(score, false)),
            (Some(score), Some(limit)) => format!("{} von {} Punkten", points(score, false), points(limit, false)),
        },
        tests,
    ));
    out.push(signal(
        "Ordner",
        if signals["inJunk"] == true { "Im Spam-Ordner" } else { "Nicht im Spam-Ordner" }.into(),
        String::new(),
    ));
    let sender = &signals["sender"];
    if !sender.is_null() {
        let earlier = sender["earlierMessages"].as_u64().unwrap_or(0);
        let junk = sender["earlierInJunk"].as_u64().unwrap_or(0);
        out.push(signal(
            "Absender",
            sender["address"].as_str().unwrap_or_default().into(),
            match (earlier, junk) {
                (0, _) => "Erste Mail von dieser Adresse".into(),
                (1, 0) => "1 frühere Mail von dieser Adresse".into(),
                (n, 0) => format!("{n} frühere Mails von dieser Adresse"),
                (1, j) => format!("1 frühere Mail, davon {j} im Spam"),
                (n, j) => format!("{n} frühere Mails, davon {j} im Spam"),
            },
        ));
        out.push(signal(
            "Deine Mails dorthin",
            match sender["writtenTo"].as_u64().unwrap_or(0) {
                0 => "Du hast dieser Adresse noch nie geschrieben".into(),
                1 => "Du hast ihr einmal geschrieben".into(),
                n => format!("Du hast ihr {n}-mal geschrieben"),
            },
            String::new(),
        ));
        out.push(signal(
            "Adressbuch",
            if sender["inContacts"] == true { "In deinem Adressbuch" } else { "Nicht in deinem Adressbuch" }.into(),
            String::new(),
        ));
        if let Some(at) = sender["firstSeen"].as_str().and_then(parse_local) {
            out.push(signal("Erste Mail", day(at), String::new()));
        }
    }
    out
}

// ---------------------------------------------------------------- labels

/// Per label whose tick differs from the mail: its id and whether it goes on.
fn label_changes(labels: &Labels) -> Vec<(String, bool)> {
    labels
        .choice
        .iter()
        .enumerate()
        .filter_map(|(i, on)| {
            let verdict = &labels.answer["verdicts"][i];
            (*on != (verdict["isSet"] == true)).then(|| (verdict["labelId"].as_str().unwrap_or_default().into(), *on))
        })
        .collect()
}

fn label_rows(labels: &Labels) -> Vec<LabelRow> {
    labels.answer["verdicts"]
        .as_array()
        .into_iter()
        .flatten()
        .zip(&labels.choice)
        .map(|(verdict, on)| {
            let set = verdict["isSet"] == true;
            LabelRow {
                name: verdict["name"].as_str().unwrap_or_default().into(),
                reason: verdict["reason"].as_str().unwrap_or_default().into(),
                fits: verdict["fits"] == true,
                checked: *on,
                note: match (set, *on) {
                    (false, true) => "wird gesetzt",
                    (true, false) => "wird entfernt",
                    (true, true) => "jetzt gesetzt",
                    (false, false) => "",
                }
                .into(),
            }
        })
        .collect()
}

fn labels_view(labels: &Labels) -> LabelsView {
    let ideas: Vec<LabelIdea> = labels.answer["newLabels"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .map(|(i, idea)| LabelIdea {
            name: idea["name"].as_str().unwrap_or_default().into(),
            description: idea["description"].as_str().unwrap_or_default().into(),
            reason: idea["reason"].as_str().unwrap_or_default().into(),
            color: color(idea["color"].as_str().unwrap_or_default()),
            made: labels.made.get(i) == Some(&true),
        })
        .collect();
    let changes = label_changes(labels).len();
    let rows = label_rows(labels);
    LabelsView {
        empty: if rows.is_empty() && ideas.is_empty() { "Du hast noch keine Labels." } else { "" }.into(),
        rows: model(rows),
        ideas: model(ideas),
        changes: changes as i32,
        apply: match changes {
            0 => "Keine Änderungen".into(),
            1 => "1 Änderung übernehmen".into(),
            n => format!("{n} Änderungen übernehmen").into(),
        },
        done: labels.done.clone().into(),
    }
}

/// `#7c3aed` → its colour; anything else the accent's pink.
fn color(hex: &str) -> slint::Color {
    let value = hex.strip_prefix('#').filter(|hex| hex.len() == 6).and_then(|hex| u32::from_str_radix(hex, 16).ok());
    slint::Color::from_argb_encoded(0xff00_0000 | value.unwrap_or(0xe11d74))
}

// ---------------------------------------------------------------- events

const WEEKDAYS: [&str; 7] = ["Mo.", "Di.", "Mi.", "Do.", "Fr.", "Sa.", "So."];
const MONTHS: [&str; 12] =
    ["Jan.", "Feb.", "März", "Apr.", "Mai", "Juni", "Juli", "Aug.", "Sept.", "Okt.", "Nov.", "Dez."];

/// `Fr., 15. Jan. 2027`
fn day(at: NaiveDateTime) -> String {
    let date = at.date();
    format!(
        "{}, {}. {} {}",
        WEEKDAYS[date.weekday().num_days_from_monday() as usize],
        date.day(),
        MONTHS[date.month0() as usize],
        date.year()
    )
}

fn parse_local(text: &str) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(text.get(..19)?, "%Y-%m-%dT%H:%M:%S").ok()
}

/// When a date is, in the reader's words: `Fr., 15. Jan. 2027, 15:00–16:00`, a whole day, or
/// whole days (the end is the day after the last one).
fn when(start: &str, end: &str, all_day: bool) -> String {
    let (Some(start), Some(end)) = (parse_local(start), parse_local(end)) else { return start.to_string() };
    let time = |at: NaiveDateTime| at.format("%H:%M").to_string();
    if all_day {
        let last = end - TimeDelta::days(1);
        return if last.date() <= start.date() { day(start) } else { format!("{} – {}", day(start), day(last)) };
    }
    if start.date() == end.date() {
        format!("{}, {}–{}", day(start), time(start), time(end))
    } else {
        format!("{}, {} – {}, {}", day(start), time(start), day(end), time(end))
    }
}

fn events_view(events: &Events, now: NaiveDateTime) -> EventsView {
    let rows: Vec<EventRow> = events.answer["events"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .map(|(i, event)| {
            let text = |key: &str| event[key].as_str().unwrap_or_default();
            let when = when(text("start"), text("end"), event["allDay"] == true);
            let over = parse_local(text("end")).is_some_and(|end| end < now);
            EventRow {
                add: format!("{}, {when}, in den Kalender eintragen", text("title")).into(),
                title: text("title").into(),
                when: when.into(),
                place: text("location").into(),
                quote: if text("quote").is_empty() { String::new() } else { format!("„{}“", text("quote")) }.into(),
                over: if over { "Schon vorbei." } else { "" }.into(),
                added: events.added.get(i) == Some(&true),
            }
        })
        .collect();
    let count = rows.len();
    EventsView {
        heading: match count {
            0 => "In dieser Mail steht kein anstehender Termin.".into(),
            1 => "1 Termin erkannt".into(),
            n => format!("{n} Termine erkannt").into(),
        },
        events: model(rows),
        can_add: events.calendar.is_some(),
        calendar_note: if !events.failure.is_empty() {
            events.failure.clone()
        } else if events.calendar.is_none() && count > 0 {
            "Diesem Postfach gehört kein Kalender, in den du eintragen kannst.".into()
        } else {
            String::new()
        }
        .into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_spam_check_in_the_readers_words() {
        let answer = json!({
            "verdict": "spam", "confidence": 0.9, "modelVerdict": "phishing",
            "reasons": ["x"],
            "reasonDetails": [{ "text": "Drängt.", "quote": "Jetzt sofort", "fact": null },
                              { "text": "Unbekannt.", "quote": null, "fact": "F2" }],
            "droppedReasons": 2,
            "facts": { "score": 4.5, "band": "leaningSpam", "evidence": [
                { "code": "FIRST_MAIL", "tone": "bad", "weight": 0.5, "detail": null },
                { "code": "URGENCY", "tone": "bad", "weight": 2.0, "detail": "sofort" },
                { "code": "DMARC_PASS", "tone": "good", "weight": -1.0, "detail": "example.com" } ] },
            "signals": { "authentication": { "spf": "pass", "dkim": null, "dmarc": "fail", "fromDomain": "example.com" },
                         "spamScore": 3.2, "spamThreshold": 5.0, "tests": ["A", "B"], "inJunk": false,
                         "sender": { "address": "x@example.com", "earlierMessages": 3, "earlierInJunk": 1,
                                     "writtenTo": 0, "inContacts": false, "firstSeen": "2026-01-02T10:00:00Z" } },
        });
        let view = spam_view(&answer);
        assert_eq!((view.verdict.as_str(), view.tone, view.certainty.as_str()), ("Spam", 2, "sicher"));
        assert!(view.note.contains("„Phishing“"));
        assert_eq!(view.reasons.row_data(0).unwrap().source, "In der Mail: „Jetzt sofort“");
        assert_eq!(view.reasons.row_data(1).unwrap().source, "Beruht auf den geprüften Fakten");
        assert!(view.dropped.starts_with("2 Gründe"));
        assert_eq!((view.band.as_str(), view.band_tone), ("eher Spam · +4,5 Punkte", 2));
        let first = view.facts.row_data(0).unwrap();
        assert_eq!((first.text.as_str(), first.points.as_str(), first.good), ("Drängt zur Eile", "+2,0", false));
        assert_eq!(view.facts.row_data(1).unwrap().points, "−1,0");
        let signals: Vec<SpamSignal> = view.signals.iter().collect();
        assert_eq!(signals[0].value, "SPF pass · DKIM keins · DMARC fail");
        assert_eq!(signals[1].value, "3,2 von 5,0 Punkten");
        assert_eq!(signals[3].detail, "3 frühere Mails, davon 1 im Spam");
        assert_eq!(signals.last().unwrap().value, "Fr., 2. Jan. 2026");
        // Older servers: reasons as text, no facts.
        let old = spam_view(&json!({ "verdict": "legitimate", "confidence": 0.3, "reasons": ["Gut."], "signals": {} }));
        assert_eq!((old.certainty.as_str(), old.reasons.row_count(), old.band.as_str()), ("unsicher", 1, ""));
    }

    #[test]
    fn labels_change_only_what_differs() {
        let mut labels = Labels {
            answer: json!({ "verdicts": [
                { "labelId": "a", "name": "Rechnungen", "reason": "Ein Betrag.", "fits": true, "isSet": false },
                { "labelId": "b", "name": "Arbeit", "reason": "Privat.", "fits": false, "isSet": true },
                { "labelId": "c", "name": "Reisen", "reason": "Nein.", "fits": false, "isSet": false } ],
                "newLabels": [] }),
            choice: vec![true, false, false],
            made: Vec::new(),
            done: String::new(),
            scope: Some("device".into()),
        };
        assert_eq!(label_changes(&labels), vec![("a".to_string(), true), ("b".to_string(), false)]);
        let view = labels_view(&labels);
        assert_eq!((view.changes, view.apply.as_str()), (2, "2 Änderungen übernehmen"));
        let notes: Vec<SharedString> = view.rows.iter().map(|row| row.note).collect();
        assert_eq!(notes, ["wird gesetzt", "wird entfernt", ""]);
        labels.choice = vec![false, true, false];
        assert_eq!(labels_view(&labels).apply, "Keine Änderungen");
        assert_eq!(labels_view(&labels).rows.row_data(1).unwrap().note, "jetzt gesetzt");
        let none = Labels { answer: json!({ "verdicts": [], "newLabels": [] }), choice: Vec::new(), ..labels };
        assert_eq!(labels_view(&none).empty, "Du hast noch keine Labels.");
        assert_eq!(color("#7c3aed"), slint::Color::from_rgb_u8(0x7c, 0x3a, 0xed));
    }

    #[test]
    fn dates_in_the_readers_words() {
        assert_eq!(when("2027-01-15T15:00:00", "2027-01-15T16:00:00", false), "Fr., 15. Jan. 2027, 15:00–16:00");
        assert_eq!(when("2027-01-15T00:00:00", "2027-01-16T00:00:00", true), "Fr., 15. Jan. 2027");
        assert_eq!(when("2027-03-01T00:00:00", "2027-03-04T00:00:00", true), "Mo., 1. März 2027 – Mi., 3. März 2027");
        assert_eq!(
            when("2027-01-15T22:00:00", "2027-01-16T01:00:00", false),
            "Fr., 15. Jan. 2027, 22:00 – Sa., 16. Jan. 2027, 01:00"
        );
        let events = Events {
            answer: json!({ "events": [{ "title": "Kaffee", "start": "2027-01-15T15:00:00", "end": "2027-01-15T16:00:00",
                                         "allDay": false, "location": "Café", "quote": "am Freitag" }] }),
            calendar: None,
            added: vec![false],
            failure: String::new(),
        };
        let now = parse_local("2027-02-01T00:00:00").unwrap();
        let view = events_view(&events, now);
        let row = view.events.row_data(0).unwrap();
        assert_eq!((row.quote.as_str(), row.over.as_str()), ("„am Freitag“", "Schon vorbei."));
        assert_eq!(row.add, "Kaffee, Fr., 15. Jan. 2027, 15:00–16:00, in den Kalender eintragen");
        assert_eq!(view.heading, "1 Termin erkannt");
        assert!(!view.can_add && !view.calendar_note.is_empty());
        let input = event_input(&events.answer["events"][0], "cal", Some("Europe/Berlin".into()));
        assert_eq!((input.time_zone.as_deref(), input.location.as_str()), (Some("Europe/Berlin"), "Café"));
    }
}
