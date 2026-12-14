//! The AI providers on the assistant's page (the Tauri app's `ProviderSettings`): per scope the
//! ones its server offers and the person's own, which can be added, changed, tested and removed,
//! and Ollama or LM Studio found on this computer to add with one click. The engine checks every
//! input (`assist_create_provider`, `assist_update_provider`); this module only shapes the form
//! and says what came of it. Signing in with ChatGPT isn't offered here (it needs the browser).

use serde_json::{Map, Value, json};
use slint::{ModelRc, SharedString, VecModel};
use uwumail_core::Error;

use super::{Assist, error_text};
use crate::{AppWindow, LocalOffer, MenuEntry, ProviderEditorView, ProviderRow};

/// A kind of provider as the form shows it (the Tauri app's `ASSIST_KINDS`, without ChatGPT).
struct ProviderKind {
    kind: &'static str,
    label: &'static str,
    key: Key,
    /// Reached at an address the person gives.
    url: bool,
    url_example: &'static str,
    model: &'static str,
    fast_model: &'static str,
    key_url: &'static str,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Key {
    Required,
    Optional,
    None,
}

const KINDS: [ProviderKind; 7] = [
    ProviderKind {
        kind: "openai",
        label: "OpenAI",
        key: Key::Required,
        url: false,
        url_example: "",
        model: "gpt-5-mini",
        fast_model: "gpt-5-nano",
        key_url: "https://platform.openai.com/api-keys",
    },
    ProviderKind {
        kind: "anthropic",
        label: "Anthropic Claude",
        key: Key::Required,
        url: false,
        url_example: "",
        model: "claude-opus-5",
        fast_model: "claude-haiku-4-5",
        key_url: "https://console.anthropic.com/settings/keys",
    },
    ProviderKind {
        kind: "gemini",
        label: "Google Gemini",
        key: Key::Required,
        url: false,
        url_example: "",
        model: "gemini-2.5-flash",
        fast_model: "gemini-2.5-flash-lite",
        key_url: "https://aistudio.google.com/apikey",
    },
    ProviderKind {
        kind: "mistral",
        label: "Mistral",
        key: Key::Required,
        url: false,
        url_example: "",
        model: "mistral-medium-latest",
        fast_model: "mistral-small-latest",
        key_url: "https://console.mistral.ai/api-keys",
    },
    ProviderKind {
        kind: "openrouter",
        label: "OpenRouter",
        key: Key::Required,
        url: false,
        url_example: "",
        model: "openai/gpt-5-mini",
        fast_model: "google/gemini-2.5-flash-lite",
        key_url: "https://openrouter.ai/settings/keys",
    },
    ProviderKind {
        kind: "ollama",
        label: "Ollama",
        key: Key::None,
        url: true,
        url_example: "http://192.0.2.10:11434",
        model: "",
        fast_model: "",
        key_url: "",
    },
    ProviderKind {
        kind: "openaiCompatible",
        label: "OpenAI-kompatibel",
        key: Key::Optional,
        url: true,
        url_example: "https://llm.example.com/v1",
        model: "",
        fast_model: "",
        key_url: "",
    },
];

fn kind_index(kind: &str) -> usize {
    KINDS.iter().position(|k| k.kind == kind).unwrap_or(KINDS.len() - 1)
}

/// One scope on the page as the engine last said: its providers and offers.
#[derive(Default, Clone)]
pub(super) struct ScopeProviders {
    pub id: String,
    pub device: bool,
    pub providers: Vec<Value>,
    pub offers: Vec<Value>,
    /// "" when own providers may be added, else why not.
    pub no_add: String,
}

#[derive(Default)]
pub(super) struct Providers {
    pub scopes: Vec<ScopeProviders>,
    /// Per scope id what the last change or test came to.
    pub messages: std::collections::HashMap<String, String>,
    editor: Option<Editor>,
    serial: i32,
    pub busy: bool,
}

#[derive(Clone)]
struct Editor {
    scope: usize,
    /// The provider changed; `None` for a new one.
    provider: Option<Value>,
    kind: usize,
    name: String,
    url: String,
    model: String,
    fast_model: String,
    error: String,
}

impl Editor {
    fn new(scope: usize, kind: usize, name: String) -> Self {
        Editor {
            scope,
            provider: None,
            kind,
            name,
            url: String::new(),
            model: String::new(),
            fast_model: String::new(),
            error: String::new(),
        }
    }
}

/// What a scope allows: `None` when own providers may be added, else why not.
pub(super) fn no_add(scope: &Value, own: usize) -> String {
    let options = &scope["options"];
    if options["mayAddProviders"] == false {
        return "Eigene Anbieter erlaubt dieser Server nicht. Es gelten die Anbieter seiner Administration.".into();
    }
    match options["maxProviders"].as_u64() {
        Some(max) if own as u64 >= max => format!("Mehr als {max} eigene Anbieter gehen hier nicht."),
        _ => String::new(),
    }
}

/// A provider as its row on the page.
pub(super) fn provider_row(provider: &Value) -> ProviderRow {
    let text = |field: &str| provider[field].as_str().unwrap_or_default().to_string();
    let server = provider["scope"] == "server";
    let kind = KINDS.iter().find(|k| k.kind == provider["kind"]);
    let (model, fast) = (text("model"), text("fastModel"));
    let models = match (model.as_str(), fast.as_str()) {
        ("", "") => String::new(),
        (m, f) if f.is_empty() || f == m => format!("Modell {}", if m.is_empty() { f } else { m }),
        (m, f) => format!("Schreiben: {} · sonst: {f}", if m.is_empty() { "—" } else { m }),
    };
    let status = if server {
        let quota = &provider["quota"];
        let limits: Vec<String> = [
            quota["requestsPerDay"].as_u64().map(|n| match n {
                1 => "1 Anfrage am Tag".to_string(),
                n => format!("{} Anfragen am Tag", super::thousands(n)),
            }),
            quota["tokensPerDay"].as_u64().map(|n| format!("{} Tokens am Tag", super::thousands(n))),
        ]
        .into_iter()
        .flatten()
        .collect();
        if limits.is_empty() { "Ohne Tageslimit".into() } else { limits.join(" · ") }
    } else if provider["connected"] == true {
        "Bereit".into()
    } else {
        "Es fehlt noch der Schlüssel".into()
    };
    let key = match kind.map(|k| k.key) {
        _ if server => String::new(),
        Some(Key::None) => String::new(),
        _ if provider["hasKey"] == true => {
            format!("Schlüssel {} gespeichert", provider["keyHint"].as_str().unwrap_or("…"))
        }
        _ => "Kein Schlüssel".into(),
    };
    ProviderRow {
        id: text("id").into(),
        name: text("name").into(),
        kind: if server { "Server".into() } else { kind.map_or_else(|| text("kind"), |k| k.label.into()).into() },
        server,
        models: models.into(),
        status: status.into(),
        ready: server || provider["connected"] == true,
        key: key.into(),
        url: text("baseUrl").into(),
    }
}

pub(super) fn offer_view(offer: &Value) -> LocalOffer {
    let models: Vec<MenuEntry> = offer["models"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| m["id"].as_str())
        .map(|id| MenuEntry { label: id.into(), ..MenuEntry::default() })
        .collect();
    LocalOffer {
        name: offer["name"].as_str().unwrap_or_default().into(),
        url: offer["baseUrl"].as_str().unwrap_or_default().into(),
        models: ModelRc::new(VecModel::from(models)),
    }
}

/// The engine's "no" for a provider, in the reader's words.
fn provider_error(error: &Error) -> String {
    let failure = error.assist.as_deref();
    match error.assist_kind() {
        Some("invalidProperties") => {
            let fields: Vec<&str> = failure
                .map(|f| f.properties.as_slice())
                .unwrap_or_default()
                .iter()
                .map(|field| match field.as_str() {
                    "name" => "Name",
                    "kind" => "Art",
                    "baseUrl" => "Adresse",
                    "apiKey" => "API-Schlüssel",
                    "model" => "Modell zum Schreiben",
                    "fastModel" => "Schnelles Modell",
                    _ => "Angaben",
                })
                .collect();
            if fields.is_empty() {
                "Das nimmt der Anbieter so nicht an. Prüf die Angaben.".into()
            } else {
                format!("Bitte prüf: {}.", fields.join(", "))
            }
        }
        Some("overQuota") => "Mehr eigene Anbieter gehen hier nicht.".into(),
        _ => error_text(error),
    }
}

/// What the form asks before it goes to the engine; `None` when it may go.
fn form_problem(kind: &ProviderKind, name: &str, url: &str, key: &str, keeps_key: bool) -> Option<&'static str> {
    if name.trim().is_empty() {
        return Some("Gib dem Anbieter einen Namen.");
    }
    if kind.url && url.trim().is_empty() {
        return Some("Gib die Adresse an, unter der das Modell läuft.");
    }
    if kind.key == Key::Required && key.trim().is_empty() && !keeps_key {
        return Some("Ohne API-Schlüssel geht es bei diesem Anbieter nicht.");
    }
    None
}

/// A new provider as the engine creates it.
fn create_input(kind: &ProviderKind, name: &str, url: &str, key: &str, model: &str, fast: &str) -> Value {
    let mut input = Map::new();
    input.insert("name".into(), json!(name.trim()));
    input.insert("kind".into(), json!(kind.kind));
    if kind.url {
        input.insert("baseUrl".into(), json!(url.trim()));
    }
    if kind.key != Key::None && !key.trim().is_empty() {
        input.insert("apiKey".into(), json!(key.trim()));
    }
    for (field, value) in [("model", model), ("fastModel", fast)] {
        if !value.trim().is_empty() {
            input.insert(field.into(), json!(value.trim()));
        }
    }
    Value::Object(input)
}

/// Only what changed; a key only when one was typed, `""` when it is to go.
fn update_input(provider: &Value, form: [&str; 5], remove_key: bool) -> Value {
    let [name, url, key, model, fast] = form.map(str::trim);
    let kind = &KINDS[kind_index(provider["kind"].as_str().unwrap_or_default())];
    let stored = |field: &str| provider[field].as_str().unwrap_or_default().to_string();
    let mut patch = Map::new();
    if name != stored("name") {
        patch.insert("name".into(), json!(name));
    }
    if kind.url && url != stored("baseUrl") {
        patch.insert("baseUrl".into(), json!(url));
    }
    if kind.key != Key::None {
        if !key.is_empty() {
            patch.insert("apiKey".into(), json!(key));
        } else if remove_key && provider["hasKey"] == true {
            patch.insert("apiKey".into(), json!(""));
        }
    }
    for (field, value) in [("model", model), ("fastModel", fast)] {
        if value != stored(field) {
            patch.insert(field.into(), if value.is_empty() { Value::Null } else { json!(value) });
        }
    }
    Value::Object(patch)
}

impl Assist {
    pub(super) fn connect_providers(&self, ui: &AppWindow) {
        let this = self.clone();
        ui.on_provider_add(move |scope| this.open_editor(scope as usize, None));
        let this = self.clone();
        ui.on_provider_edit(move |scope, row| this.open_editor(scope as usize, Some(row as usize)));
        let this = self.clone();
        ui.on_provider_kind(move |kind, name| this.pick_kind(kind as usize, name.as_str()));
        let this = self.clone();
        ui.on_provider_cancel(move || {
            this.0.state.lock().unwrap().providers.editor = None;
            this.render_editor();
        });
        let this = self.clone();
        ui.on_provider_save(move |name, url, key, model, fast, remove| {
            this.save_provider([name.as_str(), url.as_str(), key.as_str(), model.as_str(), fast.as_str()], remove)
        });
        let this = self.clone();
        ui.on_provider_delete(move |scope, row| this.delete_provider(scope as usize, row as usize));
        let this = self.clone();
        ui.on_provider_test(move |scope, row| this.test_provider(scope as usize, row as usize));
        let this = self.clone();
        ui.on_offer_add(move |scope, offer, model| this.add_offer(scope as usize, offer as usize, model as usize));
        let this = self.clone();
        ui.on_provider_key_link(move || {
            let kind = this.0.state.lock().unwrap().providers.editor.as_ref().map(|e| e.kind);
            if let Some(kind) = kind.map(|k| &KINDS[k]).filter(|k| !k.key_url.is_empty())
                && let Err(err) = crate::open_externally(kind.key_url)
            {
                crate::body::log(&format!("no browser: {err}"));
            }
        });
    }

    fn open_editor(&self, scope: usize, row: Option<usize>) {
        {
            let mut state = self.0.state.lock().unwrap();
            let providers = &mut state.providers;
            let Some(data) = providers.scopes.get(scope) else { return };
            let editor = match row.and_then(|row| data.providers.get(row)) {
                Some(provider) => {
                    let text = |field: &str| provider[field].as_str().unwrap_or_default().to_string();
                    Editor {
                        scope,
                        kind: kind_index(&text("kind")),
                        name: text("name"),
                        url: text("baseUrl"),
                        model: text("model"),
                        fast_model: text("fastModel"),
                        error: String::new(),
                        provider: Some(provider.clone()),
                    }
                }
                None if row.is_some() => return,
                None => Editor::new(scope, 0, KINDS[0].label.into()),
            };
            providers.editor = Some(editor);
            providers.serial += 1;
        }
        self.render_editor();
    }

    /// Another kind for a new provider: the form starts over, a name the person typed stays.
    fn pick_kind(&self, kind: usize, name: &str) {
        {
            let mut state = self.0.state.lock().unwrap();
            let providers = &mut state.providers;
            let Some(editor) = providers.editor.as_mut().filter(|_| kind < KINDS.len()) else { return };
            let before = KINDS[editor.kind].label;
            let name =
                if name.trim().is_empty() || name == before { KINDS[kind].label.to_string() } else { name.into() };
            *editor = Editor::new(editor.scope, kind, name);
            providers.serial += 1;
        }
        self.render_editor();
    }

    fn save_provider(&self, form: [&str; 5], remove_key: bool) {
        let (scope_id, provider, input, name) = {
            let mut state = self.0.state.lock().unwrap();
            let providers = &mut state.providers;
            if providers.busy {
                return;
            }
            let Some(editor) = providers.editor.as_mut() else { return };
            let kind = &KINDS[editor.kind];
            let keeps_key = editor.provider.as_ref().is_some_and(|p| p["hasKey"] == true) && !remove_key;
            if let Some(problem) = form_problem(kind, form[0], form[1], form[2], keeps_key) {
                editor.error = problem.into();
                drop(state);
                return self.render_editor();
            }
            let input = match &editor.provider {
                Some(provider) => update_input(provider, form, remove_key),
                None => create_input(kind, form[0], form[1], form[2], form[3], form[4]),
            };
            editor.error.clear();
            let scope = editor.scope;
            let provider = editor.provider.as_ref().and_then(|p| p["id"].as_str()).map(str::to_string);
            let Some(data) = providers.scopes.get(scope) else { return };
            providers.busy = true;
            (data.id.clone(), provider, input, form[0].trim().to_string())
        };
        self.render_editor();
        let this = self.clone();
        self.0.runtime.spawn(async move {
            let engine = &this.0.engine;
            let result = match &provider {
                Some(id) => engine.assist_update_provider(&scope_id, id, input).await,
                None => engine.assist_create_provider(&scope_id, input).await.map(|_| ()),
            };
            {
                let mut state = this.0.state.lock().unwrap();
                let providers = &mut state.providers;
                providers.busy = false;
                match result {
                    Ok(()) => {
                        providers.editor = None;
                        let said = if provider.is_some() {
                            format!("„{name}“ gespeichert.")
                        } else {
                            format!("„{name}“ hinzugefügt.")
                        };
                        providers.messages.insert(scope_id, said);
                    }
                    Err(error) => {
                        if let Some(editor) = providers.editor.as_mut() {
                            editor.error = provider_error(&error);
                        }
                    }
                }
            }
            this.render_editor_later();
            this.load_page();
        });
    }

    fn delete_provider(&self, scope: usize, row: usize) {
        let Some((scope_id, id, name)) = self.provider_at(scope, row) else { return };
        let this = self.clone();
        self.0.runtime.spawn(async move {
            let said = match this.0.engine.assist_delete_provider(&scope_id, &id).await {
                Ok(()) => format!("„{name}“ entfernt."),
                Err(error) => provider_error(&error),
            };
            this.finish_provider(scope_id, said);
        });
    }

    fn test_provider(&self, scope: usize, row: usize) {
        let Some((scope_id, id, name)) = self.provider_at(scope, row) else { return };
        let this = self.clone();
        self.0.runtime.spawn(async move {
            let said = match this.0.engine.assist_models(&scope_id, &id).await {
                Ok(models) => match models["models"].as_array().map_or(0, Vec::len) {
                    0 => format!("„{name}“ antwortet, nennt aber keine Modelle."),
                    1 => format!("„{name}“ antwortet und bietet 1 Modell an."),
                    n => format!("„{name}“ antwortet und bietet {n} Modelle an."),
                },
                Err(error) => format!("„{name}“ antwortet nicht: {}", provider_error(&error)),
            };
            this.finish_provider(scope_id, said);
        });
    }

    fn add_offer(&self, scope: usize, offer: usize, model: usize) {
        let (scope_id, input, name) = {
            let mut state = self.0.state.lock().unwrap();
            let providers = &mut state.providers;
            let Some(offer) = providers.scopes.get(scope).and_then(|s| s.offers.get(offer)).cloned() else { return };
            if std::mem::replace(&mut providers.busy, true) {
                return;
            }
            let name = offer["name"].as_str().unwrap_or_default().to_string();
            let mut input = json!({ "name": name, "kind": offer["kind"], "baseUrl": offer["baseUrl"] });
            if let Some(model) = offer["models"].get(model).and_then(|m| m["id"].as_str()) {
                input["model"] = json!(model);
                input["fastModel"] = json!(model);
            }
            (providers.scopes[scope].id.clone(), input, name)
        };
        self.render_editor();
        let this = self.clone();
        self.0.runtime.spawn(async move {
            let said = match this.0.engine.assist_create_provider(&scope_id, input).await {
                Ok(_) => format!("„{name}“ hinzugefügt."),
                Err(error) => provider_error(&error),
            };
            this.finish_provider(scope_id, said);
        });
    }

    /// The scope's id, and the id and name of one of its providers, when nothing else runs.
    fn provider_at(&self, scope: usize, row: usize) -> Option<(String, String, String)> {
        let found = {
            let mut state = self.0.state.lock().unwrap();
            let providers = &mut state.providers;
            let data = providers.scopes.get(scope)?;
            let provider = data.providers.get(row)?;
            let found = (
                data.id.clone(),
                provider["id"].as_str()?.to_string(),
                provider["name"].as_str().unwrap_or_default().to_string(),
            );
            if std::mem::replace(&mut providers.busy, true) {
                return None;
            }
            found
        };
        self.render_editor();
        Some(found)
    }

    fn finish_provider(&self, scope_id: String, said: String) {
        {
            let mut state = self.0.state.lock().unwrap();
            state.providers.busy = false;
            state.providers.messages.insert(scope_id, said);
        }
        self.render_editor_later();
        self.load_page();
    }

    fn render_editor_later(&self) {
        let this = self.clone();
        let _ = self.0.ui.upgrade_in_event_loop(move |_| this.render_editor());
    }

    /// The form and "busy" as the state has them (on the window's thread).
    fn render_editor(&self) {
        let Some(ui) = self.0.ui.upgrade() else { return };
        let state = self.0.state.lock().unwrap();
        let providers = &state.providers;
        ui.set_providers_busy(providers.busy);
        let Some(editor) = &providers.editor else {
            ui.set_provider_editor(ProviderEditorView::default());
            return;
        };
        let kind = &KINDS[editor.kind];
        let device = providers.scopes.get(editor.scope).is_some_and(|s| s.device);
        let stored = editor.provider.as_ref();
        let has_key = stored.is_some_and(|p| p["hasKey"] == true);
        let kinds: Vec<MenuEntry> =
            KINDS.iter().map(|k| MenuEntry { label: k.label.into(), ..MenuEntry::default() }).collect();
        ui.set_provider_editor(ProviderEditorView {
            open: true,
            scope: editor.scope as i32,
            id: stored.and_then(|p| p["id"].as_str()).unwrap_or_default().into(),
            serial: providers.serial,
            title: match stored {
                Some(p) => format!("„{}“ ändern", p["name"].as_str().unwrap_or_default()).into(),
                None => "Anbieter hinzufügen".into(),
            },
            new: stored.is_none(),
            kinds: ModelRc::new(VecModel::from(kinds)),
            kind: editor.kind as i32,
            name: editor.name.clone().into(),
            url: editor.url.clone().into(),
            model: editor.model.clone().into(),
            fast_model: editor.fast_model.clone().into(),
            needs_url: kind.url,
            url_example: kind.url_example.into(),
            url_hint: if device {
                "Auch eine Adresse im eigenen Netz, etwa ein Rechner mit Ollama.".into()
            } else {
                "Der Server muss die Adresse erreichen können.".into()
            },
            key_mode: match kind.key {
                Key::Required => 0,
                Key::Optional => 1,
                Key::None => 2,
            },
            key_hint: match stored {
                Some(p) if has_key => format!(
                    "Leer lassen, um den gespeicherten Schlüssel {} zu behalten.",
                    p["keyHint"].as_str().unwrap_or("…")
                )
                .into(),
                _ if device => "Bleibt verschlüsselt auf diesem Gerät.".into(),
                _ => "Bleibt verschlüsselt auf deinem UwUMail-Server.".into(),
            },
            key_link: if kind.key_url.is_empty() {
                SharedString::new()
            } else {
                format!("Schlüssel bei {} holen", kind.label).into()
            },
            can_remove_key: has_key && kind.key == Key::Optional,
            model_example: if kind.model.is_empty() { "Name des Modells".into() } else { kind.model.into() },
            fast_example: if kind.fast_model.is_empty() { "Name des Modells".into() } else { kind.fast_model.into() },
            note: if kind.kind == "anthropic" {
                "Claude kann keine Bilder aus Mails lesen, und Termine findet es nur im Text.".into()
            } else {
                SharedString::new()
            },
            error: editor.error.clone().into(),
            busy: providers.busy,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_say_what_a_provider_needs() {
        let own = json!({ "id": "p1", "name": "Mein OpenAI", "kind": "openai", "scope": "personal",
            "model": "gpt-5-mini", "fastModel": "gpt-5-nano", "connected": false, "hasKey": false });
        let row = provider_row(&own);
        assert_eq!(row.kind, "OpenAI");
        assert_eq!(row.models, "Schreiben: gpt-5-mini · sonst: gpt-5-nano");
        assert_eq!(row.status, "Es fehlt noch der Schlüssel");
        assert_eq!(row.key, "Kein Schlüssel");
        let server = json!({ "id": "s", "name": "Mistral", "kind": "mistral", "scope": "server",
            "model": "mistral-small-latest", "quota": { "requestsPerDay": 1000 } });
        let row = provider_row(&server);
        assert_eq!((row.kind.as_str(), row.status.as_str(), row.key.as_str()), ("Server", "1.000 Anfragen am Tag", ""));
        assert_eq!(row.models, "Modell mistral-small-latest");
    }

    #[test]
    fn the_form_sends_only_what_it_should() {
        let openai = &KINDS[0];
        assert_eq!(form_problem(openai, " ", "", "", false), Some("Gib dem Anbieter einen Namen."));
        assert!(form_problem(openai, "OpenAI", "", "", false).is_some());
        assert_eq!(form_problem(openai, "OpenAI", "", "", true), None);
        let ollama = &KINDS[kind_index("ollama")];
        assert!(form_problem(ollama, "Ollama", "", "", false).is_some());
        assert_eq!(
            create_input(ollama, " Ollama ", "http://127.0.0.1:11434", "egal", "llama3", ""),
            json!({ "name": "Ollama", "kind": "ollama", "baseUrl": "http://127.0.0.1:11434", "model": "llama3" })
        );
        let stored = json!({ "id": "p", "name": "Eigen", "kind": "openaiCompatible", "baseUrl": "https://a.example/v1",
            "model": "m", "fastModel": null, "hasKey": true });
        assert_eq!(update_input(&stored, ["Eigen", "https://a.example/v1", "", "m", ""], false), json!({}));
        assert_eq!(
            update_input(&stored, ["Neu", "https://a.example/v1", "", "", "f"], true),
            json!({ "name": "Neu", "apiKey": "", "model": null, "fastModel": "f" })
        );
    }
}
