//! The out-of-office reply of a mailbox, wherever its server keeps one: JMAP `VacationResponse`
//! (RFC 8621 §8, UwUMail and other JMAP servers) and Exchange's `GetUserOofSettings` /
//! `SetUserOofSettings` over EWS (Microsoft 365 work accounts and their shared mailboxes, with the
//! `EWS.AccessAsUser.All` permission the sign-in already asks for).
//!
//! The page edits plain text; Exchange keeps HTML, so the text goes there escaped with line
//! breaks and comes back through [`crate::mime::html_to_text`].

use std::time::Duration;

use chrono::{DateTime, NaiveDateTime, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::calendar::xml::{self, Element};
use crate::error::{Error, Result};
use crate::jmap::{Client, set_errors};

/// Where Exchange Online answers EWS.
pub const EWS_URL: &str = "https://outlook.office365.com/EWS/Exchange.asmx";
/// A reply text may be this long; more is refused before it goes anywhere.
pub const MAX_TEXT: usize = 64 * 1024;
const MAX_SUBJECT: usize = 998;
const MAX_ANSWER: usize = 512 * 1024;
const TIMEOUT: Duration = Duration::from_secs(20);

const SOAP: &str = "http://schemas.xmlsoap.org/soap/envelope/";
const TYPES: &str = "http://schemas.microsoft.com/exchange/services/2006/types";
const MESSAGES: &str = "http://schemas.microsoft.com/exchange/services/2006/messages";

/// Who outside the organisation gets Exchange's reply.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Audience {
    None,
    Known,
    All,
}

impl Audience {
    fn ews(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Known => "Known",
            Self::All => "All",
        }
    }
}

/// Exchange's own reply to people outside the organisation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct External {
    pub audience: Audience,
    pub text: String,
}

/// An out-of-office reply as the page shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Vacation {
    pub enabled: bool,
    /// From when and until when it answers (UTC, RFC 3339); open on a side without one.
    pub from: Option<String>,
    pub to: Option<String>,
    /// JMAP only: Exchange sends its reply with the original subject.
    pub subject: Option<String>,
    pub text: String,
    /// Exchange only: `None` from a JMAP server.
    pub external: Option<External>,
}

/// A date as both servers take it, or why not.
fn utc(value: &str) -> Result<String> {
    let invalid = || Error::invalid("This date makes no sense.");
    if value.len() > 40 {
        return Err(invalid());
    }
    let at = DateTime::parse_from_rfc3339(value)
        .map(|at| at.with_timezone(&Utc))
        // Exchange may leave the zone out; its dates are UTC then.
        .or_else(|_| NaiveDateTime::parse_from_str(value, "%Y-%m-%dT%H:%M:%S%.f").map(|at| at.and_utc()))
        .map_err(|_| invalid())?;
    Ok(at.to_rfc3339_opts(SecondsFormat::Secs, true))
}

/// The reply checked and tidied for a server: dates in UTC and in order, texts within size.
pub fn checked(vacation: &Vacation) -> Result<Vacation> {
    let from = vacation.from.as_deref().map(utc).transpose()?;
    let to = vacation.to.as_deref().map(utc).transpose()?;
    if let (Some(from), Some(to)) = (&from, &to)
        && from >= to
    {
        return Err(Error::invalid("The out-of-office reply has to end after it starts."));
    }
    let too_long = |text: &str| text.len() > MAX_TEXT;
    if too_long(&vacation.text) || vacation.external.as_ref().is_some_and(|e| too_long(&e.text)) {
        return Err(Error::invalid("This out-of-office reply is too long."));
    }
    let subject = vacation.subject.as_deref().map(str::trim).filter(|s| !s.is_empty());
    if subject.is_some_and(|s| s.len() > MAX_SUBJECT || s.chars().any(char::is_control)) {
        return Err(Error::invalid("This subject can't be used."));
    }
    Ok(Vacation { from, to, subject: subject.map(String::from), ..vacation.clone() })
}

// JMAP

/// The arguments of `VacationResponse/set` that make the singleton `vacation`.
pub fn jmap_set_arguments(account_id: &str, vacation: &Vacation) -> Value {
    let text = vacation.text.trim_end();
    json!({
        "accountId": account_id,
        "update": { "singleton": {
            "isEnabled": vacation.enabled,
            "fromDate": vacation.from,
            "toDate": vacation.to,
            "subject": vacation.subject,
            "textBody": (!text.is_empty()).then_some(text),
            // The page writes text only; an older HTML reply would win over it in mail clients.
            "htmlBody": null,
        } },
    })
}

/// Reads the singleton out of a `VacationResponse/get` answer.
pub fn jmap_parse(arguments: &Value) -> Result<Vacation> {
    let found = arguments.get("list").and_then(Value::as_array).and_then(|list| list.first());
    let Some(found) = found else { return Ok(Vacation::default()) };
    let text = |key: &str| found.get(key).and_then(Value::as_str).map(String::from);
    let date = |key: &str| text(key).and_then(|value| utc(&value).ok());
    let body = text("textBody")
        .filter(|t| !t.trim().is_empty())
        .or_else(|| text("htmlBody").map(|html| crate::mime::html_to_text(&html).trim().to_string()))
        .unwrap_or_default();
    Ok(Vacation {
        enabled: found.get("isEnabled").and_then(Value::as_bool).unwrap_or(false),
        from: date("fromDate"),
        to: date("toDate"),
        subject: text("subject").filter(|s| !s.is_empty()),
        text: body,
        external: None,
    })
}

pub async fn jmap_load(client: &Client, account_id: &str) -> Result<Vacation> {
    let get = json!({ "accountId": account_id, "ids": ["singleton"] });
    let responses = client.call(vec![("VacationResponse/get", get)]).await?;
    jmap_parse(responses.get(0, "VacationResponse/get").map_err(Error::from)?)
}

pub async fn jmap_save(client: &Client, account_id: &str, vacation: &Vacation) -> Result<Vacation> {
    let get = json!({ "accountId": account_id, "ids": ["singleton"] });
    let responses = client
        .call(vec![("VacationResponse/set", jmap_set_arguments(account_id, vacation)), ("VacationResponse/get", get)])
        .await?;
    let set = responses.get(0, "VacationResponse/set").map_err(Error::from)?;
    if let Some(error) = set_errors(set) {
        return Err(error.into());
    }
    jmap_parse(responses.get(1, "VacationResponse/get").map_err(Error::from)?)
}

// Exchange (EWS)

fn escape(text: &str) -> String {
    xml::escape(text)
}

/// Text as the HTML Exchange keeps: escaped, one `<br>` per line break.
fn text_to_html(text: &str) -> String {
    let lines: Vec<String> = text.trim_end().lines().map(escape).collect();
    format!("<html><body><div>{}</div></body></html>", lines.join("<br>"))
}

fn envelope(body: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<soap:Envelope xmlns:soap="{SOAP}" xmlns:t="{TYPES}" xmlns:m="{MESSAGES}">
  <soap:Header><t:RequestServerVersion Version="Exchange2013"/></soap:Header>
  <soap:Body>{body}</soap:Body>
</soap:Envelope>"#
    )
}

pub fn ews_get_body(email: &str) -> String {
    envelope(&format!(
        "<m:GetUserOofSettingsRequest><t:Mailbox><t:Address>{}</t:Address></t:Mailbox></m:GetUserOofSettingsRequest>",
        escape(email)
    ))
}

/// The request that sets `vacation`, which [`checked`] already looked at.
pub fn ews_set_body(email: &str, vacation: &Vacation) -> Result<String> {
    let state = match (vacation.enabled, &vacation.from, &vacation.to) {
        (false, _, _) => "Disabled",
        (true, None, None) => "Enabled",
        (true, Some(_), Some(_)) => "Scheduled",
        _ => return Err(Error::invalid("Exchange needs both a start and an end for a scheduled reply.")),
    };
    let duration = match (&vacation.from, &vacation.to) {
        (Some(from), Some(to)) => {
            format!("<t:Duration><t:StartTime>{from}</t:StartTime><t:EndTime>{to}</t:EndTime></t:Duration>")
        }
        _ => String::new(),
    };
    let external =
        vacation.external.clone().unwrap_or(External { audience: Audience::All, text: vacation.text.clone() });
    // An empty external text means the same reply for everyone.
    let external_text = if external.text.trim().is_empty() { &vacation.text } else { &external.text };
    Ok(envelope(&format!(
        "<m:SetUserOofSettingsRequest><t:Mailbox><t:Address>{email}</t:Address></t:Mailbox>\
         <t:UserOofSettings><t:OofState>{state}</t:OofState><t:ExternalAudience>{audience}</t:ExternalAudience>{duration}\
         <t:InternalReply><t:Message>{internal}</t:Message></t:InternalReply>\
         <t:ExternalReply><t:Message>{external}</t:Message></t:ExternalReply></t:UserOofSettings>\
         </m:SetUserOofSettingsRequest>",
        email = escape(email),
        audience = external.audience.ews(),
        internal = escape(&text_to_html(&vacation.text)),
        external = escape(&text_to_html(external_text)),
    )))
}

/// Why Exchange refused, if its answer says so: `ResponseClass="Error"` with a `MessageText`.
fn ews_refusal(root: &Element) -> Option<String> {
    let message = root.find(MESSAGES, "ResponseMessage")?;
    if message.attribute("ResponseClass") == Some("Success") {
        return None;
    }
    let text = message.child(MESSAGES, "MessageText").map(Element::trimmed_text).unwrap_or_default();
    let code = message.child(MESSAGES, "ResponseCode").map(Element::trimmed_text).unwrap_or_default();
    Some(format!("Exchange refused the out-of-office reply ({code}): {text}"))
}

fn reply_text(settings: &Element, name: &str) -> String {
    let html = settings.child(TYPES, name).and_then(|reply| reply.child(TYPES, "Message")).map(|m| m.text.as_str());
    html.map(|html| crate::mime::html_to_text(html).trim().to_string()).unwrap_or_default()
}

/// Reads a `GetUserOofSettingsResponse`. `ExternalAudience` sits next to `OofSettings`.
pub fn ews_parse_get(body: &[u8]) -> Result<Vacation> {
    let root = xml::parse(body).map_err(|_| Error::internal("Exchange's answer can't be read."))?;
    if let Some(refusal) = ews_refusal(&root) {
        return Err(Error::internal(refusal));
    }
    let settings =
        root.find(TYPES, "OofSettings").ok_or_else(|| Error::internal("Exchange sent no out-of-office reply."))?;
    let text = |parent: &Element, name: &str| parent.child(TYPES, name).map(|e| e.trimmed_text().to_string());
    let state = text(settings, "OofState").unwrap_or_default();
    let duration = settings.child(TYPES, "Duration");
    let date = |name: &str| duration.and_then(|d| text(d, name)).and_then(|value| utc(&value).ok());
    let scheduled = state == "Scheduled";
    let audience = match text(settings, "ExternalAudience")
        .or_else(|| root.find(MESSAGES, "AllowExternalOof").map(|e| e.trimmed_text().to_string()))
        .as_deref()
    {
        Some("None") => Audience::None,
        Some("Known") => Audience::Known,
        _ => Audience::All,
    };
    let internal = reply_text(settings, "InternalReply");
    let external = reply_text(settings, "ExternalReply");
    Ok(Vacation {
        enabled: state == "Enabled" || scheduled,
        from: if scheduled { date("StartTime") } else { None },
        to: if scheduled { date("EndTime") } else { None },
        subject: None,
        external: Some(External { audience, text: if external == internal { String::new() } else { external } }),
        text: internal,
    })
}

pub fn ews_check_set(body: &[u8]) -> Result<()> {
    let root = xml::parse(body).map_err(|_| Error::internal("Exchange's answer can't be read."))?;
    match ews_refusal(&root) {
        Some(refusal) => Err(Error::internal(refusal)),
        None if root.find(MESSAGES, "ResponseMessage").is_some() => Ok(()),
        None => Err(Error::internal("Exchange's answer can't be read.")),
    }
}

/// Sends one EWS request for `email` with a token for `outlook.office.com`.
pub async fn ews_call(url: &str, email: &str, access_token: &str, body: String) -> Result<Vec<u8>> {
    let http = crate::shared::client().ok_or_else(|| Error::internal("No HTTP client."))?;
    let request = http
        .post(url)
        .bearer_auth(access_token)
        .header("Content-Type", "text/xml; charset=utf-8")
        .header("X-AnchorMailbox", email)
        .body(body);
    let mut response = tokio::time::timeout(TIMEOUT, request.send())
        .await
        .map_err(|_| Error::connection("Exchange didn't answer."))?
        .map_err(|error| Error::connection(format!("Exchange can't be reached: {error}")))?;
    let status = response.status();
    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
        return Err(Error::sign_in_again(
            "Exchange didn't let UwUMail at the out-of-office reply. Signing in again usually helps.",
        ));
    }
    let mut body = Vec::new();
    loop {
        match tokio::time::timeout(TIMEOUT, response.chunk()).await {
            Ok(Ok(Some(chunk))) if body.len() + chunk.len() <= MAX_ANSWER => body.extend_from_slice(&chunk),
            Ok(Ok(Some(_))) => return Err(Error::internal("Exchange's answer is too big.")),
            Ok(Ok(None)) => break,
            _ => return Err(Error::connection("Exchange broke off its answer.")),
        }
    }
    // EWS answers SOAP faults with 500; the body says why.
    if !status.is_success() && status != reqwest::StatusCode::INTERNAL_SERVER_ERROR {
        return Err(Error::connection(format!("Exchange answered {status}.")));
    }
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn away() -> Vacation {
        Vacation {
            enabled: true,
            from: Some("2026-12-20T08:00:00+01:00".into()),
            to: Some("2027-01-06T00:00:00Z".into()),
            subject: Some("  Nicht da ".into()),
            text: "Bin weg <bis> Januar.\nMia".into(),
            external: None,
        }
    }

    #[test]
    fn checks_and_tidies() {
        let tidy = checked(&away()).unwrap();
        assert_eq!(tidy.from.as_deref(), Some("2026-12-20T07:00:00Z"));
        assert_eq!(tidy.subject.as_deref(), Some("Nicht da"));
        let backwards = Vacation { from: away().to, to: away().from, ..away() };
        assert!(checked(&backwards).is_err());
        assert!(checked(&Vacation { from: Some("morgen".into()), ..away() }).is_err());
        assert!(checked(&Vacation { text: "x".repeat(MAX_TEXT + 1), ..away() }).is_err());
        assert!(checked(&Vacation { subject: Some("a\r\nBcc: x".into()), ..away() }).is_err());
    }

    #[test]
    fn jmap_round_trip() {
        let tidy = checked(&away()).unwrap();
        let set = jmap_set_arguments("a1", &tidy);
        let patch = &set["update"]["singleton"];
        assert_eq!(patch["fromDate"], "2026-12-20T07:00:00Z");
        assert_eq!(patch["htmlBody"], Value::Null);
        let mut got = patch.clone();
        got["id"] = json!("singleton");
        let back = jmap_parse(&json!({ "list": [got] })).unwrap();
        assert_eq!(back, tidy);
        // Only HTML on the server: read as text.
        let html = json!({ "list": [{ "isEnabled": false, "htmlBody": "<p>Hallo</p><p>Mia</p>" }] });
        assert_eq!(jmap_parse(&html).unwrap().text, "Hallo\nMia");
        assert_eq!(jmap_parse(&json!({ "list": [] })).unwrap(), Vacation::default());
    }

    #[test]
    fn ews_set_escapes_and_schedules() {
        let body = ews_set_body("team@contoso.example", &checked(&away()).unwrap()).unwrap();
        assert!(body.contains("<t:OofState>Scheduled</t:OofState>"));
        assert!(body.contains("<t:StartTime>2026-12-20T07:00:00Z</t:StartTime>"));
        // The HTML is escaped once more for the XML around it.
        assert!(body.contains("Bin weg &amp;lt;bis&amp;gt; Januar.&lt;br&gt;Mia"));
        assert!(!body.contains("<bis>"));
        let open_end = Vacation { to: None, ..checked(&away()).unwrap() };
        assert!(ews_set_body("a@contoso.example", &open_end).is_err());
        let off = ews_set_body("a@contoso.example", &Vacation::default()).unwrap();
        assert!(off.contains("Disabled") && !off.contains("Duration"));
    }

    #[test]
    fn reads_exchange_answers() {
        let answer = br#"<?xml version="1.0" encoding="utf-8"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"><s:Body>
<GetUserOofSettingsResponse xmlns="http://schemas.microsoft.com/exchange/services/2006/messages">
<ResponseMessage ResponseClass="Success"><ResponseCode>NoError</ResponseCode></ResponseMessage>
<OofSettings xmlns="http://schemas.microsoft.com/exchange/services/2006/types">
<OofState>Scheduled</OofState><ExternalAudience>Known</ExternalAudience>
<Duration><StartTime>2026-12-20T07:00:00</StartTime><EndTime>2027-01-06T00:00:00Z</EndTime></Duration>
<InternalReply><Message>&lt;html&gt;&lt;body&gt;Bin weg.&lt;br&gt;Mia&lt;/body&gt;&lt;/html&gt;</Message></InternalReply>
<ExternalReply><Message>&lt;div&gt;Out of office.&lt;/div&gt;</Message></ExternalReply>
</OofSettings><AllowExternalOof>All</AllowExternalOof>
</GetUserOofSettingsResponse></s:Body></s:Envelope>"#;
        let got = ews_parse_get(answer).unwrap();
        assert!(got.enabled);
        assert_eq!(got.from.as_deref(), Some("2026-12-20T07:00:00Z"));
        assert_eq!(got.text, "Bin weg.\nMia");
        assert_eq!(got.external, Some(External { audience: Audience::Known, text: "Out of office.".into() }));

        let refused = br#"<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"><s:Body>
<SetUserOofSettingsResponse xmlns="http://schemas.microsoft.com/exchange/services/2006/messages">
<ResponseMessage ResponseClass="Error"><MessageText>Access is denied.</MessageText><ResponseCode>ErrorAccessDenied</ResponseCode></ResponseMessage>
</SetUserOofSettingsResponse></s:Body></s:Envelope>"#;
        assert!(ews_check_set(refused).unwrap_err().message.contains("ErrorAccessDenied"));
        assert!(ews_check_set(b"<nope/>").is_err());
    }
}
