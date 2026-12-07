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
pub const KINDS: &[&str] = &["send", "delete", "emptyTrash", "vacation", "invite", "respond", "cancel", "prmDelete"];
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
    // vacation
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

fn id(value: Option<&Value>) -> Option<String> {
    let text = value?.as_str()?.trim();
    (!text.is_empty() && text.len() <= MAX_ID && text.chars().all(|c| c.is_ascii_graphic())).then(|| text.to_string())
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

fn read_items<T>(value: Option<&Value>, read: impl Fn(&Value) -> Option<T>) -> Vec<T> {
    value.and_then(Value::as_array).into_iter().flatten().filter_map(read).take(MAX_LIST).collect()
}

fn people(value: Option<&Value>) -> Vec<Person> {
    read_items(value, person)
}

/// `details` of one kind, read field by field.
pub fn read_details(kind: &str, raw: &Value) -> Details {
    let Some(map) = raw.as_object() else { return Details::default() };
    let field = |key: &str| map.get(key);
    match kind {
        "send" => {
            let text = block(field("text"), MAX_TEXT);
            Details {
                email_id: id(field("emailId")),
                from: field("from").and_then(person),
                send_as: one_of(field("sendAs"), &["self", "shared", "alias", "masked"]),
                to: people(field("to")),
                cc: people(field("cc")),
                bcc: people(field("bcc")),
                subject: line(field("subject"), MAX_LINE).or_else(|| Some(String::new())),
                text_cut: text.as_ref().is_some_and(|(_, cut)| *cut),
                text: Some(text.map(|(text, _)| text).unwrap_or_default()),
                attachments: read_items(field("attachments"), |item| {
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
            emails: read_items(field("emails"), |item| {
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
            count: field("count").and_then(Value::as_u64),
            ..Details::default()
        },
        "vacation" => Details {
            is_enabled: field("isEnabled").and_then(Value::as_bool),
            from_date: stamp(field("fromDate")),
            to_date: stamp(field("toDate")),
            subject: line(field("subject"), MAX_LINE),
            text_body: block(field("textBody"), MAX_TEXT).map(|(text, _)| text),
            ..Details::default()
        },
        "invite" | "respond" | "cancel" => Details {
            title: line(field("title"), MAX_LINE),
            start: stamp(field("start")),
            duration: stamp(field("duration")),
            attendees: people(field("attendees")),
            participation: one_of(field("participation"), &["accepted", "declined", "tentative"]),
            note: block(field("note"), MAX_TEXT).map(|(text, _)| text),
            ..Details::default()
        },
        "prmDelete" => Details {
            entries: read_items(field("entries"), |item| {
                Some(PrmEntry {
                    id: id(item.get("id"))?,
                    kind: line(item.get("kind"), 64).unwrap_or_default(),
                    contact_name: line(item.get("contactName"), MAX_LINE).unwrap_or_default(),
                    title: line(item.get("title"), MAX_LINE).unwrap_or_default(),
                    text: block(item.get("text"), MAX_TEXT).map(|(text, _)| text).unwrap_or_default(),
                })
            }),
            ..Details::default()
        },
        _ => Details::default(),
    }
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

/// The approvals in a `McpApproval/get` answer, newest first.
pub fn read_list(account_id: &str, answer: &Value) -> Vec<Approval> {
    let mut approvals: Vec<Approval> = answer
        .get("list")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|raw| read_approval(account_id, raw))
        .take(MAX_APPROVALS)
        .collect();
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
    let ids = [approval_id.to_string()];
    let responses = client.call(vec![("McpApproval/get", get_arguments(client.account_id(), Some(&ids)))]).await?;
    Ok(read_list(app_account, responses.get(0, "McpApproval/get")?).into_iter().find(|a| a.id == approval_id))
}

/// Approves or declines a pending approval and reads it again: on `approved` the server runs the
/// action at once, and the answer says what became of it (`approved`, or `changed` when the draft
/// changed since, `failed` with an `outcome`).
pub async fn decide(client: &Client, app_account: &str, approval_id: &str, approve: bool) -> Result<Approval> {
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
