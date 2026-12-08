//! Approvals of AI assistants on a UwUMail server (`urn:uwumail:jmap:mcp`, UwUMail-Server
//! docs/jmap-mcp.md): an assistant connected over MCP asks before it sends a mail, deletes mail,
//! sets the vacation reply, answers an invitation or deletes notes of contacts, and waits for the
//! person's yes or no (`McpApproval/get`, `McpApproval/set`).
//!
//! Everything the server says is read field by field with bounds. The texts in `details` were
//! written by others (subjects, mail text) or by the assistant: the page shows them as plain text,
//! never as HTML, and the one-line ones lose control, direction and invisible characters here.

use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::error::{Error, Result};
use crate::jmap::{self, Client};
use crate::notify::notification_text;

/// What an assistant may ask for.
pub const KINDS: &[&str] =
    &["send", "delete", "emptyTrash", "vacation", "vacationOff", "invite", "respond", "cancel", "prmDelete"];
/// What became of it.
pub const STATUSES: &[&str] = &["pending", "approved", "declined", "expired", "changed", "failed"];

/// The longest one-line text kept (names, subjects, titles).
const MAX_LINE: usize = 500;
/// The longest address kept.
const MAX_EMAIL: usize = 320;
/// The longest id kept (RFC 8620: 255).
const MAX_ID: usize = 255;
/// The longest mail text or note kept: the whole text, as the server sends it, up to this.
const MAX_TEXT: usize = 1_000_000;
/// Recipients, attendees, attachments and listed mails or entries kept per list.
const MAX_LIST: usize = 500;
/// Approvals kept from one answer: the pending ones and those of the last 7 days.
const MAX_APPROVALS: usize = 500;
/// Changes of an event kept, and the longest old or new value of one (JSON for non-texts).
const MAX_CHANGES: usize = 200;
const MAX_CHANGE_VALUE: usize = 100_000;

/// A person in an approval: a sender, a recipient or an attendee. `known` says whether the person
/// is in the contacts or was written to before (recipients and attendees).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Person {
    pub name: Option<String>,
    pub email: String,
    pub known: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Attachment {
    pub name: String,
    #[serde(rename = "type")]
    pub media_type: String,
    pub size: u64,
}

/// A mail that would be deleted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ListedEmail {
    pub id: String,
    pub from: Option<Person>,
    pub subject: String,
    pub received_at: Option<String>,
}

/// A note, relationship or plan of a contact that would be deleted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrmEntry {
    pub id: String,
    pub kind: String,
    pub contact_name: String,
    pub title: String,
    pub text: String,
}

/// One property of an event that a change sets (`details.changes` of an `invite`): its old and new
/// value as plain text, a JSON text for anything but a string, `None` for none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EventChange {
    pub property: String,
    pub old: Option<String>,
    pub new: Option<String>,
}

/// Exactly what will happen, by `kind` (only the fields of that kind are filled).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Details {
    // send
    pub email_id: Option<String>,
    pub from: Option<Person>,
    /// `self`, `shared`, `alias` or `masked`.
    pub send_as: Option<String>,
    pub to: Vec<Person>,
    pub cc: Vec<Person>,
    pub bcc: Vec<Person>,
    /// The mail's subject, or the vacation reply's.
    pub subject: Option<String>,
    /// The whole text of the mail, not a preview.
    pub text: Option<String>,
    /// The text was longer than the app keeps (`MAX_TEXT`) and is cut.
    pub text_cut: bool,
    pub attachments: Vec<Attachment>,
    // delete, emptyTrash
    pub emails: Vec<ListedEmail>,
    /// How many mails emptying the trash deletes.
    pub count: Option<u64>,
    /// A list (recipients, attendees, attachments, mails, entries) held more than the app keeps,
    /// or entries it couldn't read: it shows less than would happen, so only *Reject* is offered.
    pub lists_cut: bool,
    // vacation, vacationOff (the reply as it is now)
    pub is_enabled: Option<bool>,
    pub from_date: Option<String>,
    pub to_date: Option<String>,
    pub text_body: Option<String>,
    // invite, respond, cancel
    pub title: Option<String>,
    pub start: Option<String>,
    pub duration: Option<String>,
    pub attendees: Vec<Person>,
    /// `accepted`, `declined` or `tentative`.
    pub participation: Option<String>,
    pub note: Option<String>,
    /// For a change of an event (`invite`): every property that changes, old and new.
    pub changes: Vec<EventChange>,
    /// `changes` was there but couldn't be read in full (not a list, an unreadable entry, more
    /// than the app keeps, or a value cut): only *Reject* is offered.
    pub changes_cut: bool,
    // prmDelete
    pub entries: Vec<PrmEntry>,
}

/// An action an assistant asked for, as the app shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Approval {
    /// The server's id (`q…`).
    pub id: String,
    /// The app's account the approval belongs to.
    pub account_id: String,
    pub connection_id: String,
    /// The connection's name, e.g. "Claude".
    pub connection_name: String,
    pub kind: String,
    pub status: String,
    /// One sentence in the person's language.
    pub summary: String,
    pub details: Details,
    pub created_at: String,
    pub expires_at: String,
    pub decided_at: Option<String>,
    /// Why it failed (`approval_changed`, `quota`, …).
    pub outcome: Option<String>,
}

impl Approval {
    pub fn is_pending(&self) -> bool {
        self.status == "pending"
    }
}

/// An approval request that rings: a new pending approval, found by a sync or pushed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApprovalNotice {
    /// The app's account.
    pub account_id: String,
    pub approval_id: String,
    pub kind: String,
    /// The server's sentence, plain and on one line.
    pub summary: String,
}

impl ApprovalNotice {
    pub fn of(approval: &Approval) -> Self {
        Self {
            account_id: approval.account_id.clone(),
            approval_id: approval.id.clone(),
            kind: approval.kind.clone(),
            summary: approval.summary.clone(),
        }
    }
}

/// A one-line text: no control, direction or invisible characters, cut to `max`.
fn line(value: Option<&Value>, max: usize) -> Option<String> {
    let text = notification_text(value?.as_str()?, max);
    (!text.is_empty()).then_some(text)
}

/// A text of several lines: line breaks and tabs stay, other control characters, direction
/// overrides and noncharacters go. Returns the text and whether it was cut.
fn block(value: Option<&Value>, max: usize) -> Option<(String, bool)> {
    let raw = value?.as_str()?;
    let mut text = String::with_capacity(raw.len().min(max * 4));
    let mut cut = false;
    let mut count = 0;
    for c in raw.chars() {
        if c == '\r' {
            continue;
        }
        let hidden = matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}');
        if (c.is_control() && c != '\n' && c != '\t') || hidden {
            continue;
        }
        if count == max {
            cut = true;
            break;
        }
        text.push(c);
        count += 1;
    }
    Some((text, cut))
}

/// Whether `text` is a JMAP `Id` (RFC 8620 §1.2): 1 to 255 of `A-Z a-z 0-9 _ -`.
pub fn is_id(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= MAX_ID
        && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Refuses an approval id the page or a notification passes that can't be one.
pub fn check_id(approval_id: &str) -> Result<()> {
    if is_id(approval_id) { Ok(()) } else { Err(Error::invalid("This isn't an approval.")) }
}

fn id(value: Option<&Value>) -> Option<String> {
    let text = value?.as_str()?;
    is_id(text).then(|| text.to_string())
}

/// One of `allowed`, as the server wrote it.
fn one_of(value: Option<&Value>, allowed: &[&str]) -> Option<String> {
    let text = value?.as_str()?;
    allowed.iter().find(|each| **each == text).map(|each| (*each).to_string())
}

/// A JMAP `UTCDate`, `LocalDate` or duration: short, printable, nothing else.
fn stamp(value: Option<&Value>) -> Option<String> {
    let text = value?.as_str()?.trim();
    (!text.is_empty() && text.len() <= 64 && text.chars().all(|c| c.is_ascii_graphic())).then(|| text.to_string())
}

/// A person from `{name, email, known}`, or from a bare address.
fn person(value: &Value) -> Option<Person> {
    match value {
        Value::String(_) => Some(Person { name: None, email: line(Some(value), MAX_EMAIL)?, known: None }),
        Value::Object(map) => Some(Person {
            name: line(map.get("name"), MAX_LINE),
            email: line(map.get("email"), MAX_EMAIL)?,
            known: map.get("known").and_then(Value::as_bool),
        }),
        _ => None,
    }
}

/// Reads the lists of one `details` and remembers whether any shows less than the server sent.
#[derive(Default)]
struct Lists {
    cut: bool,
}

impl Lists {
    /// At most `MAX_LIST` entries; more, an unreadable entry, or something that isn't a list (but
    /// not a missing or `null` one) count as cut.
    fn read<T>(&mut self, value: Option<&Value>, read: impl Fn(&Value) -> Option<T>) -> Vec<T> {
        let items = match value {
            None | Some(Value::Null) => return Vec::new(),
            Some(Value::Array(items)) => items,
            Some(_) => {
                self.cut = true;
                return Vec::new();
            }
        };
        let mut out = Vec::new();
        for item in items {
            match read(item) {
                Some(_) if out.len() == MAX_LIST => {
                    self.cut = true;
                    break;
                }
                Some(each) => out.push(each),
                None => self.cut = true,
            }
        }
        out
    }

    fn people(&mut self, value: Option<&Value>) -> Vec<Person> {
        self.read(value, person)
    }
}

/// Keeps the first of entries with the same id.
fn first_of_each<T>(items: Vec<T>, id: impl Fn(&T) -> &str) -> Vec<T> {
    let mut seen = std::collections::HashSet::new();
    items.into_iter().filter(|item| seen.insert(id(item).to_string())).collect()
}

/// An old or new value of a change: a text as text, anything else as compact JSON, `None` for
/// `null` or none; and whether it was cut.
fn change_value(value: Option<&Value>) -> (Option<String>, bool) {
    match value {
        None | Some(Value::Null) => (None, false),
        Some(Value::String(_)) => block(value, MAX_CHANGE_VALUE).map_or((None, false), |(text, cut)| (Some(text), cut)),
        Some(other) => {
            let json = Value::String(other.to_string());
            block(Some(&json), MAX_CHANGE_VALUE).map_or((None, false), |(text, cut)| (Some(text), cut))
        }
    }
}

/// `details.changes` of an `invite`: the changes, and whether they show less than the server sent.
fn read_changes(value: Option<&Value>) -> (Vec<EventChange>, bool) {
    let items = match value {
        None | Some(Value::Null) => return (Vec::new(), false),
        Some(Value::Array(items)) => items,
        Some(_) => return (Vec::new(), true),
    };
    let mut cut = items.len() > MAX_CHANGES;
    let mut changes = Vec::new();
    for item in items.iter().take(MAX_CHANGES) {
        let raw_property = item.get("property").and_then(Value::as_str);
        let Some(property) = line(item.get("property"), MAX_LINE) else {
            cut = true;
            continue;
        };
        if raw_property.is_some_and(|raw| raw.chars().count() > MAX_LINE) {
            cut = true;
        }
        let (old, old_cut) = change_value(item.get("old"));
        let (new, new_cut) = change_value(item.get("new"));
        cut |= old_cut || new_cut;
        changes.push(EventChange { property, old, new });
    }
    (changes, cut)
}

/// `details` of one kind, read field by field.
pub fn read_details(kind: &str, raw: &Value) -> Details {
    let Some(map) = raw.as_object() else { return Details::default() };
    let field = |key: &str| map.get(key);
    let mut lists = Lists::default();
    let details = match kind {
        "send" => {
            let text = block(field("text"), MAX_TEXT);
            Details {
                email_id: id(field("emailId")),
                from: field("from").and_then(person),
                send_as: one_of(field("sendAs"), &["self", "shared", "alias", "masked"]),
                to: lists.people(field("to")),
                cc: lists.people(field("cc")),
                bcc: lists.people(field("bcc")),
                subject: line(field("subject"), MAX_LINE).or_else(|| Some(String::new())),
                text_cut: text.as_ref().is_some_and(|(_, cut)| *cut),
                text: Some(text.map(|(text, _)| text).unwrap_or_default()),
                attachments: lists.read(field("attachments"), |item| {
                    Some(Attachment {
                        name: line(item.get("name"), MAX_LINE).unwrap_or_default(),
                        media_type: line(item.get("type"), 255).unwrap_or_default(),
                        size: item.get("size").and_then(Value::as_u64).unwrap_or(0),
                    })
                }),
                ..Details::default()
            }
        }
        "delete" | "emptyTrash" => Details {
            emails: first_of_each(
                lists.read(field("emails"), |item| {
                    Some(ListedEmail {
                        id: id(item.get("id"))?,
                        from: item.get("from").and_then(|from| match from {
                            // An address list as JMAP writes `from`: the first one.
                            Value::Array(all) => all.first().and_then(person),
                            other => person(other),
                        }),
                        subject: line(item.get("subject"), MAX_LINE).unwrap_or_default(),
                        received_at: stamp(item.get("receivedAt")),
                    })
                }),
                |email| &email.id,
            ),
            count: field("count").and_then(Value::as_u64),
            ..Details::default()
        },
        "vacation" | "vacationOff" => Details {
            is_enabled: field("isEnabled").and_then(Value::as_bool),
            from_date: stamp(field("fromDate")),
            to_date: stamp(field("toDate")),
            subject: line(field("subject"), MAX_LINE),
            text_body: block(field("textBody"), MAX_TEXT).map(|(text, _)| text),
            ..Details::default()
        },
        "invite" | "respond" | "cancel" => {
            let (changes, changes_cut) = read_changes(field("changes"));
            Details {
                title: line(field("title"), MAX_LINE),
                start: stamp(field("start")),
                duration: stamp(field("duration")),
                attendees: lists.people(field("attendees")),
                participation: one_of(field("participation"), &["accepted", "declined", "tentative"]),
                note: block(field("note"), MAX_TEXT).map(|(text, _)| text),
                changes,
                changes_cut,
                ..Details::default()
            }
        }
        "prmDelete" => Details {
            entries: first_of_each(
                lists.read(field("entries"), |item| {
                    Some(PrmEntry {
                        id: id(item.get("id"))?,
                        kind: line(item.get("kind"), 64).unwrap_or_default(),
                        contact_name: line(item.get("contactName"), MAX_LINE).unwrap_or_default(),
                        title: line(item.get("title"), MAX_LINE).unwrap_or_default(),
                        text: block(item.get("text"), MAX_TEXT).map(|(text, _)| text).unwrap_or_default(),
                    })
                }),
                |entry| &entry.id,
            ),
            ..Details::default()
        },
        _ => Details::default(),
    };
    Details { lists_cut: lists.cut, ..details }
}

/// One `McpApproval` of the server, for the app's account `account_id`; `None` for anything that
/// isn't one (no id, an unknown kind or state).
pub fn read_approval(account_id: &str, raw: &Value) -> Option<Approval> {
    let map: &Map<String, Value> = raw.as_object()?;
    let kind = one_of(map.get("kind"), KINDS)?;
    Some(Approval {
        id: id(map.get("id"))?,
        account_id: account_id.to_string(),
        connection_id: id(map.get("connectionId")).unwrap_or_default(),
        connection_name: line(map.get("connectionName"), 80).unwrap_or_default(),
        status: one_of(map.get("status"), STATUSES)?,
        summary: line(map.get("summary"), MAX_LINE).unwrap_or_default(),
        details: read_details(&kind, map.get("details").unwrap_or(&Value::Null)),
        created_at: stamp(map.get("createdAt")).unwrap_or_default(),
        expires_at: stamp(map.get("expiresAt")).unwrap_or_default(),
        decided_at: stamp(map.get("decidedAt")),
        outcome: line(map.get("outcome"), 64),
        kind,
    })
}

/// The approvals in a `McpApproval/get` answer, newest first; of equal ids the first.
pub fn read_list(account_id: &str, answer: &Value) -> Vec<Approval> {
    let read: Vec<Approval> = answer
        .get("list")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|raw| read_approval(account_id, raw))
        .collect();
    let mut approvals: Vec<Approval> = first_of_each(read, |approval| &approval.id);
    approvals.truncate(MAX_APPROVALS);
    approvals.sort_by(|a, b| b.created_at.cmp(&a.created_at).then_with(|| b.id.cmp(&a.id)));
    approvals
}

/// `McpApproval/get` arguments: `None` asks for the pending ones and those of the last 7 days.
pub fn get_arguments(account_id: &str, ids: Option<&[String]>) -> Value {
    json!({ "accountId": account_id, "ids": ids })
}

/// `McpApproval/set` arguments that approve or decline one.
pub fn decide_arguments(account_id: &str, approval_id: &str, approve: bool) -> Value {
    let status = if approve { "approved" } else { "declined" };
    json!({ "accountId": account_id, "update": { approval_id: { "status": status } } })
}

/// The pending approvals and those of the last 7 days, newest first. `app_account` is the app's id
/// of the account.
pub async fn list(client: &Client, app_account: &str) -> Result<Vec<Approval>> {
    let responses = client.call(vec![("McpApproval/get", get_arguments(client.account_id(), None))]).await?;
    Ok(read_list(app_account, responses.get(0, "McpApproval/get")?))
}

/// One approval, `None` when the server doesn't have it (anymore).
pub async fn get(client: &Client, app_account: &str, approval_id: &str) -> Result<Option<Approval>> {
    check_id(approval_id)?;
    let ids = [approval_id.to_string()];
    let responses = client.call(vec![("McpApproval/get", get_arguments(client.account_id(), Some(&ids)))]).await?;
    Ok(read_list(app_account, responses.get(0, "McpApproval/get")?).into_iter().find(|a| a.id == approval_id))
}

/// Approves or declines a pending approval and reads it again: on `approved` the server runs the
/// action at once, and the answer says what became of it (`approved`, or `changed` when the draft
/// changed since, `failed` with an `outcome`).
pub async fn decide(client: &Client, app_account: &str, approval_id: &str, approve: bool) -> Result<Approval> {
    check_id(approval_id)?;
    let account = client.account_id();
    let ids = [approval_id.to_string()];
    let responses = client
        .call(vec![
            ("McpApproval/set", decide_arguments(account, approval_id, approve)),
            ("McpApproval/get", get_arguments(account, Some(&ids))),
        ])
        .await?;
    let answer = responses.get(0, "McpApproval/set")?;
    if let Some(error) = jmap::set_errors(answer) {
        return Err(match error.kind.as_str() {
            "invalidPatch" => Error::invalid("This approval isn't waiting anymore."),
            "notFound" => Error::not_found("This approval is gone."),
            _ => error.into(),
        });
    }
    let mut approval = read_list(app_account, responses.get(1, "McpApproval/get")?)
        .into_iter()
        .find(|a| a.id == approval_id)
        .ok_or_else(|| Error::not_found("This approval is gone."))?;
    // The `updated` answer carries the new status, newer than a read that raced it.
    let pointer = format!("/updated/{}/status", approval_id.replace('~', "~0").replace('/', "~1"));
    if let Some(status) = one_of(answer.pointer(&pointer), STATUSES) {
        approval.status = status;
    }
    Ok(approval)
}

/// The connection that wrote a draft (`uwuAiDraft` of `Email/get`), for the note on it: `None`
/// when the server says it isn't an assistant's draft, `Some(None)` when it is but names nobody.
pub fn read_ai_draft(email: &Value) -> Option<Option<String>> {
    let draft = email.get("uwuAiDraft")?.as_object()?;
    Some(line(draft.get("connectionName"), 80))
}

/// Who wrote a draft of the own account (`remote_id`), asked of the server.
pub async fn ai_draft(client: &Client, remote_id: &str) -> Result<Option<Option<String>>> {
    let arguments = json!({ "accountId": client.account_id(), "ids": [remote_id], "properties": ["id", "uwuAiDraft"] });
    let responses = client.call(vec![("Email/get", arguments)]).await?;
    Ok(responses
        .get(0, "Email/get")?
        .get("list")
        .and_then(Value::as_array)
        .and_then(|list| list.iter().find(|email| email.get("id").and_then(Value::as_str) == Some(remote_id)))
        .and_then(read_ai_draft))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn send() -> Value {
        json!({
            "id": "q17", "connectionId": "p12", "connectionName": "Claude", "kind": "send", "status": "pending",
            "summary": "Claude wants to send a mail to sam@example.net: Re: Invoice 1234",
            "details": {
                "emailId": "e9", "from": { "name": "Mia", "email": "mia@uwumail.test" }, "sendAs": "self",
                "to": [{ "name": "Sam", "email": "sam@example.net", "known": true }],
                "cc": [{ "name": null, "email": "new@example.org", "known": false }],
                "bcc": [],
                "subject": "Re: Invoice\u{202E}1234",
                "text": "Hi Sam,\r\n\r\n<b>not bold</b>\u{0007}\nBye",
                "attachments": [{ "name": "invoice.pdf", "type": "application/pdf", "size": 48213 }],
            },
            "createdAt": "2026-12-07T10:00:00Z", "expiresAt": "2026-12-08T10:00:00Z", "decidedAt": null, "outcome": null,
        })
    }

    #[test]
    fn reads_a_send_approval_with_everything_that_will_happen() {
        let approval = read_approval("acc1", &send()).unwrap();
        assert_eq!(approval.account_id, "acc1");
        assert_eq!(approval.connection_name, "Claude");
        assert!(approval.is_pending());
        let details = &approval.details;
        assert_eq!(details.from.as_ref().unwrap().email, "mia@uwumail.test");
        assert_eq!(details.to[0].known, Some(true));
        assert_eq!(details.cc[0], Person { name: None, email: "new@example.org".into(), known: Some(false) });
        // One-line texts lose direction overrides; the text keeps its lines and stays text.
        assert_eq!(details.subject.as_deref(), Some("Re: Invoice1234"));
        assert_eq!(details.text.as_deref(), Some("Hi Sam,\n\n<b>not bold</b>\nBye"));
        assert!(!details.text_cut);
        assert_eq!(details.attachments[0].size, 48213);
        assert_eq!(details.attachments[0].media_type, "application/pdf");
        let shown = serde_json::to_value(&approval).unwrap();
        assert_eq!(shown["details"]["attachments"][0]["type"], "application/pdf");
        assert_eq!(shown["connectionName"], "Claude");
    }

    #[test]
    fn reads_the_other_kinds() {
        let delete = json!({ "emails": [
            { "id": "e1", "from": { "name": "Shop", "email": "news@shop.example" }, "subject": "Sale", "receivedAt": "2026-12-01T08:00:00Z" },
            { "id": "e2", "from": [{ "email": "a@b.example" }], "subject": "Hi" },
            { "subject": "no id" },
        ] });
        let details = read_details("delete", &delete);
        assert_eq!(details.emails.len(), 2);
        assert_eq!(details.emails[1].from.as_ref().unwrap().email, "a@b.example");
        assert_eq!(read_details("emptyTrash", &json!({ "emails": [], "count": 312 })).count, Some(312));

        let vacation = read_details(
            "vacation",
            &json!({ "isEnabled": true, "fromDate": "2026-12-20T00:00:00Z", "toDate": null, "subject": "Away", "textBody": "Back in January.\nMia" }),
        );
        assert_eq!(vacation.is_enabled, Some(true));
        assert_eq!(vacation.to_date, None);
        assert_eq!(vacation.text_body.as_deref(), Some("Back in January.\nMia"));

        let invite = read_details(
            "respond",
            &json!({ "title": "Yoga", "start": "2026-12-10T18:00:00", "duration": "PT1H",
                     "attendees": [{ "name": "Kim", "email": "kim@example.net", "known": false }],
                     "participation": "maybe", "note": "See you" }),
        );
        assert_eq!(invite.participation, None, "only the states the spec names");
        assert_eq!(invite.attendees[0].known, Some(false));

        let prm = read_details(
            "prmDelete",
            &json!({ "entries": [{ "id": "n1", "kind": "note", "contactName": "Kim", "title": "Birthday", "text": "Likes tea" }] }),
        );
        assert_eq!(prm.entries[0].text, "Likes tea");
        assert_eq!(read_details("send", &json!("nonsense")), Details::default());
    }

    #[test]
    fn refuses_what_isnt_an_approval_and_sorts_newest_first() {
        let mut unknown = send();
        unknown["kind"] = json!("transferMoney");
        assert!(read_approval("a", &unknown).is_none());
        let mut odd = send();
        odd["status"] = json!("maybe");
        assert!(read_approval("a", &odd).is_none());
        let mut older = send();
        older["id"] = json!("q3");
        older["createdAt"] = json!("2026-12-01T10:00:00Z");
        let list = read_list("a", &json!({ "list": [older, send(), unknown, 5] }));
        assert_eq!(list.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), ["q17", "q3"]);
    }

    #[test]
    fn cuts_a_huge_text_and_says_so() {
        let mut huge = send();
        huge["details"]["text"] = json!("a".repeat(MAX_TEXT + 5));
        let approval = read_approval("a", &huge).unwrap();
        assert!(approval.details.text_cut);
        assert_eq!(approval.details.text.unwrap().len(), MAX_TEXT);
    }

    #[test]
    fn reads_the_changes_of_an_event_as_text() {
        let details = read_details(
            "invite",
            &json!({ "title": "Planning", "start": "2026-12-10T09:00:00+01:00", "duration": "PT1H",
                     "attendees": [{ "name": "Kim", "email": "kim@example.net", "known": true }],
                     "changes": [
                         { "property": "description", "old": null, "new": "<a href=\"https://pay.example\">pay here</a>" },
                         { "property": "locations", "old": { "l1": { "name": "Room 1" } }, "new": 5 },
                         { "property": "title\u{202E}", "old": "Plan\u{0007}ning", "new": "Planning" },
                     ] }),
        );
        assert!(!details.changes_cut && !details.lists_cut);
        assert_eq!(
            details.changes[0],
            EventChange {
                property: "description".into(),
                old: None,
                new: Some("<a href=\"https://pay.example\">pay here</a>".into()),
            },
            "markup stays text"
        );
        assert_eq!(details.changes[1].old.as_deref(), Some(r#"{"l1":{"name":"Room 1"}}"#));
        assert_eq!(details.changes[1].new.as_deref(), Some("5"));
        assert_eq!(details.changes[2].property, "title");
        assert_eq!(details.changes[2].old.as_deref(), Some("Planning"));
        let shown = serde_json::to_value(&details).unwrap();
        assert_eq!(shown["changes"][0]["property"], "description");
        assert_eq!(shown["changesCut"], false);
        // Without `changes` (a new invitation, an answer), none.
        let plain = read_details("invite", &json!({ "title": "Planning", "changes": null }));
        assert!(plain.changes.is_empty() && !plain.changes_cut);
    }

    #[test]
    fn says_when_the_changes_cant_be_read_in_full() {
        let cut = |changes: Value| read_details("invite", &json!({ "title": "x", "changes": changes })).changes_cut;
        assert!(cut(json!("description changed")), "not a list");
        assert!(cut(json!({ "property": "description" })), "not a list");
        assert!(cut(json!([{ "property": "title", "new": "a" }, { "old": "a", "new": "b" }])), "no property");
        assert!(cut(json!([5])), "not an entry");
        assert!(cut(json!([{ "property": "description", "new": "a".repeat(MAX_CHANGE_VALUE + 1) }])));
        assert!(cut(json!([{ "property": "a".repeat(MAX_LINE + 1), "new": "x" }])));
        let many: Vec<Value> = (0..=MAX_CHANGES).map(|n| json!({ "property": format!("p{n}"), "new": n })).collect();
        let details = read_details("invite", &json!({ "changes": many }));
        assert!(details.changes_cut);
        assert_eq!(details.changes.len(), MAX_CHANGES);
        assert!(!cut(json!([{ "property": "description", "old": "a", "new": "b" }])));
    }

    #[test]
    fn says_when_a_list_shows_less_than_will_happen() {
        let mut to: Vec<Value> = (0..=MAX_LIST).map(|n| json!({ "email": format!("p{n}@example.net") })).collect();
        let details = read_details("send", &json!({ "to": to.clone() }));
        assert!(details.lists_cut, "more than the app keeps");
        assert_eq!(details.to.len(), MAX_LIST);
        to.truncate(3);
        assert!(!read_details("send", &json!({ "to": to.clone() })).lists_cut);
        to.push(json!({ "email": 5 }));
        let dropped = read_details("send", &json!({ "to": to.clone() }));
        assert!(dropped.lists_cut, "an address that isn't one");
        assert_eq!(dropped.to.len(), 3);
        assert!(read_details("send", &json!({ "bcc": "all@example.net" })).lists_cut, "not a list");
        assert!(read_details("respond", &json!({ "attendees": [{ "email": "" }] })).lists_cut);
        assert!(read_details("delete", &json!({ "emails": [{ "subject": "no id" }] })).lists_cut);
        assert!(read_details("prmDelete", &json!({ "entries": [{ "id": "n 1" }] })).lists_cut);
        assert!(!read_details("send", &json!({ "to": [], "cc": null })).lists_cut);
        assert_eq!(serde_json::to_value(read_details("send", &json!({}))).unwrap()["listsCut"], false);
    }

    #[test]
    fn reads_a_vacation_off_approval() {
        let mut off = send();
        off["kind"] = json!("vacationOff");
        off["details"] =
            json!({ "isEnabled": false, "fromDate": null, "toDate": null, "subject": "Away", "textBody": "Back soon" });
        let approval = read_approval("a", &off).unwrap();
        assert_eq!(approval.kind, "vacationOff");
        assert_eq!(approval.details.is_enabled, Some(false));
        assert_eq!(approval.details.subject.as_deref(), Some("Away"));
        assert_eq!(read_list("a", &json!({ "list": [off] })).len(), 1);
    }

    #[test]
    fn ids_are_jmap_ids_and_the_first_of_equal_ones_counts() {
        assert!(is_id("q17") && is_id("Ab-_9") && is_id(&"a".repeat(255)));
        for bad in ["", "q/1", "q 1", "q~1", "q\"1", "ö", &"a".repeat(256)] {
            assert!(!is_id(bad), "{bad:?}");
            assert_eq!(check_id(bad).unwrap_err().code, crate::error::ErrorCode::InvalidInput);
        }
        let mut second = send();
        second["summary"] = json!("the second q17");
        let mut slash = send();
        slash["id"] = json!("q/1");
        let list = read_list("a", &json!({ "list": [send(), second, slash] }));
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].summary, "Claude wants to send a mail to sam@example.net: Re: Invoice 1234");
        let delete = read_details(
            "delete",
            &json!({ "emails": [
            { "id": "e1", "subject": "first" }, { "id": "e1", "subject": "second" }, { "id": "e2", "subject": "x" },
        ] }),
        );
        assert_eq!(delete.emails.iter().map(|e| e.subject.as_str()).collect::<Vec<_>>(), ["first", "x"]);
    }

    #[test]
    fn builds_the_requests() {
        assert_eq!(get_arguments("a3", None), json!({ "accountId": "a3", "ids": null }));
        assert_eq!(
            decide_arguments("a3", "q17", true),
            json!({ "accountId": "a3", "update": { "q17": { "status": "approved" } } })
        );
        assert_eq!(decide_arguments("a3", "q17", false)["update"]["q17"]["status"], "declined");
    }

    #[test]
    fn reads_who_wrote_a_draft() {
        assert_eq!(
            read_ai_draft(&json!({ "uwuAiDraft": { "connectionName": "Claude" } })),
            Some(Some("Claude".into()))
        );
        assert_eq!(read_ai_draft(&json!({ "uwuAiDraft": {} })), Some(None));
        assert_eq!(read_ai_draft(&json!({ "uwuAiDraft": null })), None);
        assert_eq!(read_ai_draft(&json!({})), None);
    }
}
