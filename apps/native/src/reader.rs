//! A conversation as the reader shows it: one HTML page for the web view with every message as a
//! `<details>` (open: the unread ones and the last), its header lines, its body and its attachments,
//! plus what the native bar above the page needs: the phishing warning, whether remote pictures
//! wait, and the visible text of each link, for the link check when one is clicked.
//!
//! The web view runs no script, so expanding and collapsing is the browser's own `<details>`, and
//! clicks on attachments and links reach the app as navigations it refuses (see body.rs).

use std::collections::HashMap;

use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use uwumail_core::links::{LinkCheck, LinkKind, check_link, visible_text};
use uwumail_core::model::{Address, Message, ThreadDetail};
use uwumail_core::phishing;

use crate::mail::long_date;

/// Where the page's attachment links point; the web view never loads it (see body.rs).
pub const ATTACHMENT_BASE: &str = "https://uwumail-attachment.invalid/";

/// What the reader shows of a conversation.
pub struct Page {
    /// The body of the page (inside `<body>`), without the reader's styles.
    pub html: String,
    /// The visible text of each link by its address, for [`link_warning`].
    pub link_texts: HashMap<String, String>,
    /// The phishing warning, `None` when nothing looks wrong.
    pub warning: Option<String>,
    /// Some message has pictures from the web, which wait for the reader's word.
    pub remote_pictures: bool,
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

fn person(address: &Address) -> String {
    match &address.name {
        Some(name) if !name.trim().is_empty() => format!("{} &lt;{}&gt;", escape(name), escape(&address.email)),
        _ => escape(&address.email),
    }
}

fn people(list: &[Address]) -> String {
    list.iter().map(person).collect::<Vec<_>>().join(", ")
}

pub(crate) fn size(bytes: u64) -> String {
    match bytes {
        0..1_000 => format!("{bytes} B"),
        1_000..1_000_000 => format!("{} KB", bytes.div_ceil(1_000)),
        _ => format!("{:.1} MB", bytes as f64 / 1_000_000.0).replace('.', ","),
    }
}

/// The link of an attachment action (`open` or `save`).
pub fn attachment_link(action: &str, id: &str) -> String {
    format!("{ATTACHMENT_BASE}{action}/{}", utf8_percent_encode(id, NON_ALPHANUMERIC))
}

/// The action and attachment id of a link made by [`attachment_link`].
pub fn attachment_action(url: &str) -> Option<(String, String)> {
    let rest = url.strip_prefix(ATTACHMENT_BASE)?;
    let (action, id) = rest.split_once('/')?;
    let id = percent_encoding::percent_decode_str(id).decode_utf8().ok()?;
    matches!(action, "open" | "save").then(|| (action.to_string(), id.into_owned()))
}

/// The body of one message: its HTML, or its text as HTML. `pictures` makes the app's address of a
/// remote picture (`None` leaves them as they are, blocked by the page's CSP).
fn body(message: &Message, pictures: Option<fn(&str) -> String>) -> String {
    match (&message.body_html, &message.body_text) {
        (Some(html), _) => match pictures {
            Some(proxy) => uwumail_core::mime::proxy_remote_images(html, proxy),
            None => html.clone(),
        },
        (None, Some(text)) => uwumail_core::mime::text_to_html(text),
        (None, None) => "<p class=\"empty\">Diese Nachricht hat keinen Text.</p>".into(),
    }
}

/// The page of a conversation. `pictures`: remote pictures through the app, once allowed.
pub fn page(detail: &ThreadDetail, pictures: Option<fn(&str) -> String>) -> Page {
    let mut html = String::new();
    let mut link_texts = HashMap::new();
    let mut warning = None;
    let mut remote_pictures = false;
    let last = detail.messages.len().saturating_sub(1);
    for (i, message) in detail.messages.iter().enumerate() {
        remote_pictures |= message.has_remote_content;
        if let Some(body_html) = &message.body_html {
            for (href, text) in phishing::link_texts(body_html) {
                link_texts.entry(href).or_insert(text);
            }
        }
        if warning.is_none() {
            warning = phishing_warning(&phishing::check_stored(message, &[], false));
        }
        let open = i == last || !message.flags.seen;
        let sender =
            message.from.name.clone().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| message.from.email.clone());
        html.push_str(&format!(
            "<details class=\"message\"{open}><summary><span class=\"from\">{from}</span><span class=\"date\">{date}</span>\
             <span class=\"snippet\">{snippet}</span></summary><div class=\"head\">\
             <div><span class=\"key\">Von</span> {from_full}</div>",
            open = if open { " open" } else { "" },
            from = escape(&sender),
            date = escape(&long_date(&message.date)),
            snippet = escape(&message.snippet),
            from_full = person(&message.from),
        ));
        for (key, list) in [("An", &message.to), ("Cc", &message.cc), ("Antwort an", &message.reply_to)] {
            if !list.is_empty() {
                html.push_str(&format!("<div><span class=\"key\">{key}</span> {}</div>", people(list)));
            }
        }
        html.push_str("</div><div class=\"body\">");
        html.push_str(&body(message, pictures));
        html.push_str("</div>");
        let files: Vec<_> = message.attachments.iter().filter(|a| !a.inline).collect();
        if !files.is_empty() {
            html.push_str(&format!(
                "<ul class=\"files\" aria-label=\"{} {}\">",
                files.len(),
                if files.len() == 1 { "Anhang" } else { "Anhänge" }
            ));
            for file in files {
                let name = escape(&uwumail_core::attachments::clean_display_name(&file.filename));
                html.push_str(&format!(
                    "<li><span class=\"file\">📎 {name}</span> <span class=\"size\">{size}</span> \
                     <a href=\"{open}\" aria-label=\"{name} öffnen\">Öffnen</a> \
                     <a href=\"{save}\" aria-label=\"{name} speichern\">Speichern</a></li>",
                    size = size(file.size),
                    open = attachment_link("open", &file.id),
                    save = attachment_link("save", &file.id),
                ));
            }
            html.push_str("</ul>");
        }
        html.push_str("</details>");
    }
    Page { html, link_texts, warning, remote_pictures }
}

/// The reader's styles for the page: the messages as cards, header lines, attachments.
pub fn styles(ink: &str, muted: &str, hairline: &str, link: &str) -> String {
    format!(
        "details.message{{border-bottom:1px solid {hairline};padding:4px 0 12px}}\
         details.message:last-child{{border-bottom:0}}\
         summary{{cursor:pointer;display:flex;flex-wrap:wrap;gap:4px 12px;align-items:baseline;padding:10px 0;list-style:none}}\
         summary::-webkit-details-marker{{display:none}}\
         summary:focus-visible{{outline:3px solid {link};outline-offset:2px;border-radius:8px}}\
         .from{{font-weight:700;color:{ink}}}.date{{color:{muted};font-size:13px;margin-left:auto}}\
         .snippet{{flex-basis:100%;color:{muted};font-size:13px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}}\
         details[open] .snippet{{display:none}}\
         .head{{color:{muted};font-size:13px;margin:0 0 12px}}.key{{display:inline-block;min-width:76px;font-weight:600}}\
         .files{{list-style:none;padding:0;margin:12px 0 0;display:flex;flex-direction:column;gap:6px}}\
         .files li{{border:1px solid {hairline};border-radius:12px;padding:8px 12px;font-size:13px}}\
         .files .size{{color:{muted}}}.files a{{margin-left:10px;font-weight:600}}.empty{{color:{muted}}}"
    )
}

/// The phishing warning for a message's findings: the strongest one in words, `None` when no
/// finding counts (a tracked link alone is no warning).
pub fn phishing_warning(findings: &[phishing::Finding]) -> Option<String> {
    let strongest = findings.iter().filter(|f| f.points >= 2.0).max_by(|a, b| a.points.total_cmp(&b.points))?;
    let why = match strongest.rule {
        "LOOKALIKE_CONTACT_FROM" => "Der Absender sieht aus wie jemand, mit dem du schreibst, ist es aber nicht",
        "FROM_NAME_SPOOFS_ADDRESS" | "FROM_NAME_SHOWS_DOMAIN" => {
            "Der angezeigte Name nennt eine andere Adresse als die, von der die Mail kommt"
        }
        "BRAND_IN_FROM_NAME" => {
            "Der Absender nennt sich wie eine bekannte Firma, schreibt aber nicht von deren Adresse"
        }
        "PHISHING_LINK_TEXT" | "BRAND_LINK_TEXT" => "Ein Link zeigt eine andere Adresse an, als er öffnet",
        "LOOKALIKE_BRAND_LINK" => "Ein Link führt zu einer Seite, die einer bekannten Firma nur ähnelt",
        "CREDENTIAL_REQUEST" => "Die Mail fragt nach Zugangsdaten und verlinkt dazu eine fremde Seite",
        _ => "Diese Mail gibt sich als jemand aus, der sie nicht geschickt hat",
    };
    Some(format!("Vorsicht, das könnte Phishing sein. {why}: {}.", visible_text(&strongest.detail)))
}

/// What the link question says about a link: its address and every reason to look twice.
pub struct LinkWarning {
    pub check: LinkCheck,
    pub address: String,
    pub reasons: Vec<String>,
}

/// The check of a clicked link (with the text it showed in the mail), `None` for links that never
/// open (`javascript:`, the app's own addresses and the like).
pub fn link_warning(href: &str, link_texts: &HashMap<String, String>) -> Option<LinkWarning> {
    let text = link_texts.get(href).map(String::as_str).unwrap_or_default();
    let check = check_link(href, text, None)?;
    let mut reasons = Vec::new();
    if let Some(misleading) = &check.misleading {
        reasons.push(format!(
            "Der Text zeigt {}, der Link führt aber zu {}.",
            visible_text(&misleading.shown),
            visible_text(&misleading.actual)
        ));
    }
    if check.lookalike {
        reasons.push(format!(
            "{} sieht nur aus wie eine bekannte Adresse, Buchstaben sind ausgetauscht.",
            check.unicode_host.as_deref().unwrap_or_default()
        ));
    }
    if check.userinfo {
        reasons.push("Vor der Adresse steht ein Benutzername, ein üblicher Trick.".into());
    }
    if let Some(redirect) = &check.redirect {
        match (&redirect.target, &redirect.hidden) {
            (Some(target), _) => reasons.push(format!("Der Link leitet weiter zu {}.", visible_text(target))),
            (None, Some(hidden)) => {
                reasons.push(format!("Der Link geht über {}, das verbirgt, wohin er führt.", hidden.host))
            }
            (None, None) => {}
        }
    }
    if check.insecure {
        reasons.push("Die Seite ist nicht verschlüsselt (http).".into());
    }
    if check.kind == LinkKind::Mail {
        reasons.push("Dieser Link schreibt eine Mail; Verfassen kommt in Phase 3.".into());
    }
    let address = visible_text(&check.href);
    Some(LinkWarning { check, address, reasons })
}

#[cfg(test)]
mod tests {
    use super::*;
    use uwumail_core::store::Store;

    fn demo_thread(search: &str) -> ThreadDetail {
        let store = Store::open_in_memory().unwrap();
        crate::demo::seed(&store, 30, uwumail_core::mime::now()).unwrap();
        let entries = crate::mail::sidebar(&store).unwrap();
        let view = entries.into_iter().find(|e| e.label == "Posteingang").unwrap().view.unwrap();
        let mut listing = crate::mail::Listing::new(view, Some(search.into()));
        listing.load_until(&store, usize::MAX).unwrap();
        store.get_thread(&listing.threads[0].id, true).unwrap()
    }

    #[test]
    fn a_conversation_is_one_page_with_open_and_closed_messages() {
        // Mail 5 is a conversation with Mini's answer.
        let detail = demo_thread("subject:\"(#5)\"");
        assert_eq!(detail.messages.len(), 2);
        let page = page(&detail, None);
        assert_eq!(page.html.matches("<details class=\"message\"").count(), 2);
        // Mail 5 was read (5 % 3 != 0): only the last is open.
        assert_eq!(page.html.matches("<details class=\"message\" open>").count(), 1);
        assert!(page.html.contains("Danke dir, passt so!"));
        assert!(page.html.contains("<span class=\"key\">An</span>"));
        assert!(!page.html.contains("<script"));
        assert!(page.remote_pictures);
        assert!(page.warning.is_none());
        assert_eq!(page.link_texts.get("https://example.com/").map(String::as_str), Some("Ein Link"));
    }

    #[test]
    fn remote_pictures_go_through_the_app_once_allowed() {
        let detail = demo_thread("subject:\"(#7)\"");
        let blocked = page(&detail, None);
        assert!(blocked.html.contains("src=\"https://example.com/pixel-7.png\""));
        fn proxy(url: &str) -> String {
            format!("uwuimg://picture?url={}", utf8_percent_encode(url, NON_ALPHANUMERIC))
        }
        let allowed = page(&detail, Some(proxy));
        assert!(
            allowed.html.contains("src=\"uwuimg://picture?url=https%3A%2F%2Fexample%2Ecom%2Fpixel%2D7%2Epng\""),
            "{}",
            allowed.html
        );
        // The link stays a link.
        assert!(allowed.html.contains("href=\"https://example.com/\""));
    }

    #[test]
    fn attachments_are_links_the_app_takes() {
        let detail = demo_thread("subject:\"(#7)\"");
        let page = page(&detail, None);
        assert!(page.html.contains("Notizen-7.txt"));
        let id = &detail.messages[0].attachments[0].id;
        let link = attachment_link("save", id);
        assert!(page.html.contains(&link));
        assert_eq!(attachment_action(&link), Some(("save".into(), id.clone())));
        assert_eq!(attachment_action("https://example.com/save/x"), None);
        assert_eq!(attachment_action(&format!("{ATTACHMENT_BASE}run/x")), None);
    }

    #[test]
    fn the_fake_bank_is_called_out_and_its_link_too() {
        let detail = demo_thread("Online-Banking");
        let page = page(&detail, None);
        let warning = page.warning.expect("a warning");
        assert!(warning.starts_with("Vorsicht, das könnte Phishing sein."), "{warning}");
        let link = link_warning("https://sparkasse-sicherheit.example/login", &page.link_texts).unwrap();
        assert!(link.reasons[0].contains("sparkasse.de"), "{:?}", link.reasons);
        assert!(link.reasons[0].contains("sparkasse-sicherheit.example"), "{:?}", link.reasons);
        // A plain link has nothing to say; script links never open.
        let plain = link_warning("https://example.com/", &HashMap::new()).unwrap();
        assert!(plain.reasons.is_empty());
        assert!(link_warning("javascript:alert(1)", &HashMap::new()).is_none());
        let insecure = link_warning("http://example.com/", &HashMap::new()).unwrap();
        assert_eq!(insecure.reasons, ["Die Seite ist nicht verschlüsselt (http)."]);
    }

    #[test]
    fn sizes_read_like_files() {
        assert_eq!(size(512), "512 B");
        assert_eq!(size(1_500), "2 KB");
        assert_eq!(size(2_345_678), "2,3 MB");
    }
}
