//! Writing mail without a UI: what a new mail, a reply or a forward starts with, recipients typed
//! as text, signatures, and the quick times of "send later". The desktop app's composer
//! (`features/compose/draft.ts`, `lib/signatures.ts`, `lib/sendLater.ts`) does the same in
//! TypeScript; the native client takes it from here.

pub mod reminder;

use std::str::FromStr;

use chrono::{Datelike, Duration, NaiveDateTime, NaiveTime};

use crate::mime;
use crate::model::{Address, Message, OutgoingMessage, Signature};

/// What the composer is opened for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    New,
    Reply,
    ReplyAll,
    Forward,
}

/// Where a mail starts: its addresses, subject and body (HTML for the editor).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Draft {
    pub to: Vec<Address>,
    pub cc: Vec<Address>,
    pub subject: String,
    pub html: String,
    /// The local id of the message a reply answers.
    pub in_reply_to: Option<String>,
}

/// The words a quote is introduced with, in the person's language. `quote_header` holds `{date}`
/// and `{name}`, e.g. `Am {date} schrieb {name}:`.
#[derive(Debug, Clone, Copy)]
pub struct QuoteTexts<'a> {
    pub quote_header: &'a str,
    pub forward_header: &'a str,
    pub from: &'a str,
    pub subject: &'a str,
}

impl QuoteTexts<'static> {
    pub const GERMAN: Self = QuoteTexts {
        quote_header: "Am {date} schrieb {name}:",
        forward_header: "Weitergeleitete Nachricht",
        from: "Von",
        subject: "Betreff",
    };
}

/// `Re: …` or `Fwd: …`, unless the subject already starts with the mode's own prefix (also the
/// German `AW:` and `WG:`). A forward of `Re: …` still becomes `Fwd: Re: …`.
pub fn prefixed(mode: Mode, subject: &str) -> String {
    let (prefix, family): (&str, &[&str]) = match mode {
        Mode::Forward => ("Fwd", &["fwd", "fw", "wg"]),
        Mode::Reply | Mode::ReplyAll => ("Re", &["re", "aw"]),
        Mode::New => return subject.to_string(),
    };
    let lower = subject.to_lowercase();
    let has = family.iter().any(|p| lower.strip_prefix(p).is_some_and(|rest| rest.starts_with(':')));
    if has { subject.to_string() } else { format!("{prefix}: {subject}") }
}

/// The start of a reply, reply to all or forward of `source`. `mine` are the person's own
/// addresses (accounts and identities): a reply to one's own mail goes to the people it went to,
/// and reply all leaves them out. `date` is the source's date as the person reads it.
pub fn answer(mode: Mode, source: &Message, mine: &[String], date: &str, texts: &QuoteTexts<'_>) -> Draft {
    let quoted = match &source.body_html {
        Some(html) => mime::sanitize_html(html),
        None => mime::text_to_html(source.body_text.as_deref().unwrap_or_default()),
    };
    let name = escape(source.from.name.as_deref().unwrap_or(&source.from.email));
    if mode == Mode::New {
        return Draft::default();
    }
    if mode == Mode::Forward {
        let header = [
            format!("---------- {} ----------", escape(texts.forward_header)),
            format!("{}: {}", escape(texts.from), escape(&format_address(&source.from))),
            format!("{}: {}", escape(texts.subject), escape(&source.subject)),
            escape(date),
        ]
        .join("<br>");
        return Draft {
            subject: prefixed(Mode::Forward, &source.subject),
            html: format!("<p><br></p><p>{header}</p>{quoted}"),
            ..Draft::default()
        };
    }

    let mine: Vec<String> = mine.iter().map(|a| a.to_lowercase()).collect();
    let is_mine = |a: &Address| mine.contains(&a.email.to_lowercase());
    let from_me = is_mine(&source.from) && !source.to.is_empty();
    let reply_to: Vec<Address> = if !source.reply_to.is_empty() {
        source.reply_to.clone()
    } else if from_me {
        source.to.clone()
    } else {
        vec![source.from.clone()]
    };
    // Each address once, To before Cc, and none of mine in reply all.
    let mut seen: Vec<String> = if mode == Mode::ReplyAll { mine.clone() } else { Vec::new() };
    let mut fresh = |a: &Address| {
        let key = a.email.to_lowercase();
        let new = !seen.contains(&key);
        if new {
            seen.push(key);
        }
        new
    };
    let mut to: Vec<Address> = match mode {
        Mode::ReplyAll => reply_to.iter().chain(&source.to).filter(|a| fresh(a)).cloned().collect(),
        _ => reply_to.iter().filter(|a| fresh(a)).cloned().collect(),
    };
    let cc = match mode {
        Mode::ReplyAll => source.cc.iter().filter(|a| fresh(a)).cloned().collect(),
        _ => Vec::new(),
    };
    if to.is_empty() {
        to = reply_to;
    }
    let header = escape(texts.quote_header).replace("{date}", &escape(date)).replace("{name}", &name);
    Draft {
        to,
        cc,
        subject: prefixed(Mode::Reply, &source.subject),
        html: format!("<p><br></p><p>{header}</p><blockquote>{quoted}</blockquote>"),
        in_reply_to: Some(source.id.clone()),
    }
}

/// `Name <address>`, or just the address; a name with a comma or quote is quoted, so the text
/// reads back as the same address.
pub fn format_address(address: &Address) -> String {
    match address.name.as_deref().map(str::trim).filter(|n| !n.is_empty() && !n.eq_ignore_ascii_case(&address.email)) {
        Some(name) if name.contains([',', ';', '"', '<', '>', '@']) => {
            format!("\"{}\" <{}>", name.replace('\\', "\\\\").replace('"', "\\\""), address.email)
        }
        Some(name) => format!("{name} <{}>", address.email),
        None => address.email.clone(),
    }
}

/// Addresses as the recipient field shows them, comma separated.
pub fn format_recipients(addresses: &[Address]) -> String {
    addresses.iter().map(format_address).collect::<Vec<_>>().join(", ")
}

/// Recipients typed as text: separated by commas or semicolons (not inside quotes or `<…>`), each
/// `address`, `Name <address>` or `"Last, First" <address>`. An error names the first piece that
/// is no address.
pub fn parse_recipients(text: &str) -> Result<Vec<Address>, String> {
    let mut pieces = Vec::new();
    let (mut current, mut quoted, mut angle, mut escaped) = (String::new(), false, false, false);
    for c in text.chars() {
        match c {
            _ if escaped => escaped = false,
            '\\' if quoted => escaped = true,
            '"' if !angle => quoted = !quoted,
            '<' if !quoted => angle = true,
            '>' if !quoted => angle = false,
            ',' | ';' | '\n' if !quoted && !angle => {
                pieces.push(std::mem::take(&mut current));
                continue;
            }
            _ => {}
        }
        current.push(c);
    }
    pieces.push(current);
    let mut addresses: Vec<Address> = Vec::new();
    for piece in pieces.iter().map(|p| p.trim()).filter(|p| !p.is_empty()) {
        let mailbox = lettre::message::Mailbox::from_str(piece).map_err(|_| piece.to_string())?;
        let email = mailbox.email.to_string();
        if addresses.iter().any(|a| a.email.eq_ignore_ascii_case(&email)) {
            continue;
        }
        addresses.push(Address { name: mailbox.name.filter(|n| !n.trim().is_empty()), email });
    }
    Ok(addresses)
}

/// Marks the signature block in the editor, so picking another replaces it. Removed before sending.
pub const SIGNATURE_ATTRIBUTE: &str = "data-uwu-signature";

/// Which mail a signature is a default for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignatureUse {
    New,
    Reply,
}

/// The signature an address uses by default for new mail, or for replies and forwards.
pub fn default_signature<'a>(signatures: &'a [Signature], email: &str, kind: SignatureUse) -> Option<&'a Signature> {
    signatures
        .iter()
        .filter(|s| s.email.eq_ignore_ascii_case(email))
        .find(|s| if kind == SignatureUse::New { s.for_new } else { s.for_replies })
}

/// The signatures that belong to an address, in their stored order.
pub fn signatures_for<'a>(signatures: &'a [Signature], email: &str) -> Vec<&'a Signature> {
    signatures.iter().filter(|s| s.email.eq_ignore_ascii_case(email)).collect()
}

/// Signature HTML safe to put into the editor: the mail sanitizer, and pictures only as embedded
/// `data:image/…` URLs. Signatures come from this device, a server's shared settings or a domain's
/// signature, which other clients write too, so they are never trusted (security-audit CS-8).
pub fn clean_signature_html(html: &str) -> String {
    let clean = mime::sanitize_html(html);
    ammonia::Builder::empty()
        .tags(ammonia_tags())
        .generic_attributes(["style", "align", "dir", "width", "height", "border", "class"].into())
        .tag_attributes(
            [
                ("a", ["href"].into()),
                ("img", ["src", "alt", "width", "height"].into()),
                ("font", ["color", "face", "size"].into()),
                ("td", ["colspan", "rowspan"].into()),
                ("th", ["colspan", "rowspan"].into()),
            ]
            .into(),
        )
        .url_schemes(["http", "https", "mailto", "tel", "data"].into())
        .attribute_filter(|element, attribute, value| {
            let lower = value.trim_start().to_ascii_lowercase();
            match (element, attribute) {
                ("img", "src") => ["png", "jpeg", "gif", "webp"]
                    .iter()
                    .any(|kind| lower.starts_with(&format!("data:image/{kind};")))
                    .then_some(value.into()),
                (_, "href") if lower.starts_with("data:") => None,
                _ => Some(value.into()),
            }
        })
        .link_rel(Some("noopener noreferrer"))
        .clean(&clean)
        .to_string()
}

fn ammonia_tags() -> std::collections::HashSet<&'static str> {
    [
        "a",
        "b",
        "blockquote",
        "br",
        "center",
        "div",
        "em",
        "font",
        "h1",
        "h2",
        "h3",
        "h4",
        "hr",
        "i",
        "img",
        "li",
        "ol",
        "p",
        "s",
        "small",
        "span",
        "strong",
        "sub",
        "sup",
        "table",
        "tbody",
        "td",
        "th",
        "thead",
        "tr",
        "u",
        "ul",
    ]
    .into()
}

/// The start of a mail (empty, or as [`answer`] makes it) with a signature in its block: at the end
/// of a new mail, between the typing space and the quote of a reply or forward. `html` of the
/// signature must be clean already ([`clean_signature_html`]).
pub fn signed(start: &str, mode: Mode, signature: Option<(&str, &str)>) -> String {
    const SPACE: &str = "<p><br></p>";
    let Some((id, html)) = signature else {
        return if start.trim().is_empty() { SPACE.to_string() } else { start.to_string() };
    };
    let block = format!("<div {SIGNATURE_ATTRIBUTE}=\"{}\">{html}</div>", escape(id));
    match (mode, start.strip_prefix(SPACE)) {
        (Mode::New, _) if start.trim().is_empty() => format!("{SPACE}{block}"),
        (Mode::New, _) => format!("{start}{SPACE}{block}"),
        (_, Some(quote)) => format!("{SPACE}{block}{quote}"),
        (_, None) => format!("{block}{start}"),
    }
}

/// What goes out: the signature stays, its marker doesn't.
pub fn without_signature_marker(html: &str) -> String {
    let needle = format!(" {SIGNATURE_ATTRIBUTE}=\"");
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(start) = rest.find(&needle) {
        out.push_str(&rest[..start]);
        let after = &rest[start + needle.len()..];
        match after.find('"') {
            Some(end) => rest = &after[end + 1..],
            None => {
                rest = after;
                break;
            }
        }
    }
    out.push_str(rest);
    out
}

/// What the editor holds, ready to send or save: the HTML through the mail sanitizer (the editor
/// is a web page, whatever it hands over is checked again), without the signature marker, and its
/// plain-text twin.
pub fn outgoing(
    account_id: &str,
    to: Vec<Address>,
    cc: Vec<Address>,
    bcc: Vec<Address>,
    subject: &str,
    html: &str,
) -> OutgoingMessage {
    let html = mime::sanitize_html(&without_signature_marker(html));
    OutgoingMessage {
        account_id: account_id.to_string(),
        to,
        cc,
        bcc,
        subject: subject.trim().to_string(),
        text: mime::html_to_text(&html),
        html,
        in_reply_to: None,
        attachments: Vec::new(),
        draft_key: None,
        from_email: None,
    }
}

/// Whether a draft holds anything worth keeping: an address, a subject or text of its own.
pub fn is_empty(message: &OutgoingMessage) -> bool {
    message.to.is_empty()
        && message.cc.is_empty()
        && message.bcc.is_empty()
        && message.subject.trim().is_empty()
        && message.text.trim().is_empty()
}

/// The quick choices of "send later".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaterPreset {
    LaterToday,
    TomorrowMorning,
    TomorrowAfternoon,
    MondayMorning,
}

/// The quick choices at `now`, in the device's local time: later today (18:00) only while that is
/// still an hour away, tomorrow at 8 and 13, and next Monday at 8 unless that is tomorrow.
pub fn later_presets(now: NaiveDateTime) -> Vec<(LaterPreset, NaiveDateTime)> {
    let at = |days: i64, hour: u32| {
        (now.date() + Duration::days(days)).and_time(NaiveTime::from_hms_opt(hour, 0, 0).unwrap())
    };
    let mut presets = Vec::new();
    let evening = at(0, 18);
    if evening - now >= Duration::hours(1) {
        presets.push((LaterPreset::LaterToday, evening));
    }
    presets.push((LaterPreset::TomorrowMorning, at(1, 8)));
    presets.push((LaterPreset::TomorrowAfternoon, at(1, 13)));
    let weekday = i64::from(now.weekday().num_days_from_sunday());
    let until_monday = match (8 - weekday) % 7 {
        0 => 7,
        days => days,
    };
    if until_monday > 1 {
        presets.push((LaterPreset::MondayMorning, at(until_monday, 8)));
    }
    presets
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::MessageFlags;
    use chrono::NaiveDate;

    fn address(name: &str, email: &str) -> Address {
        Address { name: (!name.is_empty()).then(|| name.to_string()), email: email.to_string() }
    }

    fn message() -> Message {
        Message {
            id: "m1".into(),
            thread_id: "t1".into(),
            account_id: "demo".into(),
            folder_id: "f".into(),
            from: address("Leni <Lange>", "leni@example.com"),
            to: vec![address("Mini", "mini@example.com"), address("", "jonas@example.org")],
            cc: vec![address("", "mira@example.net"), address("", "LENI@example.com")],
            bcc: Vec::new(),
            reply_to: Vec::new(),
            subject: "Treffen".into(),
            date: "2026-12-03T09:15:00Z".into(),
            flags: MessageFlags::default(),
            snippet: String::new(),
            body_html: Some("<p>Hallo</p><script>alert(1)</script>".into()),
            body_text: None,
            has_remote_content: false,
            attachments: Vec::new(),
            unsubscribe: None,
            keywords: Vec::new(),
            picture_address: None,
            system_notice: false,
        }
    }

    #[test]
    fn subjects_get_one_prefix_of_their_family() {
        assert_eq!(prefixed(Mode::Reply, "Treffen"), "Re: Treffen");
        assert_eq!(prefixed(Mode::Reply, "AW: Treffen"), "AW: Treffen");
        assert_eq!(prefixed(Mode::ReplyAll, "re:Treffen"), "re:Treffen");
        assert_eq!(prefixed(Mode::Forward, "Re: Treffen"), "Fwd: Re: Treffen");
        assert_eq!(prefixed(Mode::Forward, "WG: Treffen"), "WG: Treffen");
        // "Reise" starts with "re" but has no colon.
        assert_eq!(prefixed(Mode::Reply, "Reise"), "Re: Reise");
        assert_eq!(prefixed(Mode::New, "Reise"), "Reise");
    }

    #[test]
    fn a_reply_goes_to_the_sender_and_quotes_safely() {
        let mine = vec!["mini@example.com".to_string()];
        let draft = answer(Mode::Reply, &message(), &mine, "03.12.2026 10:15", &QuoteTexts::GERMAN);
        assert_eq!(draft.to, vec![address("Leni <Lange>", "leni@example.com")]);
        assert!(draft.cc.is_empty());
        assert_eq!(draft.subject, "Re: Treffen");
        assert_eq!(draft.in_reply_to.as_deref(), Some("m1"));
        assert!(draft.html.contains("Am 03.12.2026 10:15 schrieb Leni &lt;Lange&gt;:"), "{}", draft.html);
        assert!(draft.html.contains("<blockquote><p>Hallo</p></blockquote>"), "{}", draft.html);
        assert!(!draft.html.contains("script"));
    }

    #[test]
    fn reply_all_leaves_me_out_and_names_everyone_once() {
        let mine = vec!["MINI@example.com".to_string()];
        let draft = answer(Mode::ReplyAll, &message(), &mine, "", &QuoteTexts::GERMAN);
        let emails = |list: &[Address]| list.iter().map(|a| a.email.clone()).collect::<Vec<_>>();
        assert_eq!(emails(&draft.to), ["leni@example.com", "jonas@example.org"]);
        // Leni is in To already, in another case.
        assert_eq!(emails(&draft.cc), ["mira@example.net"]);
    }

    #[test]
    fn a_reply_to_my_own_mail_goes_to_its_recipients() {
        let mut mail = message();
        mail.from = address("Mini", "mini@example.com");
        let draft = answer(Mode::Reply, &mail, &["mini@example.com".into()], "", &QuoteTexts::GERMAN);
        assert_eq!(draft.to.len(), 2);
        assert_eq!(draft.to[0].email, "mini@example.com");
        // Reply-To wins over everything.
        mail.reply_to = vec![address("", "list@example.org")];
        let draft = answer(Mode::Reply, &mail, &["mini@example.com".into()], "", &QuoteTexts::GERMAN);
        assert_eq!(draft.to, vec![address("", "list@example.org")]);
    }

    #[test]
    fn a_forward_has_no_recipients_and_a_header() {
        let draft = answer(Mode::Forward, &message(), &[], "03.12.2026", &QuoteTexts::GERMAN);
        assert!(draft.to.is_empty() && draft.in_reply_to.is_none());
        assert_eq!(draft.subject, "Fwd: Treffen");
        assert!(draft.html.contains("Weitergeleitete Nachricht"));
        assert!(draft.html.contains("Von: &quot;Leni &lt;Lange&gt;&quot; &lt;leni@example.com&gt;"), "{}", draft.html);
    }

    #[test]
    fn recipients_read_back_as_typed() {
        let list =
            parse_recipients("Leni Lange <leni@example.com>; jonas@example.org,\n\"Berg, Jonas\" <j@example.org>, ")
                .unwrap();
        assert_eq!(
            list,
            vec![
                address("Leni Lange", "leni@example.com"),
                address("", "jonas@example.org"),
                address("Berg, Jonas", "j@example.org"),
            ]
        );
        assert_eq!(
            format_recipients(&list),
            "Leni Lange <leni@example.com>, jonas@example.org, \"Berg, Jonas\" <j@example.org>"
        );
        assert_eq!(parse_recipients(&format_recipients(&list)).unwrap(), list);
        assert_eq!(parse_recipients("  ").unwrap(), Vec::new());
        assert_eq!(parse_recipients("a@example.com, A@example.com").unwrap().len(), 1);
        assert_eq!(parse_recipients("leni@example.com, nobody").unwrap_err(), "nobody");
        assert_eq!(parse_recipients("Leni <leni@>").unwrap_err(), "Leni <leni@>");
    }

    fn signature(id: &str, email: &str, for_new: bool, for_replies: bool) -> Signature {
        Signature { id: id.into(), email: email.into(), name: id.into(), html: String::new(), for_new, for_replies }
    }

    #[test]
    fn default_signatures_per_address_and_use() {
        let all = [
            signature("work", "mini@work.example", true, true),
            signature("short", "mini@example.com", false, true),
            signature("long", "Mini@example.com", true, false),
        ];
        assert_eq!(default_signature(&all, "mini@example.com", SignatureUse::New).unwrap().id, "long");
        assert_eq!(default_signature(&all, "mini@example.com", SignatureUse::Reply).unwrap().id, "short");
        assert!(default_signature(&all, "other@example.com", SignatureUse::New).is_none());
        assert_eq!(signatures_for(&all, "MINI@example.com").len(), 2);
    }

    #[test]
    fn signatures_are_cleaned_and_lose_their_marker() {
        let html = clean_signature_html(
            "<p onclick=\"x()\">Mini</p><img src=\"https://tracker.example/p.png\"><img src=\"data:image/png;base64,AAAA\">\
             <img src=\"data:image/svg+xml;base64,AAAA\"><a href=\"data:text/html,hi\">x</a><script>1</script>\
             <div data-uwu-signature=\"old\">y</div>",
        );
        assert!(html.contains("<p>Mini</p>"), "{html}");
        assert!(html.contains("data:image/png;base64,AAAA"), "{html}");
        assert!(!html.contains("tracker") && !html.contains("svg") && !html.contains("text/html"), "{html}");
        assert!(!html.contains("script") && !html.contains("onclick") && !html.contains("data-uwu"), "{html}");

        let marked = "<p>Hi</p><div data-uwu-signature=\"s1\"><p>Mini</p></div><div data-uwu-signature=\"\">x</div>";
        assert_eq!(without_signature_marker(marked), "<p>Hi</p><div><p>Mini</p></div><div>x</div>");
        let message = outgoing("demo", Vec::new(), Vec::new(), Vec::new(), "  Hallo ", marked);
        assert_eq!(message.subject, "Hallo");
        assert!(!message.html.contains("data-uwu"));
        assert!(message.text.contains("Mini"));
        assert!(!is_empty(&message));
        assert!(is_empty(&outgoing("demo", Vec::new(), Vec::new(), Vec::new(), " ", "<p><br></p>")));
    }

    #[test]
    fn signatures_go_after_new_text_and_before_quotes() {
        let sig = Some(("s\"1", "<p>Mini</p>"));
        let block = "<div data-uwu-signature=\"s&quot;1\"><p>Mini</p></div>";
        assert_eq!(signed("", Mode::New, sig), format!("<p><br></p>{block}"));
        assert_eq!(signed("<p>Hallo</p>", Mode::New, sig), format!("<p>Hallo</p><p><br></p>{block}"));
        let reply = answer(Mode::Reply, &message(), &[], "", &QuoteTexts::GERMAN).html;
        let signed_reply = signed(&reply, Mode::Reply, sig);
        assert!(signed_reply.starts_with(&format!("<p><br></p>{block}<p>Am ")), "{signed_reply}");
        assert_eq!(signed("", Mode::New, None), "<p><br></p>");
        assert_eq!(signed(&reply, Mode::Reply, None), reply);
    }

    #[test]
    fn later_presets_follow_the_clock_and_the_week() {
        let at = |y, m, d, h, min| NaiveDate::from_ymd_opt(y, m, d).unwrap().and_hms_opt(h, min, 0).unwrap();
        // Monday 14 Dec 2026, 10:00: all four, Monday next week.
        let presets = later_presets(at(2026, 12, 14, 10, 0));
        assert_eq!(
            presets,
            vec![
                (LaterPreset::LaterToday, at(2026, 12, 14, 18, 0)),
                (LaterPreset::TomorrowMorning, at(2026, 12, 15, 8, 0)),
                (LaterPreset::TomorrowAfternoon, at(2026, 12, 15, 13, 0)),
                (LaterPreset::MondayMorning, at(2026, 12, 21, 8, 0)),
            ]
        );
        // 17:30 is less than an hour before six: no "later today".
        assert_eq!(later_presets(at(2026, 12, 14, 17, 30))[0].0, LaterPreset::TomorrowMorning);
        // Sunday: Monday is tomorrow, offered already.
        assert!(later_presets(at(2026, 12, 20, 9, 0)).iter().all(|(p, _)| *p != LaterPreset::MondayMorning));
        // Saturday: Monday is in two days. Over the end of the year too.
        assert_eq!(later_presets(at(2026, 12, 26, 9, 0)).last().unwrap().1, at(2026, 12, 28, 8, 0));
        assert_eq!(later_presets(at(2026, 12, 31, 20, 0))[0].1, at(2027, 1, 1, 8, 0));
    }
}
