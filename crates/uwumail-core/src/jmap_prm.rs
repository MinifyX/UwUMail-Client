//! People data on a UwUMail server (`urn:uwumail:jmap:prm`, UwUMail-Server docs/plans/prm.md):
//! `ContactEntry/*` for notes, relationships and plans per contact, the private `uwu*`
//! properties of cards, the mail with a contact and the card as a vCard file. Only the own
//! account has them. What the server sends is read with bounds: the server is trusted, its data
//! isn't. Ids here are the server's; the engine (`prm_ops`) turns them into app ids.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::error::{Error, ErrorCode, Result};
use crate::jmap::{Client, checked_page_calls};

const KINDS: [&str; 9] = ["note", "relationship", "pet", "lifeEvent", "activity", "reminder", "task", "gift", "debt"];
const RELATIONS: [&str; 24] = [
    "partner",
    "spouse",
    "exPartner",
    "parent",
    "child",
    "sibling",
    "grandparent",
    "grandchild",
    "auntUncle",
    "nieceNephew",
    "cousin",
    "inLaw",
    "godparent",
    "godchild",
    "friend",
    "bestFriend",
    "colleague",
    "boss",
    "report",
    "mentor",
    "mentee",
    "neighbor",
    "acquaintance",
    "other",
];
const SPECIES: [&str; 9] = ["dog", "cat", "bird", "fish", "rabbit", "rodent", "reptile", "horse", "other"];
const LIFE_EVENTS: [&str; 10] =
    ["work", "education", "family", "relationship", "home", "health", "travel", "achievement", "loss", "other"];
const GIFT_DIRECTIONS: [&str; 3] = ["idea", "given", "received"];
const DEBT_DIRECTIONS: [&str; 2] = ["iOwe", "owesMe"];
const LAST_CONTACT_SOURCES: [&str; 3] = ["mail", "event", "activity"];
/// Entries asked for per contact; the server keeps at most 2,000 per card.
// shortcut: one page = the server's maxObjectsInGet (500); page with position if people ever log more.
const MAX_PER_CONTACT: usize = 500;
const MAX_CONTACTS_PER_ACTIVITY: usize = 20;
const MAX_ID: usize = 255;
const MAX_TAGS: usize = 50;
/// Mails shown per page of a contact's history.
pub const MAILS_PER_PAGE: usize = 50;
/// The card properties the app sets; they stay with the login, never in the vCard.
pub const CARD_PROPS: [&str; 6] =
    ["uwuFavorite", "uwuArchived", "uwuTags", "uwuStayInTouchDays", "uwuHowMet", "uwuFood"];
/// The card properties only the server sets; sending them is refused.
pub const SERVER_CARD_PROPS: [&str; 3] = ["uwuLastContact", "uwuStayInTouchDue", "uwuVcardBlobId"];
/// Entry properties only the server sets.
const SERVER_ENTRY_PROPS: [&str; 7] =
    ["id", "createdAt", "updatedAt", "pairId", "calendarEventId", "doneAt", "settledAt"];
/// The settings keys of the calendars activities and reminders go to.
pub const SETTING_ACTIVITIES: &str = "prm.activitiesCalendar";
pub const SETTING_REMINDERS: &str = "prm.remindersCalendar";

/// What the contacts page speaks itself on a server with PRM 2 (`urn:uwumail:jmap:prmchannels`,
/// UwUMail-Server docs/plans/prm-channels.md §4): channels, handles, chats, signals, photo
/// libraries, suggestions, `Prm/capture`, `Prm/checkIn`, `Prm/importChat`. Entries keep going
/// through the engine (`prm_ops`).
const PAGE: [&str; 8] = [
    "PrmChannel/",
    "PrmHandle/",
    "PrmMessage/",
    "PrmSignal/",
    "PrmPhotoSource/",
    "PrmPhotoPerson/",
    "PrmSuggestion/",
    "Prm/",
];

/// A chat export may be this big (§13).
pub const MAX_CHAT_EXPORT: usize = 50 * 1024 * 1024;

/// The page's calls in the login's own account, every answer as it came (`error` answers included).
pub async fn page_call(client: &Client, calls: Vec<(String, Value)>) -> Result<Vec<(String, Value)>> {
    if !client.session.prm_channels {
        return Err(Error::not_supported("This server keeps no channels for contacts."));
    }
    let calls = checked_page_calls(calls, &client.session.account_id, &PAGE)?;
    let responses =
        client.call(calls.iter().map(|(method, arguments)| (method.as_str(), arguments.clone())).collect()).await?;
    Ok(responses.into_list())
}

fn require(client: &Client) -> Result<()> {
    if client.session.prm { Ok(()) } else { Err(Error::not_supported("This server keeps no notes on contacts.")) }
}

/// A refused create, update or destroy.
fn refusal(problem: &Value) -> Error {
    let kind = problem.get("type").and_then(Value::as_str).unwrap_or("serverFail");
    let description: String = problem
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or(kind)
        .chars()
        .filter(|c| !c.is_control())
        .take(300)
        .collect();
    match kind {
        "forbidden" | "overQuota" => Error::new(ErrorCode::Forbidden, description),
        "notFound" => Error::not_found(description),
        "invalidProperties" | "invalidPatch" => Error::invalid(description),
        _ => Error::internal(description),
    }
}

async fn call(client: &Client, calls: Vec<(&str, Value)>) -> Result<Vec<Value>> {
    let names: Vec<String> = calls.iter().map(|(name, _)| name.to_string()).collect();
    let responses = client.call(calls).await?;
    names
        .iter()
        .enumerate()
        .map(|(index, name)| match responses.get(index, name) {
            Ok(answer) => Ok(answer.clone()),
            Err(error) if error.kind == "forbidden" => Err(Error::new(ErrorCode::Forbidden, error.description)),
            Err(error) => Err(error.into()),
        })
        .collect()
}

pub fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= MAX_ID && !id.chars().any(char::is_control)
}

/// One line of text: no control characters, trimmed, at most `max` characters; empty is none.
fn line(value: Option<&Value>, max: usize) -> Option<String> {
    let text: String = value?.as_str()?.chars().filter(|c| !c.is_control()).collect();
    let text: String = text.trim().chars().take(max).collect();
    (!text.is_empty()).then_some(text)
}

/// Free text: line breaks stay, other control characters go.
fn text(value: Option<&Value>, max: usize) -> Option<String> {
    let text: String = value?.as_str()?.chars().filter(|c| *c == '\n' || !c.is_control()).take(max).collect();
    (!text.trim().is_empty()).then_some(text)
}

fn digits(text: &str, count: usize) -> bool {
    text.len() == count && text.bytes().all(|b| b.is_ascii_digit())
}

/// `YYYY-MM-DD` with a real month and day; `partial` also takes `YYYY-MM` and `YYYY`.
fn date(value: Option<&Value>, partial: bool) -> Option<String> {
    let text = value?.as_str()?;
    let parts: Vec<&str> = text.split('-').collect();
    let ok = match parts.as_slice() {
        [y, m, d] => {
            digits(y, 4) && y != &"0000" && digits(m, 2) && digits(d, 2) && {
                let (m, d): (u32, u32) = (m.parse().ok()?, d.parse().ok()?);
                (1..=12).contains(&m) && (1..=31).contains(&d)
            }
        }
        [y, m] if partial => digits(y, 4) && digits(m, 2) && (1..=12).contains(&m.parse::<u32>().ok()?),
        [y] if partial => digits(y, 4) && y != &"0000",
        _ => false,
    };
    ok.then(|| text.to_string())
}

/// `HH:MM`, 00:00–23:59.
fn time(value: Option<&Value>) -> Option<String> {
    let text = value?.as_str()?;
    let (h, m) = text.split_once(':')?;
    (digits(h, 2) && digits(m, 2) && h.parse::<u32>().ok()? < 24 && m.parse::<u32>().ok()? < 60)
        .then(|| text.to_string())
}

/// A server timestamp, only bounded: the app reads it as a date.
fn stamp(value: Option<&Value>) -> Option<String> {
    line(value, 40)
}

fn money(value: Option<&Value>) -> Option<Value> {
    let value = value?;
    let amount = value.get("amount")?.as_str()?;
    let currency = value.get("currency")?.as_str()?;
    let (whole, cents) = amount.split_once('.').unwrap_or((amount, ""));
    let amount_ok = (1..=12).contains(&whole.len())
        && whole.bytes().all(|b| b.is_ascii_digit())
        && (amount.find('.').is_none() || (1..=4).contains(&cents.len()))
        && cents.bytes().all(|b| b.is_ascii_digit());
    let currency_ok = currency.len() == 3 && currency.bytes().all(|b| b.is_ascii_uppercase());
    (amount_ok && currency_ok).then(|| json!({ "amount": amount, "currency": currency }))
}

fn one_of(value: Option<&Value>, known: &[&str]) -> Option<String> {
    value.and_then(Value::as_str).filter(|v| known.contains(v)).map(String::from)
}

fn id(value: Option<&Value>) -> Option<String> {
    value.and_then(Value::as_str).filter(|id| valid_id(id)).map(String::from)
}

fn number(value: Option<&Value>, range: std::ops::RangeInclusive<u64>) -> Option<u64> {
    value.and_then(Value::as_u64).filter(|n| range.contains(n))
}

fn flag(value: Option<&Value>) -> bool {
    value.and_then(Value::as_bool).unwrap_or(false)
}

/// One entry as the server sent it, made safe to show: only the properties of its kind, within
/// the limits. `None` for an unknown kind, without a usable id or contact, or without what the
/// kind can't do without.
pub fn parse_entry(value: &Value) -> Option<Value> {
    let get = |key: &str| value.get(key);
    let id = id(get("id"))?;
    let kind = one_of(get("kind"), &KINDS)?;
    let limit = if kind == "activity" { MAX_CONTACTS_PER_ACTIVITY } else { 1 };
    let mut contact_ids: Vec<String> = Vec::new();
    for contact in get("contactIds")?.as_array()?.iter().filter_map(|c| self::id(Some(c))) {
        if !contact_ids.contains(&contact) && contact_ids.len() < limit {
            contact_ids.push(contact);
        }
    }
    if contact_ids.is_empty() {
        return None;
    }
    let mut entry = json!({
        "id": id,
        "kind": kind,
        "contactIds": contact_ids,
        "title": line(get("title"), 200),
        "text": text(get("text"), if kind == "note" { 10_000 } else { 2000 }),
        "date": date(get("date"), false),
        "createdAt": stamp(get("createdAt")),
        "updatedAt": stamp(get("updatedAt")),
    });
    let fields = match kind.as_str() {
        "note" => json!({ "pinned": flag(get("pinned")) }),
        "relationship" => {
            let related = self::id(get("relatedContactId"));
            let name = line(get("name"), 200);
            if related.is_none() && name.is_none() {
                return None;
            }
            json!({
                "relation": one_of(get("relation"), &RELATIONS).unwrap_or_else(|| "other".into()),
                "relatedContactId": related,
                "name": name,
                "label": line(get("label"), 100),
                "pairId": self::id(get("pairId")),
            })
        }
        "pet" => json!({
            "name": line(get("name"), 200)?,
            "species": one_of(get("species"), &SPECIES).unwrap_or_else(|| "other".into()),
        }),
        "lifeEvent" => {
            json!({ "category": one_of(get("category"), &LIFE_EVENTS).unwrap_or_else(|| "other".into()) })
        }
        "activity" => json!({
            "time": time(get("time")),
            "durationMinutes": number(get("durationMinutes"), 1..=1440),
            "calendarEventId": self::id(get("calendarEventId")),
        }),
        "reminder" => {
            let repeat = get("repeat").and_then(|repeat| {
                Some(json!({
                    "frequency": one_of(repeat.get("frequency"), &["week", "month", "year"])?,
                    "interval": number(repeat.get("interval"), 1..=99)?,
                }))
            });
            json!({
                "time": time(get("time")),
                "repeat": repeat,
                "emailAlert": flag(get("emailAlert")),
                "calendarEventId": self::id(get("calendarEventId")),
            })
        }
        "task" => json!({ "done": flag(get("done")), "doneAt": stamp(get("doneAt")) }),
        "gift" => json!({
            "direction": one_of(get("direction"), &GIFT_DIRECTIONS)?,
            "url": line(get("url"), 2000).and_then(|url| crate::links::external_url(&url).ok()),
            "price": money(get("price")),
            "occasion": line(get("occasion"), 200),
        }),
        "debt" => json!({
            "direction": one_of(get("direction"), &DEBT_DIRECTIONS)?,
            "amount": money(get("amount"))?,
            "settled": flag(get("settled")),
            "settledAt": stamp(get("settledAt")),
        }),
        _ => return None,
    };
    let (Value::Object(entry_map), Value::Object(fields)) = (&mut entry, fields) else { return None };
    entry_map.extend(fields);
    Some(entry)
}

/// Bounds the private properties of a card from the server, in place: what doesn't fit goes.
pub fn bound_card(card: &mut Map<String, Value>) {
    for key in ["uwuFavorite", "uwuArchived"] {
        if card.get(key).is_some_and(|value| !value.is_boolean()) {
            card.remove(key);
        }
    }
    if let Some(tags) = card.get("uwuTags") {
        let mut kept: Vec<String> = Vec::new();
        for tag in tags.as_array().into_iter().flatten().filter_map(|tag| line(Some(tag), 64)) {
            if !kept.contains(&tag) && kept.len() < MAX_TAGS {
                kept.push(tag);
            }
        }
        card.insert("uwuTags".into(), json!(kept));
    }
    if card.contains_key("uwuStayInTouchDays") {
        let days = number(card.get("uwuStayInTouchDays"), 1..=730);
        card.insert("uwuStayInTouchDays".into(), json!(days));
    }
    if let Some(how) = card.get("uwuHowMet").filter(|how| !how.is_null()) {
        let how = json!({
            "date": date(how.get("date"), true),
            "context": line(how.get("context"), 500),
            "introducedBy": id(how.get("introducedBy")),
            "introducedByName": line(how.get("introducedByName"), 200),
        });
        let empty = how.as_object().is_some_and(|how| how.values().all(Value::is_null));
        card.insert("uwuHowMet".into(), if empty { Value::Null } else { how });
    }
    if card.contains_key("uwuFood") {
        let food = text(card.get("uwuFood"), 2000);
        card.insert("uwuFood".into(), json!(food));
    }
    if let Some(last) = card.get("uwuLastContact").filter(|last| !last.is_null()) {
        let last = date(last.get("date"), false).zip(one_of(last.get("source"), &LAST_CONTACT_SOURCES));
        card.insert("uwuLastContact".into(), last.map_or(Value::Null, |(d, s)| json!({ "date": d, "source": s })));
    }
    if card.contains_key("uwuStayInTouchDue") {
        let due = date(card.get("uwuStayInTouchDue"), false);
        card.insert("uwuStayInTouchDue".into(), json!(due));
    }
    if card.contains_key("uwuVcardBlobId") {
        let blob = id(card.get("uwuVcardBlobId")).filter(|blob| blob.starts_with('V'));
        card.insert("uwuVcardBlobId".into(), json!(blob));
    }
}

/// Whether a card property or patch path is one of the people properties.
pub fn is_card_prop(key: &str) -> bool {
    let top = key.split('/').next().unwrap_or_default();
    CARD_PROPS.contains(&top) || SERVER_CARD_PROPS.contains(&top)
}

/// Every entry of one contact, newest first.
pub async fn entries(client: &Client, contact: &str) -> Result<Vec<Value>> {
    require(client)?;
    let account = client.session.account_id.clone();
    let answers = call(
        client,
        vec![
            (
                "ContactEntry/query",
                json!({ "accountId": account, "filter": { "contactId": contact },
                        "sort": [{ "property": "date", "isAscending": false }], "limit": MAX_PER_CONTACT }),
            ),
            (
                "ContactEntry/get",
                json!({ "accountId": account,
                        "#ids": { "resultOf": "0", "name": "ContactEntry/query", "path": "/ids" } }),
            ),
        ],
    )
    .await?;
    Ok(answers[1]
        .get("list")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .take(MAX_PER_CONTACT)
        .filter_map(parse_entry)
        .collect())
}

async fn set(client: &Client, arguments: Value, key: &str, id: &str) -> Result<Value> {
    require(client)?;
    let mut arguments = arguments;
    arguments["accountId"] = json!(client.session.account_id);
    let answer = call(client, vec![("ContactEntry/set", arguments)]).await?.remove(0);
    if let Some(problem) = answer.get(key).and_then(|failed| failed.get(id)) {
        return Err(refusal(problem));
    }
    Ok(answer)
}

/// What the app may send: no server-set properties.
fn writable(mut entry: Map<String, Value>) -> Map<String, Value> {
    entry.retain(|key, _| !SERVER_ENTRY_PROPS.contains(&key.split('/').next().unwrap_or_default()));
    entry
}

/// Adds an entry and returns its id. A relationship with a contact also gets its mirror there.
pub async fn create_entry(client: &Client, entry: Map<String, Value>) -> Result<String> {
    let entry = writable(entry);
    if !entry.get("kind").and_then(Value::as_str).is_some_and(|kind| KINDS.contains(&kind)) {
        return Err(Error::invalid("This kind of entry is unknown."));
    }
    let answer = set(client, json!({ "create": { "new": entry } }), "notCreated", "new").await?;
    id(answer.pointer("/created/new/id")).ok_or_else(|| Error::internal("The server didn't add the entry."))
}

pub async fn update_entry(client: &Client, id: &str, patch: Map<String, Value>) -> Result<()> {
    if !valid_id(id) {
        return Err(Error::invalid("This entry doesn't exist."));
    }
    let patch = writable(patch);
    if patch.contains_key("kind") {
        return Err(Error::invalid("The kind of an entry can't change."));
    }
    set(client, json!({ "update": { id: patch } }), "notUpdated", id).await.map(|_| ())
}

/// Deletes an entry; a relationship takes its mirror along.
pub async fn destroy_entry(client: &Client, id: &str) -> Result<()> {
    if !valid_id(id) {
        return Err(Error::invalid("This entry doesn't exist."));
    }
    set(client, json!({ "destroy": [id] }), "notDestroyed", id).await.map(|_| ())
}

/// A mail with a contact, for the history; the id is the server's.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContactMail {
    pub id: String,
    pub subject: Option<String>,
    pub from_name: Option<String>,
    pub from_email: Option<String>,
    pub received_at: String,
    pub preview: Option<String>,
}

pub fn parse_mail(value: &Value) -> Option<ContactMail> {
    let from = value.get("from").and_then(Value::as_array).and_then(|from| from.first());
    Some(ContactMail {
        id: id(value.get("id"))?,
        subject: line(value.get("subject"), 300),
        from_name: from.and_then(|from| line(from.get("name"), 200)),
        from_email: from.and_then(|from| line(from.get("email"), 320)),
        received_at: stamp(value.get("receivedAt"))?,
        preview: line(value.get("preview"), 300),
    })
}

/// The mail filter of a contact's history: any address of the card, not in junk or trash.
pub fn mails_query(account: &str, contact: &str, skip_mailboxes: &[String], position: usize) -> Value {
    let mut conditions = vec![json!({ "uwuContact": contact })];
    if !skip_mailboxes.is_empty() {
        conditions.push(json!({ "inMailboxOtherThan": skip_mailboxes }));
    }
    json!({
        "accountId": account,
        "filter": { "operator": "AND", "conditions": conditions },
        "sort": [{ "property": "receivedAt", "isAscending": false }],
        "position": position,
        "limit": MAILS_PER_PAGE,
        "collapseThreads": false,
        "calculateTotal": true,
    })
}

/// One page of the mail with a contact, newest first, and whether there is more.
pub async fn contact_mails(client: &Client, contact: &str, position: usize) -> Result<(Vec<ContactMail>, bool)> {
    require(client)?;
    let account = client.session.account_id.clone();
    // A filter can't take a back-reference, so the junk and trash ids come first.
    let boxes =
        call(client, vec![("Mailbox/get", json!({ "accountId": account, "ids": null, "properties": ["id", "role"] }))])
            .await?;
    let skip: Vec<String> = boxes[0]
        .get("list")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|mailbox| matches!(mailbox.get("role").and_then(Value::as_str), Some("junk" | "trash")))
        .filter_map(|mailbox| id(mailbox.get("id")))
        .collect();
    let answers = call(
        client,
        vec![
            ("Email/query", mails_query(&account, contact, &skip, position)),
            (
                "Email/get",
                json!({ "accountId": account,
                        "#ids": { "resultOf": "0", "name": "Email/query", "path": "/ids" },
                        "properties": ["id", "subject", "from", "receivedAt", "preview"] }),
            ),
        ],
    )
    .await?;
    let found = answers[0].get("ids").and_then(Value::as_array).map_or(0, Vec::len);
    let total = answers[0].get("total").and_then(Value::as_u64).unwrap_or(0) as usize;
    let mails: Vec<ContactMail> = answers[1]
        .get("list")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .take(MAILS_PER_PAGE)
        .filter_map(parse_mail)
        .collect();
    Ok((mails, position + found < total))
}

/// The card as a vCard file, as the server keeps it.
pub async fn vcard_download(client: &Client, blob_id: &str, name: &str) -> Result<Vec<u8>> {
    require(client)?;
    if !valid_id(blob_id) || !blob_id.starts_with('V') {
        return Err(Error::invalid("This contact has no vCard to export."));
    }
    client.download(blob_id, name, "text/vcard").await
}

/// The calendars activities and reminders go to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrmSettings {
    pub activities_calendar: String,
    pub reminders_calendar: String,
}

/// `"auto"`, `"off"` or a calendar id (the server's); anything else is `"auto"`.
pub fn calendar_choice(value: Option<&Value>) -> String {
    id(value).unwrap_or_else(|| "auto".into())
}

pub fn parse_settings(values: &Map<String, Value>) -> PrmSettings {
    PrmSettings {
        activities_calendar: calendar_choice(values.get(SETTING_ACTIVITIES)),
        reminders_calendar: calendar_choice(values.get(SETTING_REMINDERS)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_reaches_prm_2_and_entries_only() {
        use crate::jmap::page_method_allowed;
        for method in ["PrmChannel/set", "PrmMessage/query", "Prm/capture", "Prm/checkIn"] {
            assert!(page_method_allowed(&PAGE, method), "{method}");
        }
        for method in
            ["Email/get", "UserSettings/set", "ContactCard/set", "ContactEntry/set", "Prm/", "PrmChannel/get/x"]
        {
            assert!(!page_method_allowed(&PAGE, method), "{method}");
        }
    }

    #[test]
    fn reads_entries_with_bounds() {
        let note = parse_entry(&json!({
            "id": "y7", "kind": "note", "contactIds": ["k42", "k43"], "title": "  Job\u{7}  ",
            "text": "Zeile 1\nZeile 2\u{1b}", "date": "2026-12-01", "pinned": true, "relation": "friend",
            "createdAt": "2026-12-01T18:02:11Z"
        }))
        .unwrap();
        assert_eq!(note["contactIds"], json!(["k42"]), "a note belongs to one contact");
        assert_eq!(note["title"], "Job");
        assert_eq!(note["text"], "Zeile 1\nZeile 2");
        assert_eq!(note["pinned"], true);
        assert!(note.get("relation").is_none(), "other kinds' properties go");

        let long = "x".repeat(20_000);
        let note = parse_entry(&json!({ "id": "y8", "kind": "note", "contactIds": ["k1"], "text": long })).unwrap();
        assert_eq!(note["text"].as_str().unwrap().chars().count(), 10_000);
        let task = parse_entry(&json!({ "id": "y9", "kind": "task", "contactIds": ["k1"], "text": long })).unwrap();
        assert_eq!(task["text"].as_str().unwrap().chars().count(), 2000);

        let activity = parse_entry(&json!({
            "id": "y12", "kind": "activity", "contactIds": ["k42", "k17", "k42"], "title": "Kaffee",
            "date": "2026-11-28", "time": "25:00", "durationMinutes": 5000
        }))
        .unwrap();
        assert_eq!(activity["contactIds"], json!(["k42", "k17"]));
        assert_eq!(activity["time"], Value::Null);
        assert_eq!(activity["durationMinutes"], Value::Null);
    }

    #[test]
    fn skips_what_it_cannot_show() {
        assert!(parse_entry(&json!({ "id": "y1", "kind": "journal", "contactIds": ["k1"] })).is_none());
        assert!(parse_entry(&json!({ "id": "", "kind": "note", "contactIds": ["k1"] })).is_none());
        assert!(parse_entry(&json!({ "id": "y1", "kind": "note", "contactIds": [] })).is_none());
        let debt = |amount: Value, direction: &str| {
            parse_entry(&json!({ "id": "y1", "kind": "debt", "contactIds": ["k1"],
                                 "direction": direction, "amount": amount }))
        };
        assert!(debt(json!({ "amount": "35.00", "currency": "EUR" }), "owesMe").is_some());
        assert!(debt(json!({ "amount": "35.00", "currency": "EUR" }), "maybe").is_none());
        assert!(debt(json!({ "amount": "-3", "currency": "EUR" }), "iOwe").is_none());
        assert!(debt(json!({ "amount": "3.12345", "currency": "EUR" }), "iOwe").is_none());
        assert!(debt(json!({ "amount": "3.", "currency": "EUR" }), "iOwe").is_none());
        assert!(debt(json!({ "amount": "3", "currency": "eur" }), "iOwe").is_none());
        assert!(
            parse_entry(&json!({ "id": "y1", "kind": "relationship", "contactIds": ["k1"], "relation": "friend" }))
                .is_none(),
            "a relationship names someone"
        );
    }

    #[test]
    fn unknown_values_fall_back() {
        let pet = parse_entry(&json!({ "id": "y1", "kind": "pet", "contactIds": ["k1"], "name": "Mochi",
                                       "species": "dragon", "date": "2021-13-02" }))
        .unwrap();
        assert_eq!(pet["species"], "other");
        assert_eq!(pet["date"], Value::Null);
        let related = parse_entry(&json!({ "id": "y2", "kind": "relationship", "contactIds": ["k1"],
                                           "relation": "nemesis", "relatedContactId": "k2", "pairId": "y3" }))
        .unwrap();
        assert_eq!(related["relation"], "other");
        assert_eq!(related["pairId"], "y3");
        let gift = parse_entry(&json!({ "id": "y4", "kind": "gift", "contactIds": ["k1"], "title": "Kurs",
                                        "direction": "idea", "url": "javascript:alert(1)",
                                        "price": { "amount": "49.00", "currency": "EUR" } }))
        .unwrap();
        assert_eq!(gift["url"], Value::Null);
        assert_eq!(gift["price"], json!({ "amount": "49.00", "currency": "EUR" }));
        let reminder = parse_entry(&json!({ "id": "y5", "kind": "reminder", "contactIds": ["k1"], "title": "Anrufen",
                                            "date": "2027-02-14", "repeat": { "frequency": "year", "interval": 1 } }))
        .unwrap();
        assert_eq!(reminder["repeat"], json!({ "frequency": "year", "interval": 1 }));
        assert_eq!(reminder["emailAlert"], false);
    }

    #[test]
    fn bounds_the_private_card_properties() {
        let mut card = json!({
            "uwuFavorite": "yes", "uwuArchived": true,
            "uwuTags": ["Uni", " Uni ", "", 5, "x".repeat(80)],
            "uwuStayInTouchDays": 9000,
            "uwuHowMet": { "date": "2019-05", "context": "Ersti-Woche", "introducedBy": null, "introducedByName": "Tom" },
            "uwuFood": "vegetarisch\nkeine Nüsse",
            "uwuLastContact": { "date": "2026-11-28", "source": "pigeon" },
            "uwuStayInTouchDue": "2026-12-28",
            "uwuVcardBlobId": "Vk42",
        });
        let card = card.as_object_mut().unwrap();
        bound_card(card);
        assert!(!card.contains_key("uwuFavorite"));
        assert_eq!(card["uwuArchived"], true);
        assert_eq!(card["uwuTags"].as_array().unwrap().len(), 2);
        assert_eq!(card["uwuTags"][1].as_str().unwrap().chars().count(), 64);
        assert_eq!(card["uwuStayInTouchDays"], Value::Null);
        assert_eq!(card["uwuHowMet"]["date"], "2019-05");
        assert_eq!(card["uwuLastContact"], Value::Null);
        assert_eq!(card["uwuStayInTouchDue"], "2026-12-28");
        let mut empty = json!({ "uwuHowMet": { "date": "soon" } });
        bound_card(empty.as_object_mut().unwrap());
        assert_eq!(empty["uwuHowMet"], Value::Null);
    }

    #[test]
    fn builds_the_history_query() {
        let query = mails_query("a1", "k42", &["m3".into(), "m7".into()], 50);
        assert_eq!(
            query["filter"],
            json!({ "operator": "AND", "conditions": [{ "uwuContact": "k42" }, { "inMailboxOtherThan": ["m3", "m7"] }] })
        );
        assert_eq!(query["position"], 50);
        assert_eq!(query["limit"], 50);
        assert_eq!(query["collapseThreads"], false);
        let mail = parse_mail(&json!({ "id": "e1", "subject": "Hallo", "receivedAt": "2026-11-28T10:00:00Z",
                                       "from": [{ "name": "Lena", "email": "lena@example.com" }] }))
        .unwrap();
        assert_eq!(mail.from_email.as_deref(), Some("lena@example.com"));
        assert!(parse_mail(&json!({ "id": "e1" })).is_none());
    }

    #[test]
    fn writes_leave_server_properties_out() {
        let entry = json!({ "kind": "note", "id": "y1", "pairId": "y2", "text": "Hi" });
        let written = writable(entry.as_object().unwrap().clone());
        assert_eq!(Value::Object(written), json!({ "kind": "note", "text": "Hi" }));
        assert!(is_card_prop("uwuTags") && is_card_prop("uwuHowMet/context") && !is_card_prop("name"));
    }

    #[test]
    fn reads_the_calendar_choices() {
        let mut values = Map::new();
        values.insert(SETTING_ACTIVITIES.into(), json!("c12"));
        values.insert(SETTING_REMINDERS.into(), json!(5));
        let settings = parse_settings(&values);
        assert_eq!(settings.activities_calendar, "c12");
        assert_eq!(settings.reminders_calendar, "auto");
    }

    #[test]
    fn refusals_say_what_went_wrong() {
        assert_eq!(refusal(&json!({ "type": "overQuota" })).code, ErrorCode::Forbidden);
        assert_eq!(refusal(&json!({ "type": "invalidProperties" })).code, ErrorCode::InvalidInput);
        assert_eq!(refusal(&json!({ "type": "notFound" })).code, ErrorCode::NotFound);
    }
}
