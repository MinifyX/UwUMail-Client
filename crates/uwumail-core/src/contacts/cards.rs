//! Contact cards (JSContact, RFC 9553) as the contacts view works with them, and back: the
//! record the view shows ([`to_contact_record`]), a new card from the editor
//! ([`card_from_input`]) and the patch that turns a card into what the editor saved
//! ([`patch_from_input`]). The same as apps/desktop/src/backend/contacts.ts.
//!
//! The editor shows a part of a card. Saving sends a patch of just that part, and entries the
//! editor knows (an email, a phone number) keep what it doesn't show, like labels and preferences,
//! so a card a phone made over CardDAV comes back with everything it had.

use std::collections::HashSet;

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Number, Value, json};

use crate::birthdays::{BirthdayReminder, normalize_reminders, same_reminders};

type Json = Map<String, Value>;

/// Where an email address, phone number or postal address belongs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ContactKind {
    Home,
    Work,
    Other,
}

/// A phone's kind: a [`ContactKind`], or mobile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PhoneKind {
    Home,
    Work,
    Other,
    Mobile,
}

impl From<ContactKind> for PhoneKind {
    fn from(kind: ContactKind) -> Self {
        match kind {
            ContactKind::Home => PhoneKind::Home,
            ContactKind::Work => PhoneKind::Work,
            ContactKind::Other => PhoneKind::Other,
        }
    }
}

/// One entry of a contact; `id` is the entry's key in the card, empty for a new one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContactEmail {
    pub id: String,
    pub address: String,
    pub kind: ContactKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContactPhone {
    pub id: String,
    pub number: String,
    pub kind: PhoneKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContactPostal {
    pub id: String,
    pub street: String,
    pub postcode: String,
    pub locality: String,
    pub region: String,
    pub country: String,
    pub kind: ContactKind,
}

/// A contact as the contacts view shows it: the parts of the card the editor knows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContactRecord {
    pub id: String,
    pub account_id: String,
    pub address_book_id: String,
    /// The name to show: the full name, else given and surname, else the organization or the email.
    pub display_name: String,
    pub given: String,
    pub surname: String,
    pub organization: String,
    pub title: String,
    pub emails: Vec<ContactEmail>,
    pub phones: Vec<ContactPhone>,
    pub addresses: Vec<ContactPostal>,
    /// "YYYY-MM-DD", or "--MM-DD" when the year isn't known.
    pub birthday: Option<String>,
    /// The wedding anniversary, the same way.
    #[serde(default)]
    pub anniversary: Option<String>,
    /// Reminders of the birthday and anniversary; none by default.
    #[serde(default)]
    pub reminders: Vec<BirthdayReminder>,
    pub note: String,
    /// A picture to show (a `data:` URL).
    pub photo: Option<String>,
    /// Microsoft or Google keep a photo for this contact apart from it.
    #[serde(default, skip_serializing_if = "is_false")]
    pub remote_photo: bool,
    /// A group rather than a person; groups are shown but not edited.
    pub is_group: bool,
    /// The vCard fields of the PRM; left out without `urn:uwumail:jmap:prm`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<ContactProfile>,
    /// The own private PRM part of the card; left out without `urn:uwumail:jmap:prm`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prm: Option<ContactPrm>,
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// The PRM's fields that live in the vCard (shared with whoever shares the address book).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContactProfile {
    pub nicknames: Vec<String>,
    pub pronouns: Option<String>,
    pub social_profiles: Vec<SocialProfile>,
    pub websites: Vec<String>,
    pub department: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SocialProfile {
    pub service: String,
    pub user: String,
    pub uri: String,
}

/// How we met: each part optional; `introduced_by` (a card) and `introduced_by_name` exclude
/// each other.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HowMet {
    pub date: Option<String>,
    pub context: Option<String>,
    pub introduced_by: Option<String>,
    pub introduced_by_name: Option<String>,
}

/// Where the last contact was seen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LastContactSource {
    Mail,
    Event,
    Activity,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LastContact {
    pub date: String,
    pub source: LastContactSource,
}

/// What only the own account sees of a card (`uwu*`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContactPrm {
    pub favorite: bool,
    pub archived: bool,
    pub tags: Vec<String>,
    /// Days between contacts the person wants; `None` when off.
    pub stay_in_touch_days: Option<f64>,
    pub how_met: Option<HowMet>,
    pub food: Option<String>,
    /// Set by the server from mail, events and activities.
    pub last_contact: Option<LastContact>,
    /// "YYYY-MM-DD" when the next contact is due; `None` without stay-in-touch.
    pub stay_in_touch_due: Option<String>,
    pub vcard_blob_id: Option<String>,
}

/// The private part the editor writes (tags, how met, food).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContactPrivateInput {
    pub tags: Vec<String>,
    pub how_met: Option<HowMet>,
    pub food: Option<String>,
}

/// What the contact editor saves. Entries keep their `id` so what the editor doesn't show stays.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContactInput {
    pub address_book_id: String,
    pub given: String,
    pub surname: String,
    pub organization: String,
    pub title: String,
    pub emails: Vec<ContactEmail>,
    pub phones: Vec<ContactPhone>,
    pub addresses: Vec<ContactPostal>,
    /// Left as it was when `birthday_changed` is false.
    pub birthday: Option<String>,
    pub birthday_changed: bool,
    /// Left as it was when `anniversary_changed` is false.
    #[serde(default)]
    pub anniversary: Option<String>,
    #[serde(default)]
    pub anniversary_changed: bool,
    /// Left as they were when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reminders: Option<Vec<BirthdayReminder>>,
    pub note: String,
    /// A new picture (a `data:` URL), `Some(None)` (null) to remove it, `None` (left out) to
    /// leave it as it is.
    #[serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    pub photo: Option<Option<String>>,
    /// Left as they were when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<ContactProfile>,
    /// Left as it was when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prm: Option<ContactPrivateInput>,
}

/// A field that is there, even as null: `Some(None)`; a missing one stays `None` (`default`).
fn present<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Option<String>>, D::Error> {
    Option::<String>::deserialize(deserializer).map(Some)
}

// ------------------------------------------------------------------------------------------------
// Helpers with JavaScript's meaning

/// Whitespace as JavaScript's `trim` sees it.
fn is_js_space(c: char) -> bool {
    (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}'
}

fn trim(text: &str) -> &str {
    text.trim_matches(is_js_space)
}

/// The first `units` UTF-16 code units, as JavaScript's `slice(0, units)`.
fn slice_utf16(text: &str, units: usize) -> String {
    let mut out = String::new();
    let mut used = 0;
    for c in text.chars() {
        used += c.len_utf16();
        if used > units {
            break;
        }
        out.push(c);
    }
    out
}

/// A number as JavaScript's `String(number)` writes it.
fn number_text(number: &Number) -> String {
    if let Some(int) = number.as_i64() {
        return int.to_string();
    }
    if let Some(int) = number.as_u64() {
        return int.to_string();
    }
    number.as_f64().map(|float| float.to_string()).unwrap_or_default()
}

fn pad_start(text: String, width: usize) -> String {
    let len = text.encode_utf16().count();
    if len >= width { text } else { "0".repeat(width - len) + &text }
}

/// JavaScript truthiness.
fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64().is_some_and(|n| n != 0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

fn text(value: Option<&Value>) -> String {
    value.and_then(Value::as_str).unwrap_or_default().to_string()
}

fn nullable_text(value: Option<&Value>) -> Option<String> {
    value.and_then(Value::as_str).filter(|text| !text.is_empty()).map(String::from)
}

fn is_true(value: Option<&Value>) -> bool {
    value == Some(&Value::Bool(true))
}

fn is_str(value: Option<&Value>, wanted: &str) -> bool {
    value.and_then(Value::as_str) == Some(wanted)
}

/// The entries of a map that are objects themselves.
fn entries(value: Option<&Value>) -> Vec<(&String, &Json)> {
    value
        .and_then(Value::as_object)
        .map(|map| map.iter().filter_map(|(key, entry)| Some((key, entry.as_object()?))).collect())
        .unwrap_or_default()
}

// ------------------------------------------------------------------------------------------------
// Reading

fn kind_of(entry: &Json) -> ContactKind {
    let contexts = entry.get("contexts").and_then(Value::as_object);
    let context = |key: &str| is_true(contexts.and_then(|contexts| contexts.get(key)));
    if context("work") {
        ContactKind::Work
    } else if context("private") {
        ContactKind::Home
    } else {
        ContactKind::Other
    }
}

fn phone_kind_of(entry: &Json) -> PhoneKind {
    let features = entry.get("features").and_then(Value::as_object);
    if is_true(features.and_then(|features| features.get("mobile"))) {
        PhoneKind::Mobile
    } else {
        kind_of(entry).into()
    }
}

/// Address component kinds that make up the street line, in JSContact's words.
const STREET_KINDS: [&str; 12] = [
    "name",
    "number",
    "block",
    "building",
    "floor",
    "apartment",
    "room",
    "extension",
    "direction",
    "subdistrict",
    "district",
    "postOfficeBox",
];

/// The components with a value, separators left out: (kind, value).
fn components(value: Option<&Value>) -> Vec<(String, String)> {
    let Some(list) = value.and_then(Value::as_array) else {
        return Vec::new();
    };
    list.iter()
        .filter_map(Value::as_object)
        .map(|part| (text(part.get("kind")), text(part.get("value"))))
        .filter(|(kind, value)| kind != "separator" && !value.is_empty())
        .collect()
}

fn join_of(parts: &[(String, String)], wanted: impl Fn(&str) -> bool) -> String {
    parts.iter().filter(|(kind, _)| wanted(kind)).map(|(_, value)| value.as_str()).collect::<Vec<_>>().join(" ")
}

fn to_postal(id: &str, entry: &Json) -> ContactPostal {
    let parts = components(entry.get("components"));
    let of = |kind: &str| join_of(&parts, |part| part == kind);
    ContactPostal {
        id: id.to_string(),
        // Without components, the whole address is in `full`.
        street: if parts.is_empty() {
            text(entry.get("full"))
        } else {
            join_of(&parts, |kind| STREET_KINDS.contains(&kind))
        },
        postcode: of("postcode"),
        locality: of("locality"),
        region: of("region"),
        country: of("country"),
        kind: kind_of(entry),
    }
}

fn two(value: Option<&Value>) -> String {
    match value {
        Some(Value::Number(number)) => pad_start(number_text(number), 2),
        _ => String::new(),
    }
}

/// The card's date of a kind ("birth", "wedding") and its key; one without a year is "--MM-DD"
/// (also Apple's year 1604 and a year 0, which say "no year").
fn date_of(card: &Json, kind: &str) -> Option<(String, String)> {
    for (key, entry) in entries(card.get("anniversaries")) {
        let Some(date) = entry.get("date").and_then(Value::as_object).filter(|_| is_str(entry.get("kind"), kind))
        else {
            continue;
        };
        if let Some(utc) = date.get("utc").and_then(Value::as_str) {
            return Some((key.clone(), slice_utf16(utc, 10)));
        }
        if !date.get("month").is_some_and(Value::is_number) || !date.get("day").is_some_and(Value::is_number) {
            continue;
        }
        let year = match date.get("year") {
            Some(Value::Number(year)) if year.as_f64().is_some_and(|year| year != 0.0 && year != 1604.0) => {
                pad_start(number_text(year), 4)
            }
            _ => "-".to_string(),
        };
        return Some((key.clone(), format!("{year}-{}-{}", two(date.get("month")), two(date.get("day")))));
    }
    None
}

/// `HH:MM`, 00:00 to 23:59.
fn is_time(time: &str) -> bool {
    let bytes = time.as_bytes();
    bytes.len() == 5
        && bytes[2] == b':'
        && matches!((bytes[0], bytes[1]), (b'0' | b'1', b'0'..=b'9') | (b'2', b'0'..=b'3'))
        && (b'0'..=b'5').contains(&bytes[3])
        && bytes[4].is_ascii_digit()
}

/// The card's birthday reminders (a UwUMail server's `uwuReminders`), the ones that make sense.
fn reminders_of(card: &Json) -> Vec<BirthdayReminder> {
    let Some(list) = card.get("uwuReminders").and_then(Value::as_array) else {
        return Vec::new();
    };
    let reminders: Vec<BirthdayReminder> = list
        .iter()
        .filter_map(Value::as_object)
        .filter_map(|entry| {
            let days = entry.get("daysBefore")?.as_f64()?;
            let time = entry.get("time")?.as_str()?;
            (days.fract() == 0.0 && (0.0..=28.0).contains(&days) && is_time(time))
                .then(|| BirthdayReminder { days_before: days as i64, time: time.to_string() })
        })
        .collect();
    normalize_reminders(&reminders)
}

/// The first entry of a map and the text of its `field`: (key, text).
fn first_text(map: Option<&Value>, field: &str) -> Option<(String, String)> {
    entries(map).first().map(|(key, entry)| (key.to_string(), text(entry.get(field))))
}

/// Given and surname of a card, and its full name; a card with only a full name has it split at
/// its last space.
fn name_parts(card: &Json) -> (String, String, String) {
    let name = card.get("name").and_then(Value::as_object);
    let parts = components(name.and_then(|name| name.get("components")));
    let full = trim(&text(name.and_then(|name| name.get("full")))).to_string();
    if parts.is_empty() && !full.is_empty() {
        return match full.rfind(' ') {
            None => (full.clone(), String::new(), full),
            Some(space) => (full[..space].to_string(), full[space + 1..].to_string(), full.clone()),
        };
    }
    (join_of(&parts, |kind| kind == "given"), join_of(&parts, |kind| kind == "surname"), full)
}

fn is_data_image(uri: &str) -> bool {
    uri.get(..11).is_some_and(|start| start.eq_ignore_ascii_case("data:image/"))
}

/// The card's picture and its key in `media`: the first photo inside the card.
fn photo_entry(card: &Json) -> Option<(String, String)> {
    entries(card.get("media")).into_iter().find_map(|(key, entry)| {
        let uri = text(entry.get("uri"));
        // Only pictures inside the card: a link elsewhere would tell that site who looks at the
        // contact.
        (is_str(entry.get("kind"), "photo") && is_data_image(&uri)).then(|| (key.clone(), uri))
    })
}

/// The media type of a `data:` URL, lower case.
fn data_media_type(uri: &str) -> Option<String> {
    let rest = uri.get(..5).filter(|start| start.eq_ignore_ascii_case("data:")).map(|_| &uri[5..])?;
    let token = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '+' | '-');
    let main = rest.find(|c: char| !token(c)).unwrap_or(rest.len());
    if main == 0 || !rest[main..].starts_with('/') {
        return None;
    }
    let sub = &rest[main + 1..];
    let end = sub.find(|c: char| !token(c)).unwrap_or(sub.len());
    if end == 0 || !matches!(sub[end..].chars().next(), Some(';' | ',')) {
        return None;
    }
    Some(rest[..main + 1 + end].to_ascii_lowercase())
}

/// A media entry for a picture the editor made; what the card's old entry said besides stays.
fn photo_media(uri: &str, before: Option<&Json>) -> Value {
    let mut next = before.cloned().unwrap_or_default();
    next.insert("kind".into(), json!("photo"));
    next.insert("uri".into(), json!(uri));
    match data_media_type(uri) {
        Some(media_type) => next.insert("mediaType".into(), json!(media_type)),
        None => next.remove("mediaType"),
    };
    Value::Object(next)
}

/// Puts the editor's picture into the card: it replaces the photo the app showed, and every other
/// photo goes, so no older one wins elsewhere. Media that aren't photos (logos, sounds) stay.
/// `None` removes the photos; for Microsoft and Google, whose photo lives apart from the card
/// (`uwuRemotePhoto`), the engine takes `media: null` as "remove the photo".
fn photo_patch(patch: &mut Json, card: &Json, photo: Option<&str>) {
    let photos: Vec<(&String, &Json)> =
        entries(card.get("media")).into_iter().filter(|(_, entry)| is_str(entry.get("kind"), "photo")).collect();
    let shown = photo_entry(card);
    let Some(photo) = photo else {
        for (key, _) in &photos {
            patch.insert(format!("media/{key}"), Value::Null);
        }
        if photos.is_empty() && is_true(card.get("uwuRemotePhoto")) {
            patch.insert("media".into(), Value::Null);
        }
        return;
    };
    if shown.as_ref().is_some_and(|(_, uri)| uri == photo) && photos.len() == 1 {
        return;
    }
    let replaced = match &shown {
        Some((shown_key, _)) => photos.iter().find(|(key, _)| *key == shown_key),
        None => photos.first(),
    };
    for (key, _) in &photos {
        if replaced.is_none_or(|(replaced, _)| replaced != key) {
            patch.insert(format!("media/{key}"), Value::Null);
        }
    }
    if let Some((key, entry)) = replaced {
        patch.insert(format!("media/{key}"), photo_media(photo, Some(*entry)));
    } else if let Some(media) = card.get("media").and_then(Value::as_object) {
        let key = free_key(&mut media.keys().cloned().collect(), "p");
        patch.insert(format!("media/{key}"), photo_media(photo, None));
    } else {
        patch.insert("media".into(), json!({ "p1": photo_media(photo, None) }));
    }
}

/// The record the contacts view shows of a card (with the app's ids in `id` and
/// `addressBookIds`).
pub fn to_contact_record(card: &Json, account_id: &str) -> ContactRecord {
    let (given, surname, full) = name_parts(card);
    let organization = first_text(card.get("organizations"), "name").map(|(_, name)| name).unwrap_or_default();
    let emails: Vec<ContactEmail> = entries(card.get("emails"))
        .into_iter()
        .map(|(id, entry)| ContactEmail { id: id.clone(), address: text(entry.get("address")), kind: kind_of(entry) })
        .collect();
    let names = [given.as_str(), surname.as_str()].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>();
    let display_name = [full.clone(), names.join(" "), organization.clone()]
        .into_iter()
        .find(|name| !name.is_empty())
        .or_else(|| emails.first().map(|email| email.address.clone()))
        .unwrap_or_default();
    let address_book_id = card
        .get("addressBookIds")
        .and_then(Value::as_object)
        .and_then(|books| books.iter().find(|(_, on)| truthy(on)).map(|(id, _)| id.clone()))
        .unwrap_or_default();
    let prm = card.contains_key("uwuFavorite");
    ContactRecord {
        id: text(card.get("id")),
        account_id: account_id.to_string(),
        address_book_id,
        display_name,
        given,
        surname,
        organization,
        title: first_text(card.get("titles"), "name").map(|(_, title)| title).unwrap_or_default(),
        emails,
        phones: entries(card.get("phones"))
            .into_iter()
            .map(|(id, entry)| ContactPhone {
                id: id.clone(),
                number: text(entry.get("number")),
                kind: phone_kind_of(entry),
            })
            .collect(),
        addresses: entries(card.get("addresses")).into_iter().map(|(id, entry)| to_postal(id, entry)).collect(),
        birthday: date_of(card, "birth").map(|(_, date)| date),
        anniversary: date_of(card, "wedding").map(|(_, date)| date),
        reminders: reminders_of(card),
        note: first_text(card.get("notes"), "note").map(|(_, note)| note).unwrap_or_default(),
        photo: photo_entry(card).map(|(_, uri)| uri),
        remote_photo: is_true(card.get("uwuRemotePhoto")),
        is_group: is_str(card.get("kind"), "group"),
        // The engine asks for the PRM's properties only where the server has them.
        profile: prm.then(|| profile_of(card)),
        prm: prm.then(|| prm_of(card)),
    }
}

fn first_organization(card: &Json) -> Option<(&String, &Json)> {
    entries(card.get("organizations")).into_iter().next()
}

fn profile_of(card: &Json) -> ContactProfile {
    let units = first_organization(card).and_then(|(_, organization)| organization.get("units"));
    let speak = card.get("speakToAs").and_then(Value::as_object);
    ContactProfile {
        nicknames: entries(card.get("nicknames"))
            .into_iter()
            .map(|(_, entry)| text(entry.get("name")))
            .filter(|name| !name.is_empty())
            .collect(),
        pronouns: entries(speak.and_then(|speak| speak.get("pronouns")))
            .first()
            .and_then(|(_, entry)| nullable_text(entry.get("pronouns"))),
        social_profiles: entries(card.get("onlineServices"))
            .into_iter()
            .map(|(_, entry)| SocialProfile {
                service: text(entry.get("service")),
                user: text(entry.get("user")),
                uri: text(entry.get("uri")),
            })
            .collect(),
        websites: entries(card.get("links"))
            .into_iter()
            .map(|(_, entry)| text(entry.get("uri")))
            .filter(|uri| !uri.is_empty())
            .collect(),
        department: units
            .and_then(Value::as_array)
            .and_then(|units| units.first())
            .and_then(Value::as_object)
            .and_then(|unit| nullable_text(unit.get("name"))),
    }
}

fn how_met_of(value: Option<&Value>) -> Option<HowMet> {
    let value = value?.as_object()?;
    Some(HowMet {
        date: nullable_text(value.get("date")),
        context: nullable_text(value.get("context")),
        introduced_by: nullable_text(value.get("introducedBy")),
        introduced_by_name: nullable_text(value.get("introducedByName")),
    })
}

fn prm_of(card: &Json) -> ContactPrm {
    let last = card.get("uwuLastContact").and_then(Value::as_object);
    let last_contact = last.and_then(|last| {
        let source = match last.get("source").and_then(Value::as_str)? {
            "mail" => LastContactSource::Mail,
            "event" => LastContactSource::Event,
            "activity" => LastContactSource::Activity,
            _ => return None,
        };
        Some(LastContact { date: last.get("date")?.as_str()?.to_string(), source })
    });
    ContactPrm {
        favorite: is_true(card.get("uwuFavorite")),
        archived: is_true(card.get("uwuArchived")),
        tags: card
            .get("uwuTags")
            .and_then(Value::as_array)
            .map(|tags| tags.iter().filter_map(Value::as_str).map(String::from).collect())
            .unwrap_or_default(),
        stay_in_touch_days: card.get("uwuStayInTouchDays").and_then(Value::as_f64),
        how_met: how_met_of(card.get("uwuHowMet")),
        food: nullable_text(card.get("uwuFood")),
        last_contact,
        stay_in_touch_due: nullable_text(card.get("uwuStayInTouchDue")),
        vcard_blob_id: nullable_text(card.get("uwuVcardBlobId")),
    }
}

/// The tags as the server takes them: trimmed, without empty ones or doubles, at most 50.
pub fn clean_tags(tags: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    tags.iter()
        .map(|tag| slice_utf16(trim(tag), 64))
        .filter(|tag| !tag.is_empty() && seen.insert(tag.clone()))
        .take(50)
        .collect()
}

/// How we met as the server takes it: `None` when nothing is said, one introducer at most.
pub fn clean_how_met(how_met: Option<&HowMet>) -> Option<HowMet> {
    let how_met = how_met?;
    let trimmed =
        |value: &Option<String>| value.as_deref().map(trim).filter(|value| !value.is_empty()).map(String::from);
    let introduced_by = how_met.introduced_by.clone().filter(|by| !by.is_empty());
    let clean = HowMet {
        date: trimmed(&how_met.date),
        context: trimmed(&how_met.context),
        introduced_by_name: if introduced_by.is_some() { None } else { trimmed(&how_met.introduced_by_name) },
        introduced_by,
    };
    (clean.date.is_some()
        || clean.context.is_some()
        || clean.introduced_by.is_some()
        || clean.introduced_by_name.is_some())
    .then_some(clean)
}

// ------------------------------------------------------------------------------------------------
// Writing

fn contexts_for(kind: ContactKind) -> Option<Value> {
    match kind {
        ContactKind::Work => Some(json!({ "work": true })),
        ContactKind::Home => Some(json!({ "private": true })),
        ContactKind::Other => None,
    }
}

/// An entry with a new kind; what else it had stays.
fn with_kind(entry: &Json, kind: ContactKind) -> Json {
    let mut next = entry.clone();
    match contexts_for(kind) {
        Some(contexts) => next.insert("contexts".into(), contexts),
        None => next.remove("contexts"),
    };
    next
}

fn free_key(taken: &mut HashSet<String>, prefix: &str) -> String {
    (1..)
        .map(|n| format!("{prefix}{n}"))
        .find(|key| !taken.contains(key))
        .inspect(|key| {
            taken.insert(key.clone());
        })
        .unwrap_or_default()
}

/// A map of entries from the editor's list: known ones from the card with the changes, new ones
/// fresh.
fn entry_map<T>(
    original: Option<&Value>,
    list: &[T],
    prefix: &str,
    id: impl Fn(&T) -> &str,
    keep: impl Fn(&T) -> bool,
    change: impl Fn(Option<&Json>, &T) -> Json,
) -> Option<Json> {
    let before: Map<String, Value> =
        entries(original).into_iter().map(|(key, entry)| (key.clone(), Value::Object(entry.clone()))).collect();
    let mut taken: HashSet<String> = before.keys().cloned().collect();
    let mut out = Json::new();
    for item in list.iter().filter(|item| keep(item)) {
        let existing = Some(id(item)).filter(|id| !id.is_empty()).and_then(|id| before.get(id)?.as_object());
        let key = if existing.is_some() { id(item).to_string() } else { free_key(&mut taken, prefix) };
        out.insert(key, Value::Object(change(existing, item)));
    }
    (!out.is_empty()).then_some(out)
}

fn email_entries(original: Option<&Value>, list: &[ContactEmail]) -> Option<Json> {
    entry_map(
        original,
        list,
        "e",
        |email| email.id.as_str(),
        |email| !trim(&email.address).is_empty(),
        |entry, email| {
            let base = entry.cloned().unwrap_or_default();
            let mut next =
                if entry.is_some() && kind_of(&base) == email.kind { base } else { with_kind(&base, email.kind) };
            next.insert("address".into(), json!(trim(&email.address)));
            next
        },
    )
}

fn phone_entries(original: Option<&Value>, list: &[ContactPhone]) -> Option<Json> {
    entry_map(
        original,
        list,
        "p",
        |phone| phone.id.as_str(),
        |phone| !trim(&phone.number).is_empty(),
        |entry, phone| {
            let base = entry.cloned().unwrap_or_default();
            let mut next = base.clone();
            if entry.is_none() || phone_kind_of(&base) != phone.kind {
                let mut features = base.get("features").and_then(Value::as_object).cloned().unwrap_or_default();
                let kind = match phone.kind {
                    PhoneKind::Mobile => None,
                    PhoneKind::Home => Some(ContactKind::Home),
                    PhoneKind::Work => Some(ContactKind::Work),
                    PhoneKind::Other => Some(ContactKind::Other),
                };
                match kind {
                    None => {
                        features.insert("mobile".into(), Value::Bool(true));
                        next.insert("features".into(), Value::Object(features));
                    }
                    Some(kind) => {
                        features.remove("mobile");
                        if features.is_empty() {
                            next.remove("features");
                        } else {
                            next.insert("features".into(), Value::Object(features));
                        }
                        next = with_kind(&next, kind);
                    }
                }
            }
            next.insert("number".into(), json!(trim(&phone.number)));
            next
        },
    )
}

fn postal_fields(postal: &ContactPostal) -> [&str; 5] {
    [&postal.street, &postal.postcode, &postal.locality, &postal.region, &postal.country]
}

fn postal_entries(original: Option<&Value>, list: &[ContactPostal]) -> Option<Json> {
    entry_map(
        original,
        list,
        "a",
        |postal| postal.id.as_str(),
        |postal| postal_fields(postal).iter().any(|value| !trim(value).is_empty()),
        |entry, postal| {
            let Some(entry) = entry else {
                let mut fresh = Json::new();
                if let Some(contexts) = contexts_for(postal.kind) {
                    fresh.insert("contexts".into(), contexts);
                }
                fresh.extend(parts(postal));
                return fresh;
            };
            let was = to_postal(&postal.id, entry);
            let same = postal_fields(&was).iter().zip(postal_fields(postal)).all(|(was, now)| *was == trim(now));
            let mut next = if was.kind == postal.kind { entry.clone() } else { with_kind(entry, postal.kind) };
            if same {
                return next;
            }
            for key in ["full", "isOrdered", "defaultSeparator"] {
                next.remove(key);
            }
            next.extend(parts(postal));
            next
        },
    )
}

fn parts(postal: &ContactPostal) -> Json {
    let list: Vec<Value> = ["name", "postcode", "locality", "region", "country"]
        .into_iter()
        .zip(postal_fields(postal))
        .map(|(kind, value)| (kind, trim(value)))
        .filter(|(_, value)| !value.is_empty())
        .map(|(kind, value)| json!({ "kind": kind, "value": value }))
        .collect();
    let mut out = Json::new();
    out.insert("components".into(), Value::Array(list));
    out
}

/// The order name components are written in when the editor makes the name anew.
const NAME_ORDER: [&str; 7] = ["title", "given", "given2", "surname", "surname2", "generation", "credential"];

fn name_for(original: Option<&Value>, given: &str, surname: &str, fallback: &str) -> Value {
    let mut name = original.and_then(Value::as_object).cloned().unwrap_or_default();
    let mut list: Vec<Value> = name
        .get("components")
        .and_then(Value::as_array)
        .map(|components| {
            components
                .iter()
                .filter(|part| part.is_object())
                .filter(|part| {
                    !matches!(part.get("kind").and_then(Value::as_str), Some("given" | "surname" | "separator"))
                })
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    if !given.is_empty() {
        list.push(json!({ "kind": "given", "value": given }));
    }
    if !surname.is_empty() {
        list.push(json!({ "kind": "surname", "value": surname }));
    }
    let rank = |part: &Value| {
        let kind = text(part.get("kind"));
        NAME_ORDER.iter().position(|known| *known == kind).unwrap_or(NAME_ORDER.len())
    };
    list.sort_by_key(rank);
    name.remove("isOrdered");
    name.remove("defaultSeparator");
    // vCard needs a full name (FN); it follows the parts, or what else names the contact.
    let full = list.iter().map(|part| text(part.get("value"))).filter(|value| !value.is_empty()).collect::<Vec<_>>();
    let full = if full.is_empty() { fallback.to_string() } else { full.join(" ") };
    if list.is_empty() {
        name.remove("components");
    } else {
        name.insert("components".into(), Value::Array(list));
    }
    name.insert("full".into(), json!(full));
    Value::Object(name)
}

/// A JSContact `PartialDate` of "YYYY-MM-DD" or "--MM-DD".
fn birthday_date(date: &str) -> Option<Value> {
    let (year, rest) = match date.strip_prefix("--") {
        Some(rest) => (None, rest),
        None => {
            let year = date.get(..4).filter(|year| year.bytes().all(|b| b.is_ascii_digit()))?;
            (Some(year), date.get(4..)?.strip_prefix('-')?)
        }
    };
    let bytes = rest.as_bytes();
    let shape = bytes.len() == 5 && bytes[2] == b'-' && [0, 1, 3, 4].iter().all(|&i| bytes[i].is_ascii_digit());
    if !shape {
        return None;
    }
    let mut out = Json::new();
    out.insert("@type".into(), json!("PartialDate"));
    if let Some(year) = year {
        out.insert("year".into(), json!(year.parse::<u32>().ok()?));
    }
    out.insert("month".into(), json!(rest[..2].parse::<u32>().ok()?));
    out.insert("day".into(), json!(rest[3..].parse::<u32>().ok()?));
    Some(Value::Object(out))
}

/// A single text entry (organization, title, note): changed in place, added or removed.
fn single_text(patch: &mut Json, card: &Json, property: &str, field: &str, value: &str, prefix: &str) {
    let first = first_text(card.get(property), field);
    let wanted = trim(value);
    if first.as_ref().map(|(_, value)| value.as_str()).unwrap_or_default() == wanted {
        return;
    }
    match first {
        Some((key, _)) if !wanted.is_empty() => {
            patch.insert(format!("{property}/{key}/{field}"), json!(wanted));
        }
        Some((key, _)) => {
            patch.insert(format!("{property}/{key}"), Value::Null);
        }
        None if card.get(property).is_some_and(Value::is_object) => {
            patch.insert(format!("{property}/{prefix}1"), json!({ field: wanted }));
        }
        None => {
            patch.insert(property.into(), json!({ format!("{prefix}1"): { field: wanted } }));
        }
    }
}

/// What names a contact when it has no name: its organization or its first address.
fn fallback_name(input: &ContactInput) -> String {
    let organization = trim(&input.organization);
    if !organization.is_empty() {
        return organization.to_string();
    }
    input
        .emails
        .iter()
        .map(|email| trim(&email.address))
        .find(|address| !address.is_empty())
        .unwrap_or_default()
        .to_string()
}

/// A new card from the editor.
pub fn card_from_input(input: &ContactInput) -> Json {
    let given = trim(&input.given);
    let surname = trim(&input.surname);
    let mut card = Json::new();
    card.insert("@type".into(), json!("Card"));
    card.insert("version".into(), json!("1.0"));
    card.insert("kind".into(), json!("individual"));
    card.insert("addressBookIds".into(), json!({ input.address_book_id.clone(): true }));
    card.insert("name".into(), name_for(None, given, surname, &fallback_name(input)));
    let empty = Json::new();
    let mut patch = Json::new();
    single_text(&mut patch, &empty, "organizations", "name", &input.organization, "o");
    single_text(&mut patch, &empty, "titles", "name", &input.title, "t");
    single_text(&mut patch, &empty, "notes", "note", &input.note, "n");
    card.extend(patch);
    for (property, entries) in [
        ("emails", email_entries(None, &input.emails)),
        ("phones", phone_entries(None, &input.phones)),
        ("addresses", postal_entries(None, &input.addresses)),
    ] {
        if let Some(entries) = entries {
            card.insert(property.into(), Value::Object(entries));
        }
    }
    let date = |value: &Option<String>| value.as_deref().filter(|value| !value.is_empty()).and_then(birthday_date);
    let birthday = date(&input.birthday);
    let anniversary = date(&input.anniversary);
    if birthday.is_some() || anniversary.is_some() {
        let mut dates = Json::new();
        if let Some(date) = birthday {
            dates.insert("b1".into(), json!({ "kind": "birth", "date": date }));
        }
        if let Some(date) = anniversary {
            dates.insert("w1".into(), json!({ "kind": "wedding", "date": date }));
        }
        card.insert("anniversaries".into(), Value::Object(dates));
    }
    if let Some(reminders) = input.reminders.as_ref().filter(|reminders| !reminders.is_empty()) {
        card.insert("uwuReminders".into(), json!(normalize_reminders(reminders)));
    }
    if let Some(Some(photo)) = &input.photo
        && !photo.is_empty()
    {
        card.insert("media".into(), json!({ "p1": photo_media(photo, None) }));
    }
    if let Some(profile) = &input.profile {
        let mut patch = Json::new();
        if let Some(organizations) = card.get("organizations").filter(|value| value.is_object()) {
            patch.insert("organizations".into(), organizations.clone());
        }
        profile_patch(&mut patch, &empty, profile);
        card.extend(patch.into_iter().filter(|(_, value)| !value.is_null()));
    }
    if let Some(prm) = &input.prm {
        card.extend(private_patch(&empty, prm));
    }
    card
}

/// A map key as a JSON pointer segment of a patch.
fn segment(key: &str) -> String {
    key.replace('~', "~0").replace('/', "~1")
}

/// `{prefix}1`, `{prefix}2` … for the entries, or null for none.
fn numbered(prefix: &str, list: Vec<Value>) -> Value {
    if list.is_empty() {
        return Value::Null;
    }
    Value::Object(
        list.into_iter().enumerate().map(|(index, entry)| (format!("{prefix}{}", index + 1), entry)).collect(),
    )
}

/// The vCard fields of the PRM into a create (`card` is empty) or a patch of `card`.
fn profile_patch(patch: &mut Json, card: &Json, profile: &ContactProfile) {
    let before = profile_of(card);
    let nicknames: Vec<String> =
        profile.nicknames.iter().map(|name| trim(name).to_string()).filter(|name| !name.is_empty()).collect();
    if nicknames != before.nicknames {
        patch.insert("nicknames".into(), numbered("n", nicknames.iter().map(|name| json!({ "name": name })).collect()));
    }
    let pronouns = profile.pronouns.as_deref().map(trim).filter(|pronouns| !pronouns.is_empty());
    if pronouns != before.pronouns.as_deref() {
        let map = pronouns.map(|pronouns| json!({ "p1": { "pronouns": pronouns } })).unwrap_or(Value::Null);
        if card.get("speakToAs").is_some_and(Value::is_object) {
            patch.insert("speakToAs/pronouns".into(), map);
        } else if !map.is_null() {
            patch.insert("speakToAs".into(), json!({ "pronouns": map }));
        }
    }
    let social: Vec<SocialProfile> = profile
        .social_profiles
        .iter()
        .map(|entry| SocialProfile {
            service: trim(&entry.service).to_string(),
            user: trim(&entry.user).to_string(),
            uri: trim(&entry.uri).to_string(),
        })
        .filter(|entry| !entry.user.is_empty() || !entry.uri.is_empty())
        .collect();
    if social != before.social_profiles {
        let list = social
            .iter()
            .map(|entry| {
                let fields = [("service", &entry.service), ("user", &entry.user), ("uri", &entry.uri)];
                Value::Object(
                    fields
                        .into_iter()
                        .filter(|(_, value)| !value.is_empty())
                        .map(|(key, value)| (key.to_string(), json!(value)))
                        .collect(),
                )
            })
            .collect();
        patch.insert("onlineServices".into(), numbered("s", list));
    }
    let websites: Vec<String> =
        profile.websites.iter().map(|uri| trim(uri).to_string()).filter(|uri| !uri.is_empty()).collect();
    if websites != before.websites {
        patch.insert("links".into(), numbered("l", websites.iter().map(|uri| json!({ "uri": uri })).collect()));
    }
    let department = profile.department.as_deref().map(trim).filter(|department| !department.is_empty());
    if department != before.department.as_deref() {
        let units = department.map(|name| json!([{ "name": name }])).unwrap_or(Value::Null);
        let organization = first_organization(card).map(|(key, _)| format!("organizations/{}", segment(key)));
        if let Some(organizations) = patch.get_mut("organizations").and_then(Value::as_object_mut) {
            // The organization is new in this patch too.
            if let Some(first) = organizations.values_mut().next().and_then(Value::as_object_mut) {
                first.insert("units".into(), units);
            }
        } else if let Some(key) = organization {
            match patch.get_mut(&key) {
                Some(Value::Object(entry)) => {
                    entry.insert("units".into(), units);
                }
                Some(Value::Null) => {
                    if !units.is_null() {
                        patch.insert(key, json!({ "units": units }));
                    }
                }
                _ => {
                    patch.insert(format!("{key}/units"), units);
                }
            }
        } else if !units.is_null() {
            patch.insert("organizations".into(), json!({ "o1": { "units": units } }));
        }
    }
}

/// The `uwu*` keys the editor changed; an empty card for a new one.
fn private_patch(card: &Json, wanted: &ContactPrivateInput) -> Json {
    let mut patch = Json::new();
    let tags = json!(clean_tags(&wanted.tags));
    let had = card.get("uwuTags").filter(|tags| tags.is_array()).cloned().unwrap_or_else(|| json!([]));
    if tags != had {
        patch.insert("uwuTags".into(), tags);
    }
    let how_met = clean_how_met(wanted.how_met.as_ref());
    if how_met != how_met_of(card.get("uwuHowMet")) {
        patch.insert("uwuHowMet".into(), json!(how_met));
    }
    let food = wanted.food.as_deref().map(trim).filter(|food| !food.is_empty());
    if food.map(String::from) != nullable_text(card.get("uwuFood")) {
        patch.insert("uwuFood".into(), json!(food));
    }
    patch
}

/// The patch that turns `card` into what the editor saved; only what changed is in it.
pub fn patch_from_input(card: &Json, input: &ContactInput) -> Json {
    let before = to_contact_record(card, "");
    let mut patch = Json::new();
    let given = trim(&input.given);
    let surname = trim(&input.surname);
    if given != before.given || surname != before.surname {
        patch.insert("name".into(), name_for(card.get("name"), given, surname, &fallback_name(input)));
    }
    single_text(&mut patch, card, "organizations", "name", &input.organization, "o");
    single_text(&mut patch, card, "titles", "name", &input.title, "t");
    single_text(&mut patch, card, "notes", "note", &input.note, "n");
    for (property, next) in [
        ("emails", email_entries(card.get("emails"), &input.emails)),
        ("phones", phone_entries(card.get("phones"), &input.phones)),
        ("addresses", postal_entries(card.get("addresses"), &input.addresses)),
    ] {
        let next = next.map(Value::Object).unwrap_or(Value::Null);
        let current = card.get(property).filter(|value| value.as_object().is_some_and(|map| !map.is_empty()));
        if Some(&next) != current && !(next.is_null() && current.is_none()) {
            patch.insert(property.into(), next);
        }
    }
    let mut taken: HashSet<String> = card
        .get("anniversaries")
        .and_then(Value::as_object)
        .map(|map| map.keys().cloned().collect())
        .unwrap_or_default();
    let had_dates = !taken.is_empty();
    let mut date_patch = |patch: &mut Json, kind: &str, wanted: Option<&str>, prefix: &str| {
        let current = date_of(card, kind);
        let date = wanted.filter(|wanted| !wanted.is_empty()).and_then(birthday_date);
        match (current, date) {
            (Some((key, _)), Some(date)) => {
                patch.insert(format!("anniversaries/{key}/date"), date);
            }
            (Some((key, _)), None) => {
                patch.insert(format!("anniversaries/{key}"), Value::Null);
            }
            (None, Some(date)) if had_dates => {
                let key = free_key(&mut taken, prefix);
                patch.insert(format!("anniversaries/{key}"), json!({ "kind": kind, "date": date }));
            }
            (None, Some(date)) => {
                // Both new at once go into one new map.
                let key = free_key(&mut taken, prefix);
                let whole = patch.entry("anniversaries").or_insert_with(|| json!({}));
                if let Some(whole) = whole.as_object_mut() {
                    whole.insert(key, json!({ "kind": kind, "date": date }));
                }
            }
            (None, None) => {}
        }
    };
    if input.birthday_changed && input.birthday != before.birthday {
        date_patch(&mut patch, "birth", input.birthday.as_deref(), "b");
    }
    if input.anniversary_changed && input.anniversary != before.anniversary {
        date_patch(&mut patch, "wedding", input.anniversary.as_deref(), "w");
    }
    if let Some(reminders) = &input.reminders
        && !same_reminders(reminders, &before.reminders)
    {
        let value = if reminders.is_empty() { Value::Null } else { json!(normalize_reminders(reminders)) };
        patch.insert("uwuReminders".into(), value);
    }
    if !input.address_book_id.is_empty() && input.address_book_id != before.address_book_id {
        patch.insert("addressBookIds".into(), json!({ input.address_book_id.clone(): true }));
    }
    if let Some(photo) = &input.photo {
        photo_patch(&mut patch, card, photo.as_deref());
    }
    if let Some(profile) = &input.profile {
        profile_patch(&mut patch, card, profile);
    }
    if let Some(prm) = &input.prm {
        patch.extend(private_patch(card, prm));
    }
    patch
}

#[cfg(test)]
mod tests {
    use super::*;

    fn object(value: Value) -> Json {
        value.as_object().cloned().unwrap()
    }

    /// The card the tests start from, with `patch` on top (a null takes a property away).
    fn card(patch: Value) -> Json {
        let mut card = object(json!({
            "id": "k1",
            "addressBookIds": { "b1": true },
            "kind": "individual",
            "name": {
                "components": [{ "kind": "given", "value": "Mina" }, { "kind": "surname", "value": "Sommer" }],
                "full": "Mina Sommer",
            },
            "emails": { "e1": { "address": "mina@example.org", "contexts": { "private": true }, "pref": 1, "label": "kept" } },
            "phones": { "p1": { "number": "+49 30 5550123", "features": { "mobile": true, "voice": true } } },
            "organizations": { "o1": { "name": "Nyu & Co" } },
        }));
        for (key, value) in object(patch) {
            if value.is_null() {
                card.remove(&key);
            } else {
                card.insert(key, value);
            }
        }
        card
    }

    fn base() -> Json {
        card(json!({}))
    }

    fn input_of(from: &Json) -> ContactInput {
        let record = to_contact_record(from, "a");
        ContactInput {
            address_book_id: record.address_book_id,
            given: record.given,
            surname: record.surname,
            organization: record.organization,
            title: record.title,
            emails: record.emails,
            phones: record.phones,
            addresses: record.addresses,
            birthday: record.birthday,
            birthday_changed: false,
            anniversary: None,
            anniversary_changed: false,
            reminders: None,
            note: record.note,
            photo: None,
            profile: None,
            prm: None,
        }
    }

    fn input(change: impl FnOnce(&mut ContactInput)) -> ContactInput {
        let mut input = input_of(&base());
        change(&mut input);
        input
    }

    fn reminder(days_before: i64) -> BirthdayReminder {
        BirthdayReminder { days_before, time: "09:00".into() }
    }

    // describe("reading cards")

    #[test]
    fn reads_the_parts_the_view_shows() {
        let record = to_contact_record(
            &card(json!({
                "titles": { "t1": { "name": "Baker" } },
                "notes": { "n1": { "note": "Likes rye" } },
                "addresses": { "a1": {
                    "contexts": { "work": true },
                    "components": [
                        { "kind": "name", "value": "Musterweg" },
                        { "kind": "separator", "value": " " },
                        { "kind": "number", "value": "5" },
                        { "kind": "postcode", "value": "12345" },
                        { "kind": "locality", "value": "Musterstadt" },
                        { "kind": "country", "value": "Germany" },
                    ],
                } },
                "anniversaries": { "b1": { "kind": "birth", "date": { "@type": "PartialDate", "year": 1996, "month": 4, "day": 12 } } },
            })),
            "a",
        );
        assert_eq!(
            (record.id.as_str(), record.account_id.as_str(), record.address_book_id.as_str()),
            ("k1", "a", "b1")
        );
        assert_eq!(record.display_name, "Mina Sommer");
        assert_eq!((record.given.as_str(), record.surname.as_str()), ("Mina", "Sommer"));
        assert_eq!((record.organization.as_str(), record.title.as_str()), ("Nyu & Co", "Baker"));
        assert_eq!(record.note, "Likes rye");
        assert_eq!(record.birthday.as_deref(), Some("1996-04-12"));
        assert_eq!(
            record.emails,
            [ContactEmail { id: "e1".into(), address: "mina@example.org".into(), kind: ContactKind::Home }]
        );
        assert_eq!(
            record.phones,
            [ContactPhone { id: "p1".into(), number: "+49 30 5550123".into(), kind: PhoneKind::Mobile }]
        );
        assert_eq!(
            record.addresses,
            [ContactPostal {
                id: "a1".into(),
                street: "Musterweg 5".into(),
                postcode: "12345".into(),
                locality: "Musterstadt".into(),
                region: String::new(),
                country: "Germany".into(),
                kind: ContactKind::Work,
            }]
        );
        assert!(!record.is_group);
    }

    #[test]
    fn splits_a_full_name_without_parts_at_its_last_space() {
        let record = to_contact_record(&card(json!({ "name": { "full": "Anna Lena Beispiel" } })), "a");
        assert_eq!((record.given.as_str(), record.surname.as_str()), ("Anna Lena", "Beispiel"));
    }

    #[test]
    fn names_a_contact_without_a_name_by_its_company_then_its_address() {
        assert_eq!(to_contact_record(&card(json!({ "name": null })), "a").display_name, "Nyu & Co");
        assert_eq!(
            to_contact_record(&card(json!({ "name": null, "organizations": null })), "a").display_name,
            "mina@example.org"
        );
    }

    #[test]
    fn reads_apples_year_1604_and_a_year_0_as_no_year() {
        for year in [1604, 0] {
            let dated = card(json!({
                "anniversaries": { "k": { "kind": "birth", "date": { "@type": "PartialDate", "year": year, "month": 4, "day": 12 } } },
            }));
            assert_eq!(to_contact_record(&dated, "a").birthday.as_deref(), Some("--04-12"));
        }
    }

    #[test]
    fn reads_a_birthday_without_a_year() {
        let record = to_contact_record(
            &card(
                json!({ "anniversaries": { "x": { "kind": "birth", "date": { "@type": "PartialDate", "month": 9, "day": 30 } } } }),
            ),
            "a",
        );
        assert_eq!(record.birthday.as_deref(), Some("--09-30"));
    }

    #[test]
    fn shows_only_photos_inside_the_card_never_links_to_other_sites() {
        let inside = "data:image/png;base64,iVBORw0KGgo=";
        let photo = |uri: &str| {
            to_contact_record(&card(json!({ "media": { "m1": { "kind": "photo", "uri": uri } } })), "a").photo
        };
        assert_eq!(photo(inside).as_deref(), Some(inside));
        assert_eq!(photo("https://tracker.example/me.png"), None);
    }

    // describe("writing cards")

    #[test]
    fn makes_a_new_card_with_a_full_name_vcard_can_use() {
        let created = card_from_input(&input(|input| {
            input.emails = vec![
                ContactEmail { id: String::new(), address: " neu@example.org ".into(), kind: ContactKind::Work },
                ContactEmail { id: String::new(), address: String::new(), kind: ContactKind::Other },
            ];
            input.phones = vec![];
            input.birthday = Some("--09-30".into());
        }));
        assert_eq!(created["@type"], json!("Card"));
        assert_eq!(created["addressBookIds"], json!({ "b1": true }));
        assert_eq!(created["name"]["full"], json!("Mina Sommer"));
        assert_eq!(created["organizations"], json!({ "o1": { "name": "Nyu & Co" } }));
        assert_eq!(created["emails"], json!({ "e1": { "address": "neu@example.org", "contexts": { "work": true } } }));
        assert_eq!(
            created["anniversaries"],
            json!({ "b1": { "kind": "birth", "date": { "@type": "PartialDate", "month": 9, "day": 30 } } })
        );
        assert!(!created.contains_key("phones"));
    }

    #[test]
    fn names_a_card_without_a_name_by_its_company() {
        let created = card_from_input(&input(|input| {
            input.given = String::new();
            input.surname = String::new();
        }));
        assert_eq!(created["name"], json!({ "full": "Nyu & Co" }));
    }

    #[test]
    fn sends_nothing_when_nothing_changed() {
        assert_eq!(patch_from_input(&base(), &input(|_| {})), Json::new());
    }

    #[test]
    fn keeps_what_the_editor_doesnt_show_when_an_entry_changes() {
        let patch = patch_from_input(
            &base(),
            &input(|input| {
                input.emails =
                    vec![ContactEmail { id: "e1".into(), address: "mina@example.net".into(), kind: ContactKind::Home }]
            }),
        );
        assert_eq!(
            Value::Object(patch),
            json!({ "emails": { "e1": { "address": "mina@example.net", "contexts": { "private": true }, "pref": 1, "label": "kept" } } })
        );
    }

    #[test]
    fn keeps_other_phone_features_when_the_kind_changes() {
        let patch = patch_from_input(
            &base(),
            &input(|input| {
                input.phones =
                    vec![ContactPhone { id: "p1".into(), number: "+49 30 5550123".into(), kind: PhoneKind::Work }]
            }),
        );
        assert_eq!(
            Value::Object(patch),
            json!({ "phones": { "p1": { "number": "+49 30 5550123", "features": { "voice": true }, "contexts": { "work": true } } } })
        );
    }

    #[test]
    fn changes_removes_and_adds_single_entries_with_patches() {
        let patch = |change: fn(&mut ContactInput)| Value::Object(patch_from_input(&base(), &input(change)));
        assert_eq!(
            patch(|input| input.organization = "Nyu GmbH".into()),
            json!({ "organizations/o1/name": "Nyu GmbH" })
        );
        assert_eq!(patch(|input| input.organization = String::new()), json!({ "organizations/o1": null }));
        assert_eq!(patch(|input| input.note = "New".into()), json!({ "notes": { "n1": { "note": "New" } } }));
    }

    #[test]
    fn rebuilds_the_name_and_keeps_its_other_parts() {
        let with_title = card(json!({
            "name": {
                "components": [
                    { "kind": "title", "value": "Dr." },
                    { "kind": "given", "value": "Mina" },
                    { "kind": "surname", "value": "Sommer" },
                ],
                "full": "Dr. Mina Sommer",
            },
        }));
        assert_eq!(
            Value::Object(patch_from_input(&with_title, &input(|input| input.surname = "Winter".into()))),
            json!({ "name": {
                "components": [
                    { "kind": "title", "value": "Dr." },
                    { "kind": "given", "value": "Mina" },
                    { "kind": "surname", "value": "Winter" },
                ],
                "full": "Dr. Mina Winter",
            } })
        );
    }

    #[test]
    fn changes_the_birthday_only_when_the_editor_touched_it() {
        let born = card(
            json!({ "anniversaries": { "x": { "kind": "birth", "date": { "@type": "PartialDate", "month": 1, "day": 2 } } } }),
        );
        let from = input_of(&born);
        let patch = |birthday: Option<&str>, changed: bool| {
            let input =
                ContactInput { birthday: birthday.map(String::from), birthday_changed: changed, ..from.clone() };
            Value::Object(patch_from_input(&born, &input))
        };
        assert_eq!(patch(Some("2000-01-02"), false), json!({}));
        assert_eq!(
            patch(Some("2000-01-02"), true),
            json!({ "anniversaries/x/date": { "@type": "PartialDate", "year": 2000, "month": 1, "day": 2 } })
        );
        assert_eq!(patch(None, true), json!({ "anniversaries/x": null }));
    }

    #[test]
    fn reads_and_writes_the_wedding_anniversary_next_to_the_birthday() {
        let wed = card(json!({
            "anniversaries": {
                "b": { "kind": "birth", "date": { "@type": "PartialDate", "month": 2, "day": 29 } },
                "w": { "kind": "wedding", "date": { "@type": "Timestamp", "utc": "2021-06-12T00:00:00Z" } },
            },
        }));
        let record = to_contact_record(&wed, "a");
        assert_eq!(record.birthday.as_deref(), Some("--02-29"));
        assert_eq!(record.anniversary.as_deref(), Some("2021-06-12"));
        let from = ContactInput { anniversary: record.anniversary.clone(), ..input_of(&wed) };
        let patch = |anniversary: Option<&str>, changed: bool| {
            let input = ContactInput {
                anniversary: anniversary.map(String::from),
                anniversary_changed: changed,
                ..from.clone()
            };
            Value::Object(patch_from_input(&wed, &input))
        };
        assert_eq!(patch(Some("2022-06-12"), false), json!({}));
        assert_eq!(
            patch(Some("--06-12"), true),
            json!({ "anniversaries/w/date": { "@type": "PartialDate", "month": 6, "day": 12 } })
        );
        assert_eq!(patch(None, true), json!({ "anniversaries/w": null }));
        // Both new on a card without dates: one new map, no overlapping paths.
        let both = input(|input| {
            input.birthday = Some("--04-12".into());
            input.birthday_changed = true;
            input.anniversary = Some("2021-06-12".into());
            input.anniversary_changed = true;
        });
        assert_eq!(
            Value::Object(patch_from_input(&base(), &both)),
            json!({ "anniversaries": {
                "b1": { "kind": "birth", "date": { "@type": "PartialDate", "month": 4, "day": 12 } },
                "w1": { "kind": "wedding", "date": { "@type": "PartialDate", "year": 2021, "month": 6, "day": 12 } },
            } })
        );
        let created = card_from_input(&input(|input| {
            input.birthday = Some("1996-04-12".into());
            input.anniversary = Some("--06-12".into());
        }));
        assert_eq!(
            created["anniversaries"],
            json!({
                "b1": { "kind": "birth", "date": { "@type": "PartialDate", "year": 1996, "month": 4, "day": 12 } },
                "w1": { "kind": "wedding", "date": { "@type": "PartialDate", "month": 6, "day": 12 } },
            })
        );
    }

    #[test]
    fn keeps_birthday_reminders_in_uwu_reminders_off_by_default() {
        assert_eq!(to_contact_record(&base(), "a").reminders, Vec::<BirthdayReminder>::new());
        assert!(!card_from_input(&input(|_| {})).contains_key("uwuReminders"));
        let (week, day) = (reminder(7), reminder(0));
        let reminded = card(
            json!({ "uwuReminders": [week.clone(), day.clone(), { "daysBefore": 99, "time": "25:00" }, "kaputt"] }),
        );
        assert_eq!(to_contact_record(&reminded, "a").reminders, [day.clone(), week.clone()]);
        let from = ContactInput { reminders: Some(vec![day.clone(), week.clone()]), ..input_of(&reminded) };
        let patch = |reminders: Option<Vec<BirthdayReminder>>| {
            Value::Object(patch_from_input(&reminded, &ContactInput { reminders, ..from.clone() }))
        };
        assert_eq!(patch(Some(vec![week.clone(), day.clone()])), json!({}));
        assert_eq!(patch(Some(vec![day.clone()])), json!({ "uwuReminders": [day.clone()] }));
        assert_eq!(patch(Some(vec![])), json!({ "uwuReminders": null }));
        assert_eq!(patch(None), json!({}));
        let created = card_from_input(&input(|input| input.reminders = Some(vec![week.clone(), day.clone()])));
        assert_eq!(created["uwuReminders"], json!([day, week]));
    }

    #[test]
    fn moves_a_card_to_another_address_book() {
        assert_eq!(
            Value::Object(patch_from_input(&base(), &input(|input| input.address_book_id = "b2".into()))),
            json!({ "addressBookIds": { "b2": true } })
        );
    }

    // describe("contact photos")

    const PHOTO: &str = "data:image/jpeg;base64,/9j/4AAQ";

    fn with_photo(photo: Option<&str>) -> ContactInput {
        input(|input| input.photo = Some(photo.map(String::from)))
    }

    #[test]
    fn puts_a_new_cards_picture_into_its_media() {
        assert_eq!(
            card_from_input(&with_photo(Some(PHOTO)))["media"],
            json!({ "p1": { "kind": "photo", "uri": PHOTO, "mediaType": "image/jpeg" } })
        );
        assert!(!card_from_input(&with_photo(None)).contains_key("media"));
        assert!(!card_from_input(&input(|_| {})).contains_key("media"));
    }

    #[test]
    fn replaces_the_shown_photo_and_keeps_the_other_media() {
        let with_media = card(json!({
            "media": {
                "logo": { "kind": "logo", "uri": "https://nyu.example/logo.png" },
                "m1": { "kind": "photo", "uri": "data:image/png;base64,iVBORw0KGgo=", "mediaType": "image/png", "pref": 1 },
                "old": { "kind": "photo", "uri": "cid:photo@example.org" },
            },
        }));
        assert_eq!(
            Value::Object(patch_from_input(&with_media, &with_photo(Some(PHOTO)))),
            json!({
                "media/m1": { "kind": "photo", "uri": PHOTO, "mediaType": "image/jpeg", "pref": 1 },
                "media/old": null,
            })
        );
    }

    #[test]
    fn adds_a_photo_next_to_other_media_or_as_the_first_media() {
        let with_logo = card(json!({ "media": { "p1": { "kind": "logo", "uri": "https://nyu.example/logo.png" } } }));
        assert_eq!(
            Value::Object(patch_from_input(&with_logo, &with_photo(Some(PHOTO)))),
            json!({ "media/p2": { "kind": "photo", "uri": PHOTO, "mediaType": "image/jpeg" } })
        );
        assert_eq!(
            Value::Object(patch_from_input(&base(), &with_photo(Some(PHOTO)))),
            json!({ "media": { "p1": { "kind": "photo", "uri": PHOTO, "mediaType": "image/jpeg" } } })
        );
    }

    #[test]
    fn replaces_a_linked_photo_with_the_cropped_one() {
        let linked = card(
            json!({ "media": { "m1": { "kind": "photo", "uri": "https://photos.example/me.png", "mediaType": "image/png" } } }),
        );
        assert_eq!(
            Value::Object(patch_from_input(&linked, &with_photo(Some(PHOTO)))),
            json!({ "media/m1": { "kind": "photo", "uri": PHOTO, "mediaType": "image/jpeg" } })
        );
    }

    #[test]
    fn removes_every_photo_and_nothing_else_when_the_picture_goes() {
        let with_media = card(json!({
            "media": {
                "s1": { "kind": "sound", "uri": "https://nyu.example/name.ogg" },
                "m1": { "kind": "photo", "uri": "data:image/png;base64,iVBORw0KGgo=" },
                "m2": { "kind": "photo", "uri": "cid:photo@example.org" },
            },
        }));
        assert_eq!(
            Value::Object(patch_from_input(&with_media, &with_photo(None))),
            json!({ "media/m1": null, "media/m2": null })
        );
    }

    #[test]
    fn leaves_the_picture_alone_when_the_editor_didnt_touch_it() {
        let inside = "data:image/png;base64,iVBORw0KGgo=";
        let with_picture = card(json!({ "media": { "m1": { "kind": "photo", "uri": inside } } }));
        assert_eq!(patch_from_input(&with_picture, &input(|_| {})), Json::new());
        assert_eq!(patch_from_input(&with_picture, &with_photo(Some(inside))), Json::new());
    }

    #[test]
    fn removes_a_microsoft_or_google_photo_which_lives_apart_from_the_card() {
        let remote = card(json!({ "uwuRemotePhoto": true }));
        assert!(to_contact_record(&remote, "a").remote_photo);
        assert!(!to_contact_record(&base(), "a").remote_photo);
        assert_eq!(Value::Object(patch_from_input(&remote, &with_photo(None))), json!({ "media": null }));
        assert_eq!(patch_from_input(&base(), &with_photo(None)), Json::new());
        assert_eq!(patch_from_input(&remote, &input(|_| {})), Json::new());
    }

    #[test]
    fn media_type_of_a_data_url() {
        assert_eq!(data_media_type("DATA:Image/PNG;base64,x").as_deref(), Some("image/png"));
        assert_eq!(data_media_type("data:image/svg+xml,<svg/>").as_deref(), Some("image/svg+xml"));
        assert_eq!(data_media_type("data:image/png"), None);
        assert_eq!(data_media_type("data:/png;x"), None);
        assert_eq!(data_media_type("https://x.example/a.png"), None);
    }

    // describe("PRM")

    fn prm_card(patch: Value) -> Json {
        let mut prm = object(json!({
            "uwuFavorite": true,
            "uwuArchived": true,
            "uwuTags": ["Family", 7, "Running"],
            "uwuStayInTouchDays": 14,
            "uwuLastContact": { "date": "2026-11-01", "source": "mail" },
            "uwuStayInTouchDue": "2026-11-15",
            "nicknames": { "n1": { "name": "Min" } },
            "speakToAs": { "pronouns": { "p1": { "pronouns": "she/her" } } },
            "onlineServices": { "s1": { "service": "Mastodon", "user": "@mina", "uri": "https://social.example/@mina" } },
            "links": { "l1": { "uri": "https://mina.example" } },
            "organizations": { "o1": { "name": "Nyu & Co", "units": [{ "name": "Design" }] } },
        }));
        prm.extend(object(patch));
        card(Value::Object(prm))
    }

    fn profile(change: impl FnOnce(&mut ContactProfile)) -> ContactProfile {
        let mut profile = to_contact_record(&prm_card(json!({})), "a").profile.unwrap();
        change(&mut profile);
        profile
    }

    fn private(tags: &[&str], food: Option<&str>) -> ContactPrivateInput {
        ContactPrivateInput {
            tags: tags.iter().map(|tag| tag.to_string()).collect(),
            how_met: None,
            food: food.map(String::from),
        }
    }

    #[test]
    fn maps_the_uwu_properties_to_profile_and_prm() {
        let record = to_contact_record(&prm_card(json!({})), "a");
        assert_eq!(
            record.profile,
            Some(ContactProfile {
                nicknames: vec!["Min".into()],
                pronouns: Some("she/her".into()),
                social_profiles: vec![SocialProfile {
                    service: "Mastodon".into(),
                    user: "@mina".into(),
                    uri: "https://social.example/@mina".into(),
                }],
                websites: vec!["https://mina.example".into()],
                department: Some("Design".into()),
            })
        );
        let prm = record.prm.unwrap();
        assert!(prm.favorite && prm.archived);
        assert_eq!(prm.tags, ["Family", "Running"]);
        assert_eq!(prm.stay_in_touch_days, Some(14.0));
        assert_eq!(prm.last_contact, Some(LastContact { date: "2026-11-01".into(), source: LastContactSource::Mail }));
        assert_eq!(prm.stay_in_touch_due.as_deref(), Some("2026-11-15"));
    }

    #[test]
    fn has_no_prm_without_uwu_favorite_and_drops_an_unknown_last_contact_source() {
        let plain = to_contact_record(&card(json!({ "uwuTags": ["x"] })), "a");
        assert_eq!((plain.prm, plain.profile), (None, None));
        let odd =
            to_contact_record(&prm_card(json!({ "uwuLastContact": { "date": "2026-11-01", "source": "sms" } })), "a");
        assert_eq!(odd.prm.unwrap().last_contact, None);
    }

    #[test]
    fn sends_no_patch_when_profile_and_prm_are_unchanged() {
        let clean = prm_card(json!({ "uwuTags": ["Family", "Running"] }));
        let record = to_contact_record(&clean, "a");
        let same = input(|input| {
            input.profile = record.profile.clone();
            input.prm = Some(private(&["Family", "Running"], None));
        });
        assert_eq!(patch_from_input(&clean, &same), Json::new());
    }

    #[test]
    fn patches_only_the_changed_private_fields_with_cleaned_tags() {
        let patch = patch_from_input(
            &prm_card(json!({})),
            &input(|input| input.prm = Some(private(&[" Family ", "Family", "", "Work"], Some(" no nuts ")))),
        );
        assert_eq!(Value::Object(patch), json!({ "uwuTags": ["Family", "Work"], "uwuFood": "no nuts" }));
    }

    #[test]
    fn patches_the_changed_profile_fields_only() {
        let patch = patch_from_input(
            &prm_card(json!({})),
            &input(|input| {
                input.profile = Some(profile(|profile| {
                    profile.nicknames = vec!["Min".into(), "M".into()];
                    profile.pronouns = None;
                    profile.department = Some("Studio".into());
                }))
            }),
        );
        assert_eq!(
            Value::Object(patch),
            json!({
                "nicknames": { "n1": { "name": "Min" }, "n2": { "name": "M" } },
                "speakToAs/pronouns": null,
                "organizations/o1/units": [{ "name": "Studio" }],
            })
        );
    }

    #[test]
    fn creates_a_card_with_profile_and_prm() {
        let created = card_from_input(&input(|input| {
            input.profile = Some(profile(|profile| {
                profile.nicknames = vec!["Min".into()];
                profile.pronouns = Some("she/her".into());
                profile.social_profiles = vec![];
                profile.websites = vec!["https://mina.example".into()];
            }));
            input.prm = Some(private(&["Family"], None));
        }));
        assert_eq!(created["uwuTags"], json!(["Family"]));
        assert_eq!(created["nicknames"], json!({ "n1": { "name": "Min" } }));
        assert_eq!(created["speakToAs"], json!({ "pronouns": { "p1": { "pronouns": "she/her" } } }));
        assert_eq!(created["links"], json!({ "l1": { "uri": "https://mina.example" } }));
        assert_eq!(created["organizations"], json!({ "o1": { "name": "Nyu & Co", "units": [{ "name": "Design" }] } }));
        assert!(!created.contains_key("uwuFood"));
    }

    #[test]
    fn cleans_tags_and_how_met_like_the_server() {
        let tags: Vec<String> = (0..60).map(|n| format!(" t{n} ")).chain(["x".repeat(70)]).collect();
        let clean = clean_tags(&tags);
        assert_eq!((clean.len(), clean[0].as_str()), (50, "t0"));
        assert_eq!(clean_tags(&["y".repeat(70)])[0].len(), 64);
        let how = |by: Option<&str>, name: Option<&str>| HowMet {
            date: Some(" ".into()),
            context: None,
            introduced_by: by.map(String::from),
            introduced_by_name: name.map(String::from),
        };
        assert_eq!(clean_how_met(Some(&how(None, Some("  ")))), None);
        assert_eq!(clean_how_met(Some(&how(Some("k2"), Some("Leni")))).unwrap().introduced_by_name, None);
        assert_eq!(
            clean_how_met(Some(&how(Some(""), Some(" Leni ")))).unwrap().introduced_by_name.as_deref(),
            Some("Leni")
        );
        assert_eq!(clean_how_met(None), None);
    }

    #[test]
    fn records_and_inputs_use_the_pages_wire_format() {
        let record = serde_json::to_value(to_contact_record(&card(json!({ "uwuRemotePhoto": true })), "a")).unwrap();
        assert_eq!(record["displayName"], json!("Mina Sommer"));
        assert_eq!(record["remotePhoto"], json!(true));
        assert_eq!(record["phones"][0]["kind"], json!("mobile"));
        assert!(record.get("prm").is_none() && record["anniversary"].is_null());
        let wire = |photo: Value| {
            let mut value = serde_json::to_value(input(|_| {})).unwrap();
            value["photo"] = photo;
            value
        };
        let left_out = serde_json::to_value(input(|_| {})).unwrap();
        assert!(left_out.get("photo").is_none());
        let parsed: ContactInput = serde_json::from_value(left_out).unwrap();
        assert_eq!(parsed.photo, None);
        let parsed: ContactInput = serde_json::from_value(wire(json!(null))).unwrap();
        assert_eq!(parsed.photo, Some(None));
        let parsed: ContactInput = serde_json::from_value(wire(json!(PHOTO))).unwrap();
        assert_eq!(parsed.photo, Some(Some(PHOTO.into())));
    }
}
