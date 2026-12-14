//! The assistant in the native app (Phase 6): summaries in the reader that stream in, the
//! question before mail first goes to a provider, and the assistant's page. Everything it does
//! comes from `uwumail_core::Engine` (`assist_*`); this module only runs those calls on the
//! engine's runtime and puts their answers into the window. Like the Tauri app's `SummaryCard`, a
//! summary can be stopped, asked for again and closed, and a finished one stays for the session.
//! The checks of one mail (spam check, labels, dates) are in `checks`, the providers on the
//! assistant's page in `providers`.

mod checks;
mod providers;

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use slint::{ModelRc, SharedString, VecModel, Weak};
use uwumail_core::assist::consent::{Destination, SERVER_KIND};
use uwumail_core::assist::summary::summary_parts;
use uwumail_core::assist::{StreamEvent, StreamSink};
use uwumail_core::{Engine, Error, ErrorCode};

use crate::{AppWindow, AssistCan, AssistFeatureRow, AssistScopeView, ConsentView, SummaryView};

/// The reader's language for the model's answers; the native app speaks German for now.
const LANGUAGE: &str = "de";

/// What a summary covers: the whole conversation, or one mail (the newest that came in).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Thread,
    Mail,
}

impl Kind {
    /// The reader's menu: 0 the conversation, 1 one mail.
    pub fn from_index(index: i32) -> Self {
        if index == 0 { Kind::Thread } else { Kind::Mail }
    }
}

/// The conversation open in the reader, as the assistant needs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenThread {
    pub thread_id: String,
    pub account_id: String,
    /// The mail "Summarize" alone means: the newest that came in, else the newest at all.
    pub mail_id: String,
    /// Mails in the conversation (drafts left out).
    pub count: usize,
}

impl OpenThread {
    fn key(&self, kind: Kind) -> String {
        match kind {
            Kind::Thread => format!("thread:{}", self.thread_id),
            Kind::Mail => format!("mail:{}", self.mail_id),
        }
    }

    fn request(&self, kind: Kind) -> Value {
        match kind {
            Kind::Thread => json!({ "threadId": self.thread_id, "language": LANGUAGE }),
            Kind::Mail => json!({ "emailId": self.mail_id, "language": LANGUAGE }),
        }
    }

    fn title(&self, kind: Kind) -> String {
        match kind {
            Kind::Thread => format!("Zusammenfassung von {} Mails", self.count),
            Kind::Mail => "Zusammenfassung".to_string(),
        }
    }
}

/// What the assistant may do for a mailbox, as `assist_features` says.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Can {
    summarize: bool,
    spam: bool,
    labels: bool,
    events: bool,
}

impl Can {
    fn from_features(features: &Value) -> Self {
        Can {
            summarize: features["summarize"] == true,
            spam: features["spamCheck"] == true,
            labels: features["autoLabels"] == true,
            events: features["extractEvents"] == true,
        }
    }

    fn view(self) -> AssistCan {
        AssistCan { summarize: self.summarize, spam: self.spam, labels: self.labels, events: self.events }
    }
}

/// What to do once the consent question is answered with "Allow".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Then {
    Summarize(Kind),
    Check(checks::Check),
}

/// A finished summary, kept for the session so opening the mail again costs nothing.
#[derive(Debug, Clone)]
struct Done {
    text: String,
    by: String,
}

#[derive(Default)]
struct State {
    open: Option<OpenThread>,
    /// The kind on screen (running or finished).
    kind: Option<Kind>,
    /// The id the running summary can be stopped by.
    stream: Option<String>,
    done: HashMap<String, Done>,
    /// Summaries asked for: their card shows again when the conversation is opened again.
    shown: HashSet<String>,
    /// The destination the consent question waits for, and what to summarize on "Allow".
    consent: Option<(Destination, Then)>,
    /// Per mailbox what the assistant can do, as last asked (no flicker while asking again).
    can: HashMap<String, Can>,
    /// The check of a mail on screen and the answers kept for the session.
    checks: checks::Checks,
    /// The providers on the assistant's page and the form for one.
    providers: providers::Providers,
}

#[derive(Clone)]
pub struct Assist(Arc<Inner>);

struct Inner {
    engine: Engine,
    runtime: tokio::runtime::Handle,
    ui: Weak<AppWindow>,
    /// Counts summaries started; an answer for an older one is dropped.
    run: AtomicU64,
    /// The same for the checks of a mail.
    check_run: AtomicU64,
    state: Mutex<State>,
    /// Mailbox names, for the assistant's page.
    names: HashMap<String, String>,
}

/// What the card shows, built on the thread that has it and set in the window's.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Card {
    pub shown: bool,
    /// 0 working, 1 done, 2 error.
    pub state: i32,
    pub title: String,
    pub lead: String,
    pub points: Vec<String>,
    pub by: String,
    pub message: String,
}

impl Card {
    fn view(&self) -> SummaryView {
        SummaryView {
            shown: self.shown,
            state: self.state,
            title: self.title.clone().into(),
            lead: self.lead.clone().into(),
            points: ModelRc::new(VecModel::from(self.points.iter().map(SharedString::from).collect::<Vec<_>>())),
            by: self.by.clone().into(),
            message: self.message.clone().into(),
        }
    }

    /// A card with `text` split into its sentences and points.
    fn with_text(mut self, text: &str) -> Self {
        let parts = summary_parts(text);
        self.lead = parts.lead.join(" ");
        self.points = parts.points;
        self
    }
}

impl Assist {
    pub fn new(
        engine: Engine,
        runtime: tokio::runtime::Handle,
        ui: &AppWindow,
        names: HashMap<String, String>,
    ) -> Self {
        use slint::ComponentHandle;
        Assist(Arc::new(Inner {
            engine,
            runtime,
            ui: ui.as_weak(),
            run: AtomicU64::new(0),
            check_run: AtomicU64::new(0),
            state: Mutex::new(State::default()),
            names,
        }))
    }

    /// Wires the window's callbacks to this assistant.
    pub fn connect(&self, ui: &AppWindow) {
        let this = self.clone();
        ui.on_summary_stop(move || this.stop());
        let this = self.clone();
        ui.on_summary_again(move || {
            let kind = this.0.state.lock().unwrap().kind;
            if let Some(kind) = kind {
                this.summarize(kind);
            }
        });
        let this = self.clone();
        ui.on_summary_close(move || this.close());
        let this = self.clone();
        ui.on_consent_answered(move |allow| this.answer_consent(allow));
        let this = self.clone();
        ui.on_assist_page(move || this.load_page());
        self.connect_checks(ui);
        self.connect_providers(ui);
    }

    /// A conversation was opened in the reader: what the assistant can do for it, and its
    /// summary when one was asked for before.
    pub fn open(&self, ui: &AppWindow, thread: OpenThread) {
        self.cancel();
        self.close_check(ui);
        let card = {
            let mut state = self.0.state.lock().unwrap();
            state.open = Some(thread.clone());
            state.kind = None;
            ui.set_assist_can(state.can.get(&thread.account_id).copied().unwrap_or_default().view());
            // The conversation's summary first, then the one of its mail.
            [Kind::Thread, Kind::Mail].into_iter().find_map(|kind| {
                let key = thread.key(kind);
                let done = state.done.get(&key).filter(|_| state.shown.contains(&key))?.clone();
                state.kind = Some(kind);
                Some(
                    Card { shown: true, state: 1, title: thread.title(kind), by: done.by, ..Card::default() }
                        .with_text(&done.text),
                )
            })
        };
        ui.set_thread_count(thread.count as i32);
        ui.set_summary(card.unwrap_or_default().view());

        // Asked again every time: a provider may have been set up or taken away meanwhile.
        let (engine, weak, inner) = (self.0.engine.clone(), self.0.ui.clone(), Arc::downgrade(&self.0));
        self.0.runtime.spawn(async move {
            let can = match engine.assist_features(&thread.account_id).await {
                Ok(Some(features)) => Can::from_features(&features),
                _ => Can::default(),
            };
            let Some(inner) = inner.upgrade() else { return };
            let current = {
                let mut state = inner.state.lock().unwrap();
                state.can.insert(thread.account_id.clone(), can);
                state.open.as_ref() == Some(&thread)
            };
            if current {
                let _ = weak.upgrade_in_event_loop(move |ui| ui.set_assist_can(can.view()));
            }
        });
    }

    /// Nothing is open in the reader any more.
    pub fn close_thread(&self, ui: &AppWindow) {
        self.cancel();
        self.close_check(ui);
        self.0.state.lock().unwrap().open = None;
        ui.set_summary(Card::default().view());
    }

    /// Summarizes the open conversation or its newest mail; the card fills as the model writes.
    pub fn summarize(&self, kind: Kind) {
        self.cancel();
        let Some(thread) = self.0.state.lock().unwrap().open.clone() else { return };
        let run = self.0.run.fetch_add(1, Ordering::SeqCst) + 1;
        let stream = format!("native-summary-{run}");
        {
            let mut state = self.0.state.lock().unwrap();
            state.kind = Some(kind);
            state.stream = Some(stream.clone());
            state.shown.insert(thread.key(kind));
        }
        let working = Card { shown: true, state: 0, title: thread.title(kind), ..Card::default() };
        self.show(run, working.clone());

        let text = Arc::new(Mutex::new(String::new()));
        let sink: StreamSink = {
            let (text, this, working) = (text.clone(), self.clone(), working.clone());
            Arc::new(move |event| {
                if let StreamEvent::Delta { text: piece } = event {
                    let mut text = text.lock().unwrap();
                    text.push_str(&piece);
                    this.show(run, working.clone().with_text(&text));
                }
            })
        };
        let this = self.clone();
        self.0.runtime.spawn(async move {
            let answer = this.0.engine.assist_summarize(thread.request(kind), Some(&stream), Some(sink)).await;
            // Stopped, called off or replaced meanwhile: whatever came back is not shown.
            let ours = {
                let mut state = this.0.state.lock().unwrap();
                let ours = state.stream.as_deref() == Some(stream.as_str());
                if ours {
                    state.stream = None;
                }
                ours
            };
            if !ours || this.0.run.load(Ordering::SeqCst) != run {
                return;
            }
            match answer {
                Ok(answer) => {
                    let summary = answer["summary"].as_str().unwrap_or_default().trim().to_string();
                    let by = provider_label(&answer);
                    this.0
                        .state
                        .lock()
                        .unwrap()
                        .done
                        .insert(thread.key(kind), Done { text: summary.clone(), by: by.clone() });
                    this.show(run, Card { state: 1, by, ..working }.with_text(&summary));
                }
                Err(error) => {
                    let so_far = text.lock().unwrap().clone();
                    if let Some(destination) = error.assist.as_ref().and_then(|failure| failure.consent.clone()) {
                        this.0.state.lock().unwrap().consent = Some((destination.clone(), Then::Summarize(kind)));
                        this.ask_consent(&destination, "Zusammenfassungen");
                    }
                    let failed = Card { state: 2, message: error_text(&error), ..working }.with_text(&so_far);
                    this.show(run, failed);
                }
            }
        });
    }

    /// Stops the running summary; what came so far stays readable.
    fn stop(&self) {
        let running = self.0.state.lock().unwrap().stream.take();
        if let Some(stream) = running {
            self.0.run.fetch_add(1, Ordering::SeqCst);
            self.0.engine.assist_cancel(&stream);
            if let Some(ui) = self.0.ui.upgrade() {
                let mut summary = ui.get_summary();
                summary.state = 1;
                ui.set_summary(summary);
            }
        }
    }

    /// Hides the card; it stays hidden when the conversation is opened again.
    fn close(&self) {
        self.cancel();
        let mut state = self.0.state.lock().unwrap();
        if let (Some(thread), Some(kind)) = (state.open.clone(), state.kind.take()) {
            state.shown.remove(&thread.key(kind));
        }
        drop(state);
        if let Some(ui) = self.0.ui.upgrade() {
            ui.set_summary(Card::default().view());
        }
    }

    /// Calls the running summary off and drops whatever it still sends.
    fn cancel(&self) {
        self.0.run.fetch_add(1, Ordering::SeqCst);
        if let Some(stream) = self.0.state.lock().unwrap().stream.take() {
            self.0.engine.assist_cancel(&stream);
        }
    }

    /// Puts a card on screen if `run` is still the summary that is shown.
    fn show(&self, run: u64, card: Card) {
        let inner = Arc::downgrade(&self.0);
        let _ = self.0.ui.upgrade_in_event_loop(move |ui| {
            if inner.upgrade().is_some_and(|inner| inner.run.load(Ordering::SeqCst) == run) {
                ui.set_summary(card.view());
            }
        });
    }

    /// Asks before mail first goes to `destination` (App Review 5.1.2(i)), with the Tauri app's words.
    fn ask_consent(&self, destination: &Destination, purpose: &str) {
        let consent = consent_texts(destination, purpose);
        let _ = self.0.ui.upgrade_in_event_loop(move |ui| {
            ui.set_consent(ConsentView {
                title: consent.title.into(),
                intro: consent.intro.into(),
                sent: ModelRc::new(VecModel::from(
                    consent.sent.into_iter().map(SharedString::from).collect::<Vec<_>>(),
                )),
                purpose: consent.purpose.into(),
                terms: consent.terms.into(),
            });
            ui.invoke_ask_consent();
        });
    }

    /// "Allow" keeps the consent and asks again; "Not now" leaves the card's refusal.
    fn answer_consent(&self, allow: bool) {
        let Some((destination, then)) = self.0.state.lock().unwrap().consent.take() else { return };
        if !allow {
            return;
        }
        let this = self.clone();
        self.0.runtime.spawn(async move {
            let granted = this.0.engine.assist_grant_consent(&destination.destination, &destination.host).await;
            let ui = this.0.ui.clone();
            let _ = ui.upgrade_in_event_loop(move |ui| match (granted, then) {
                (Ok(()), Then::Summarize(kind)) => this.summarize(kind),
                (Ok(()), Then::Check(check)) => this.check(&ui, check),
                (Err(error), Then::Check(check)) => this.check_failed(check, &error),
                (Err(error), Then::Summarize(_)) => {
                    let run = this.0.run.load(Ordering::SeqCst);
                    let failed = Card { shown: true, state: 2, message: error_text(&error), ..Card::default() };
                    this.show(run, failed);
                }
            });
        });
    }

    /// The assistant's page: who answers for which feature in every scope, and the usage of the
    /// last 30 days. Read again each time the page opens.
    pub fn load_page(&self) {
        let this = self.clone();
        self.0.runtime.spawn(async move {
            let page = this.page().await;
            let weak = this.0.ui.clone();
            let _ = weak.upgrade_in_event_loop(move |ui| {
                let mut state = this.0.state.lock().unwrap();
                let providers = &mut state.providers;
                let scopes: Vec<AssistScopeView> = page
                    .scopes
                    .iter()
                    .map(|scope| AssistScopeView {
                        title: scope.title.clone().into(),
                        rows: ModelRc::new(VecModel::from(
                            scope
                                .rows
                                .iter()
                                .map(|(name, by)| AssistFeatureRow {
                                    on: by.is_some(),
                                    name: name.into(),
                                    by: by.clone().unwrap_or_else(|| "Aus".into()).into(),
                                })
                                .collect::<Vec<_>>(),
                        )),
                        providers: ModelRc::new(VecModel::from(
                            scope.providers.providers.iter().map(providers::provider_row).collect::<Vec<_>>(),
                        )),
                        offers: ModelRc::new(VecModel::from(
                            scope.providers.offers.iter().map(providers::offer_view).collect::<Vec<_>>(),
                        )),
                        no_add: scope.providers.no_add.clone().into(),
                        message: providers.messages.get(&scope.providers.id).cloned().unwrap_or_default().into(),
                    })
                    .collect();
                providers.scopes = page.scopes.into_iter().map(|scope| scope.providers).collect();
                drop(state);
                ui.set_assist_scopes(ModelRc::new(VecModel::from(scopes)));
                ui.set_assist_usage(page.usage.into());
                ui.set_assist_loaded(true);
            });
        });
    }

    async fn page(&self) -> Page {
        let engine = &self.0.engine;
        let mut page = Page::default();
        let Ok(Value::Array(scopes)) = engine.assist_scopes().await else { return page };
        let (mut requests, mut tokens) = (0u64, 0u64);
        for scope in scopes {
            let Some(id) = scope["id"].as_str() else { continue };
            let features = &scope["options"]["features"];
            // Every scope is listed, also one with nothing set up: its providers are added here.
            let effective = engine.assist_settings(id).await.map(|settings| settings["effective"].clone());
            let rows = FEATURES
                .iter()
                .map(|(feature, name)| {
                    let by = match &effective {
                        Ok(effective) if !effective[feature].is_null() => Some(provider_label(&effective[feature])),
                        _ if features[feature] == true => Some("An".to_string()),
                        _ => None,
                    };
                    (name.to_string(), by)
                })
                .collect();
            let list = match engine.assist_providers(id).await {
                Ok(Value::Array(list)) => list,
                _ => Vec::new(),
            };
            let device = scope["kind"] != "server";
            let own = list.iter().filter(|p| p["scope"] != "server").count();
            let offers = match engine.assist_local_models().await {
                Ok(Value::Array(found)) if device => found.into_iter().filter(|o| o["added"] != true).collect(),
                _ => Vec::new(),
            };
            let no_add = providers::no_add(&scope, own);
            page.scopes.push(ScopePage {
                title: self.scope_title(&scope),
                rows,
                providers: providers::ScopeProviders {
                    id: id.to_string(),
                    device,
                    providers: list,
                    // Offered only where a provider can still be added.
                    offers: if no_add.is_empty() { offers } else { Vec::new() },
                    no_add,
                },
            });
            if let Ok(usage) = engine.assist_usage(id, Some(30), None).await {
                for day in usage["days"].as_array().into_iter().flatten() {
                    requests += day["requests"].as_u64().unwrap_or(0);
                    tokens += ["inputTokens", "outputTokens", "reasoningTokens"]
                        .iter()
                        .map(|field| day[field].as_u64().unwrap_or(0))
                        .sum::<u64>();
                }
            }
        }
        page.usage = usage_text(requests, tokens);
        page
    }

    fn scope_title(&self, scope: &Value) -> String {
        let names: Vec<&str> = scope["accountIds"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(|id| self.0.names.get(id).map_or(id, String::as_str))
            .collect();
        if scope["kind"] == "server" {
            format!("UwUMail-Server von {}", names.join(", "))
        } else {
            format!("Auf diesem Gerät: {}", names.join(", "))
        }
    }
}

/// Per feature its name and who answers (`None`: off).
type FeatureRows = Vec<(String, Option<String>)>;

#[derive(Default)]
struct Page {
    scopes: Vec<ScopePage>,
    usage: String,
}

/// A scope on the page: its title, per feature who answers (`None`: off), and its providers.
struct ScopePage {
    title: String,
    rows: FeatureRows,
    providers: providers::ScopeProviders,
}

/// The features in the order the Tauri app's settings list them, with their names there.
const FEATURES: [(&str, &str); 5] = [
    ("compose", "Schreiben"),
    ("summarize", "Zusammenfassungen"),
    ("spamCheck", "Spam-Check"),
    ("extractEvents", "Termine"),
    ("autoLabels", "Labels"),
];

/// "Mistral (Server) · mistral-small-latest"
fn provider_label(answer: &Value) -> String {
    let name = answer["providerName"].as_str().unwrap_or_default();
    match answer["model"].as_str() {
        Some(model) if !model.is_empty() => format!("{name} · {model}"),
        _ => name.to_string(),
    }
}

/// `1234567` → `1.234.567`.
fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(digit);
    }
    out
}

fn usage_text(requests: u64, tokens: u64) -> String {
    match requests {
        0 => "In den letzten 30 Tagen hat der Assistent noch nichts gemacht.".into(),
        1 => format!("In den letzten 30 Tagen: 1 Anfrage, {} Tokens.", thousands(tokens)),
        n => format!("In den letzten 30 Tagen: {} Anfragen, {} Tokens.", thousands(n), thousands(tokens)),
    }
}

/// What went wrong, in the reader's words (the Tauri app's `assistErrorText`).
pub fn error_text(error: &Error) -> String {
    let failure = error.assist.as_deref();
    match error.assist_kind() {
        Some("assistUnavailable") => "Das kann der Assistent gerade nicht. Deine Administration hat es abgeschaltet, oder kein Modell darf dafür genutzt werden.".into(),
        Some("overQuota") => "Das Tageslimit für den Assistenten ist aufgebraucht. Es gilt wieder ab Mitternacht (UTC).".into(),
        Some("providerFailed") => match failure.and_then(|f| f.retry_after) {
            Some(seconds) => format!("Das Modell ist gerade ausgelastet. Versuch es in {seconds} Sekunden noch einmal."),
            None => "Das Modell hat keine brauchbare Antwort gegeben. Versuch es gleich noch einmal.".into(),
        },
        Some("notFound") => "Diese Mail gibt es nicht mehr.".into(),
        Some("forbidden") => "Der Assistent arbeitet nur mit deinen eigenen Mails.".into(),
        Some("consentRequired") => "Nichts wurde gesendet: Das Senden dieser Mail an den KI-Anbieter ist noch nicht erlaubt.".into(),
        Some("notForAi") => "Diese Mail oder eine in ihrer Unterhaltung ist als „Nicht für KI“ markiert. Der Assistent lässt sie in Ruhe.".into(),
        Some("invalidArguments" | "invalidProperties") => "Der Assistent hat die Anfrage nicht angenommen.".into(),
        _ => match error.code {
            ErrorCode::ConnectionFailed => "Der Mailserver oder der Anbieter ist nicht erreichbar. Prüf deine Verbindung und versuch es noch einmal.".into(),
            ErrorCode::AuthFailed => "Deine Sitzung ist abgelaufen. Melde dich neu an, um den Assistenten zu nutzen.".into(),
            _ => "Beim Assistenten ist etwas schiefgegangen.".into(),
        },
    }
}

/// The consent question's texts (the Tauri app's `AiConsentQuestion`); `purpose` names what the
/// mail is sent for ("Zusammenfassungen", "Spam-Check", …).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsentTexts {
    pub title: String,
    pub intro: String,
    pub sent: Vec<String>,
    pub purpose: String,
    pub terms: String,
}

pub fn consent_texts(destination: &Destination, purpose: &str) -> ConsentTexts {
    let (name, host) = (&destination.name, &destination.host);
    let server = destination.kind == SERVER_KIND;
    ConsentTexts {
        title: format!("Diese Mail an {name} senden?"),
        intro: if server {
            format!(
                "Dafür schickt der KI-Assistent personenbezogene Daten aus deiner Mail an den UwUMail-Server von {name} ({host}). Der Server gibt sie an den KI-Anbieter weiter, den seine Administration gewählt hat. Bisher wurde nichts gesendet."
            )
        } else {
            format!(
                "Dafür schickt der KI-Assistent personenbezogene Daten aus deiner Mail an {name} ({host}). Bisher wurde nichts gesendet."
            )
        },
        sent: vec![
            "Namen und Adressen von Absender und Empfängern".into(),
            "Der Betreff".into(),
            "Der Text der Mail".into(),
        ],
        purpose: format!("Nur dafür genutzt, worum du bittest: {purpose}."),
        terms: if server {
            "Für das Gesendete gelten die Datenschutzbedingungen dieses Servers und seines KI-Anbieters. Du kannst das jederzeit in den Einstellungen widerrufen.".into()
        } else {
            format!(
                "Für das Gesendete gelten die Datenschutzerklärung und die Bedingungen von {name}. Du kannst das jederzeit in den Einstellungen widerrufen."
            )
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_labels() {
        assert_eq!(thousands(0), "0");
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(1000), "1.000");
        assert_eq!(thousands(1234567), "1.234.567");
        assert_eq!(usage_text(1, 468), "In den letzten 30 Tagen: 1 Anfrage, 468 Tokens.");
        assert_eq!(usage_text(12, 3400), "In den letzten 30 Tagen: 12 Anfragen, 3.400 Tokens.");
        assert_eq!(provider_label(&json!({ "providerName": "Mistral", "model": "small" })), "Mistral · small");
        assert_eq!(provider_label(&json!({ "providerName": "Mistral", "model": null })), "Mistral");
    }

    #[test]
    fn errors_in_the_readers_words() {
        let consent = Destination {
            destination: "provider:p1".into(),
            kind: "openai".into(),
            name: "OpenAI".into(),
            host: "api.openai.com".into(),
        };
        assert!(error_text(&Error::consent_required(consent.clone())).starts_with("Nichts wurde gesendet"));
        assert!(error_text(&Error::connection("down")).contains("nicht erreichbar"));
        assert_eq!(error_text(&Error::invalid("?")), "Beim Assistenten ist etwas schiefgegangen.");
        let texts = consent_texts(&consent, "Spam-Check");
        assert_eq!(texts.purpose, "Nur dafür genutzt, worum du bittest: Spam-Check.");
        assert_eq!(texts.title, "Diese Mail an OpenAI senden?");
        assert!(texts.intro.contains("OpenAI (api.openai.com)"));
        let server = consent_texts(&Destination { kind: SERVER_KIND.into(), ..consent }, "Termine");
        assert!(server.intro.contains("UwUMail-Server"));
    }

    #[test]
    fn keys_requests_and_titles() {
        let thread = OpenThread { thread_id: "t1".into(), account_id: "demo".into(), mail_id: "7".into(), count: 3 };
        assert_eq!(thread.key(Kind::Thread), "thread:t1");
        assert_eq!(thread.key(Kind::Mail), "mail:7");
        assert_eq!(thread.request(Kind::Mail), json!({ "emailId": "7", "language": "de" }));
        assert_eq!(thread.title(Kind::Thread), "Zusammenfassung von 3 Mails");
        assert_eq!(Kind::from_index(0), Kind::Thread);
        assert_eq!(Kind::from_index(1), Kind::Mail);
        let card = Card::default().with_text("Kurz.\n- a\n- b");
        assert_eq!((card.lead.as_str(), card.points.len()), ("Kurz.", 2));
    }
}
