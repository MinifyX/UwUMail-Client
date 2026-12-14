//! The composer's templates (desktop: TemplatesMenu.tsx and lib/templates.ts): the menu's entries
//! and what each one does, and a template filled in for a draft. The templates themselves are
//! `SyncedSettings::templates` (they follow the account as `template:<id>`).
//!
//! Placeholders: `{firstName}` and `{name}` of the first recipient (the address's local part when
//! it has no name), `{date}` (today, `14. Dezember 2026`) and `{myName}` (the sender's name).
//! Anything else in braces stays as written.

use std::collections::BTreeMap;

use chrono::{Datelike, NaiveDate};
use slint::{ComponentHandle, ModelRc, VecModel};
use uwumail_core::model::Address;
use uwumail_core::settings_sync::MailTemplate;

use crate::{AppWindow, MenuEntry, Templates};

/// What an entry of the menu does.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// A heading: nothing.
    None,
    /// Put this template in at the cursor (see [`fill`]).
    Insert(MailTemplate),
    /// Keep what the person wrote, and the subject, as a new template.
    SaveDraft,
    /// Open the templates in the settings.
    Manage,
}

/// The menu's entries and their actions, in the same order: the templates by name, then
/// "Entwurf als Vorlage speichern" and "Vorlagen verwalten".
pub fn menu(templates: &BTreeMap<String, MailTemplate>) -> (Vec<MenuEntry>, Vec<Action>) {
    let mut list: Vec<&MailTemplate> = templates.values().collect();
    list.sort_by_key(|t| t.name.to_lowercase());
    let entry = |label: &str, heading: bool| MenuEntry { label: label.into(), heading, ..Default::default() };
    let mut entries = vec![entry(if list.is_empty() { "Noch keine Vorlagen" } else { "Vorlagen" }, true)];
    let mut actions = vec![Action::None];
    for template in list {
        entries.push(entry(&template.name, false));
        actions.push(Action::Insert(template.clone()));
    }
    entries.push(entry("Entwurf als Vorlage speichern", false));
    actions.push(Action::SaveDraft);
    entries.push(entry("Vorlagen verwalten", false));
    actions.push(Action::Manage);
    (entries, actions)
}

/// Shows `templates` in the menu; `chosen` gets the action of the entry picked.
pub fn attach(ui: &AppWindow, templates: &BTreeMap<String, MailTemplate>, chosen: impl Fn(Action) + 'static) {
    let (entries, actions) = menu(templates);
    let data = ui.global::<Templates>();
    data.set_entries(ModelRc::new(VecModel::from(entries)));
    data.on_activated(move |index| {
        if let Some(action) = usize::try_from(index).ok().and_then(|i| actions.get(i)) {
            chosen(action.clone());
        }
    });
}

/// The placeholders' values for a draft.
pub struct Values {
    pub first_name: String,
    pub name: String,
    pub date: String,
    pub my_name: String,
}

impl Values {
    pub fn new(to: &[Address], my_name: &str, today: NaiveDate) -> Values {
        let name = to
            .first()
            .map(|first| match first.name.as_deref().map(str::trim) {
                Some(name) if !name.is_empty() => name.to_string(),
                _ => first.email.split('@').next().unwrap_or_default().to_string(),
            })
            .unwrap_or_default();
        Values {
            first_name: name.split_whitespace().next().unwrap_or_default().to_string(),
            name,
            date: format!("{}. {} {}", today.day(), crate::mail::MONTHS[today.month0() as usize], today.year()),
            my_name: my_name.trim().to_string(),
        }
    }

    /// `text` with each placeholder replaced once, in one pass: a value is never read again.
    fn fill(&self, text: &str, value: impl Fn(&str) -> String) -> String {
        let keys = [
            ("{firstName}", &self.first_name),
            ("{name}", &self.name),
            ("{date}", &self.date),
            ("{myName}", &self.my_name),
        ];
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(at) = rest.find('{') {
            out.push_str(&rest[..at]);
            rest = &rest[at..];
            match keys.iter().find(|(key, _)| rest.starts_with(key)) {
                Some((key, v)) => {
                    out.push_str(&value(v));
                    rest = &rest[key.len()..];
                }
                None => {
                    out.push('{');
                    rest = &rest[1..];
                }
            }
        }
        out.push_str(rest);
        out
    }
}

/// A template filled in: its subject (only for a draft without one) and its HTML, cleaned like
/// a signature, since it may come from another device.
pub struct Filled {
    pub subject: Option<String>,
    pub html: String,
}

pub fn fill(template: &MailTemplate, values: &Values, draft_subject: &str) -> Filled {
    let subject = (draft_subject.trim().is_empty() && !template.subject.trim().is_empty())
        .then(|| values.fill(&template.subject, str::to_string));
    let html = uwumail_core::mime::sanitize_html(&values.fill(&template.html, escape));
    Filled { subject, html }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn template(name: &str) -> MailTemplate {
        MailTemplate { name: name.into(), subject: "Hallo {firstName}".into(), html: "<p>Hi {name}, {date}</p>".into() }
    }

    #[test]
    fn menu_lists_templates_by_name_then_the_actions() {
        let templates =
            BTreeMap::from([("b".to_string(), template("zahlung")), ("a".to_string(), template("Angebot"))]);
        let (entries, actions) = menu(&templates);
        let labels: Vec<String> = entries.iter().map(|e| e.label.to_string()).collect();
        assert_eq!(labels, ["Vorlagen", "Angebot", "zahlung", "Entwurf als Vorlage speichern", "Vorlagen verwalten"]);
        assert!(entries[0].heading);
        assert_eq!(actions[1], Action::Insert(template("Angebot")));
        assert_eq!(actions[4], Action::Manage);
        assert_eq!(menu(&BTreeMap::new()).0[0].label, "Noch keine Vorlagen");
    }

    #[test]
    fn fill_puts_values_in_as_text() {
        let to = [Address { name: Some("<b>Mia</b> Lange".into()), email: "mia@example.com".into() }];
        let values = Values::new(&to, " Ich ", NaiveDate::from_ymd_opt(2026, 12, 14).unwrap());
        let filled = fill(&template("x"), &values, "");
        assert_eq!(filled.subject.as_deref(), Some("Hallo <b>Mia</b>"));
        assert_eq!(filled.html, "<p>Hi &lt;b&gt;Mia&lt;/b&gt; Lange, 14. Dezember 2026</p>");
        assert_eq!(fill(&template("x"), &values, "Schon da").subject, None);

        let tricky = Values { name: "{date}".into(), ..Values::new(&to, "", NaiveDate::MIN) };
        assert_eq!(tricky.fill("{name} {x}", str::to_string), "{date} {x}");

        let nameless = Values::new(&[Address { name: None, email: "jan.k@example.org".into() }], "", NaiveDate::MIN);
        assert_eq!(nameless.name, "jan.k");
    }
}
