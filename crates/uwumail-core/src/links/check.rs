//! Links from mail: only web and mail links open. By default every link asks first
//! ([`check_link`] and [`needs_confirmation`]); links whose visible text names a different
//! address than their target (a typical phishing trick) always do.
//!
//! The same rules as the web view's `lib/links.ts`.

use std::fmt::Write as _;

use serde::Serialize;
use url::Url;
use url::form_urlencoded;

use icu_properties::props::GeneralCategory;

use super::domains::{
    is_ip_address, is_lookalike_host, is_punycode_host, is_shared_host, registrable_domain, unicode_host,
};
use super::redirects::{Redirect, detect_redirect};
use super::safe_links::unwrap_safe_link;
use super::text::{
    category, decode_uri_component, is_format, is_space, starts_with_ignore_case, strip_prefix_ignore_case, trim,
};
use crate::mailto::{self, MailtoDraft};

/// Whether a link from a mail may open at all: web and mail links only.
pub fn is_openable_link(href: &str) -> bool {
    let href = trim(href);
    ["http:", "https:", "mailto:"].iter().any(|scheme| starts_with_ignore_case(href, scheme))
}

fn is_mailto(href: &str) -> bool {
    starts_with_ignore_case(href, "mailto:")
}

fn bare_host(host: &str) -> String {
    let lower = host.to_lowercase();
    let host = lower.strip_prefix("www.").unwrap_or(&lower);
    host.strip_suffix('.').unwrap_or(host).to_string()
}

/// `(?:[a-z0-9-]+\.)+[a-z]{2,}`, without regard to ASCII case: a dotted name ending in letters.
fn is_domain_name(name: &str) -> bool {
    let labels: Vec<&str> = name.split('.').collect();
    let Some((last, rest)) = labels.split_last() else { return false };
    !rest.is_empty()
        && rest.iter().all(|label| !label.is_empty() && label.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
        && last.len() >= 2
        && last.bytes().all(|b| b.is_ascii_alphabetic())
}

/// The domain of `^(?:mailto:)?([^\s@<>]+@((?:[a-z0-9-]+\.)+[a-z]{2,}))$`.
fn email_domain(text: &str) -> Option<&str> {
    let (local, domain) = text.split_once('@')?;
    let valid_local = !local.is_empty() && !local.chars().any(|c| is_space(c) || c == '<' || c == '>');
    (valid_local && !domain.contains('@') && is_domain_name(domain)).then_some(domain)
}

/// The host of `^(?:https?:\/\/)?((?:[a-z0-9-]+\.)+[a-z]{2,})(?::\d+)?(?:[/?#]\S*)?$`.
fn domain_in(text: &str) -> Option<&str> {
    let rest = strip_prefix_ignore_case(text, "https://")
        .or_else(|| strip_prefix_ignore_case(text, "http://"))
        .unwrap_or(text);
    // The host can only end where a port, a path, a query, a fragment or the text begins.
    let length = rest.bytes().take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-')).count();
    let (host, mut after) = rest.split_at(length);
    if !is_domain_name(host) {
        return None;
    }
    if let Some(port) = after.strip_prefix(':') {
        let digits = port.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 {
            return None;
        }
        after = &port[digits..];
    }
    let fits = after.is_empty() || (after.starts_with(['/', '?', '#']) && !after.chars().any(is_space));
    fits.then_some(host)
}

/// The host a link really goes to (for `mailto:` the recipient's domain).
pub fn target_host(href: &str) -> Option<String> {
    let trimmed = trim(href);
    if is_mailto(trimmed) {
        return email_domain(trimmed.split('?').next().unwrap_or_default()).map(bare_host);
    }
    let url = Url::parse(trimmed).ok()?;
    matches!(url.scheme(), "http" | "https").then(|| bare_host(url.host_str().unwrap_or_default()))
}

const TRAILING_PUNCTUATION: &[char] = &['.', ',', ';', ':', '!', '?', ')'];

/// Text without the punctuation a sentence puts after an address ("see paypal.com.").
fn without_trailing_punctuation(text: &str) -> &str {
    text.trim_end_matches(TRAILING_PUNCTUATION)
}

/// The host the visible text claims, if the text looks like an address at all.
pub fn claimed_host(text: &str) -> Option<String> {
    // Strip invisible format characters first (zero-width spaces, soft hyphens): rendered they show
    // nothing, so "paypal<U+200B>.com" reads as paypal.com but would otherwise slip past the check
    // (security-audit W-8).
    let shown: String = text.chars().filter(|c| !is_format(*c) && *c != '\u{AD}').collect();
    let trimmed = without_trailing_punctuation(trim(&shown));
    if trimmed.is_empty() || trimmed.chars().any(is_space) {
        return None;
    }
    if let Some(domain) = email_domain(trimmed) {
        return Some(bare_host(domain));
    }
    domain_in(trimmed).map(bare_host)
}

/// Every recipient host a `mailto:` link would send to: the path and the to/cc/bcc header fields.
fn mailto_hosts(href: &str) -> Vec<String> {
    let Some(rest) = strip_prefix_ignore_case(trim(href), "mailto:") else { return Vec::new() };
    let mut parts = rest.split('?');
    let raw_path = parts.next().unwrap_or_default();
    let query = parts.next().unwrap_or_default();
    // The raw path stays if it is not valid percent-encoding.
    let path = decode_uri_component(raw_path).unwrap_or_else(|| raw_path.to_string());
    let params: Vec<(String, String)> = form_urlencoded::parse(query.as_bytes()).into_owned().collect();
    let mut fields = vec![path];
    for name in ["to", "cc", "bcc"] {
        fields.extend(params.iter().filter(|(key, _)| key == name).map(|(_, value)| value.clone()));
    }
    fields
        .iter()
        .flat_map(|field| field.split(','))
        .filter_map(|address| {
            let address = trim(address);
            let at = address.rfind('@')?;
            (at > 0 && at + 1 < address.len()).then(|| bare_host(&address[at + 1..]))
        })
        .collect()
}

/// A host whose subdomains belong to its owner. "github.io", "co.uk" or "amazonaws.com" in a link
/// text say nothing about who runs a page beneath them.
fn owns_subdomains(host: &str) -> bool {
    !is_shared_host(host) && !is_shared_host(&registrable_domain(host))
}

fn is_below(host: &str, parent: &str) -> bool {
    host.strip_suffix(parent).is_some_and(|rest| rest.ends_with('.'))
}

fn same_site(a: &str, b: &str) -> bool {
    a == b || (is_below(a, b) && owns_subdomains(b)) || (is_below(b, a) && owns_subdomains(a))
}

/// A link whose text shows one address but goes to another.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Misleading {
    pub shown: String,
    pub actual: String,
}

/// Details when the text shows one address but the link goes to another.
pub fn misleading_link(href: &str, text: &str) -> Option<Misleading> {
    let shown = claimed_host(text)?;
    // A mailto: link may carry several recipients -- more in the path or in the cc/bcc fields than
    // the text names. Warn if any recipient host is not the one the text shows (security-audit W-9).
    if is_mailto(trim(href)) {
        let actual = mailto_hosts(href).into_iter().find(|host| !same_site(&shown, host))?;
        return Some(Misleading { shown, actual });
    }
    let actual = target_host(href)?;
    (!same_site(&shown, &actual)).then_some(Misleading { shown, actual })
}

/// Text from a link made safe to show: invisible format and control characters (bidi overrides,
/// zero-width spaces, line breaks) become a visible `<U+202E>` so an address can't visually lie.
pub fn visible_text(text: &str) -> String {
    let mut visible = String::with_capacity(text.len());
    for c in text.chars() {
        let hidden = matches!(
            category(c),
            GeneralCategory::Format
                | GeneralCategory::Control
                | GeneralCategory::LineSeparator
                | GeneralCategory::ParagraphSeparator
        );
        if hidden {
            let _ = write!(visible, "<U+{:04X}>", u32::from(c));
        } else {
            visible.push(c);
        }
    }
    visible
}

/// A web address split for display: the registrable domain gets the emphasis.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UrlParts {
    pub scheme: String,
    /// A user name before the host (`https://bank.example@evil.example/`), a classic disguise.
    pub userinfo: String,
    /// Subdomains, with their trailing dot.
    pub subdomain: String,
    pub domain: String,
    pub port: String,
    /// Path, query and fragment.
    pub rest: String,
}

/// A web address split for display, or `None` for anything but `http` and `https`.
pub fn url_parts(href: &str) -> Option<UrlParts> {
    let url = Url::parse(trim(href)).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let host = url.host_str().unwrap_or_default().to_lowercase();
    let domain = registrable_domain(&host);
    let password = url.password().filter(|password| !password.is_empty());
    let userinfo = if url.username().is_empty() && password.is_none() {
        String::new()
    } else {
        format!("{}{}@", url.username(), if password.is_some() { ":…" } else { "" })
    };
    let userinfo = decode_uri_component(&userinfo).unwrap_or(userinfo);
    let search = url.query().filter(|query| !query.is_empty()).map(|query| format!("?{query}")).unwrap_or_default();
    let hash = url.fragment().filter(|fragment| !fragment.is_empty()).map(|f| format!("#{f}")).unwrap_or_default();
    Some(UrlParts {
        scheme: format!("{}://", url.scheme()),
        userinfo: visible_text(&userinfo),
        subdomain: host.get(..host.len().saturating_sub(domain.len())).unwrap_or_default().to_string(),
        domain,
        port: url.port().map(|port| format!(":{port}")).unwrap_or_default(),
        rest: visible_text(&format!("{}{search}{hash}", url.path())),
    })
}

/// Whether a checked link goes to a web page or starts a mail.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LinkKind {
    Web,
    Mail,
}

/// Everything the app knows about a link from a mail before it opens.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkCheck {
    /// The link as written in the mail, or the original address of a Microsoft Safe Link; this is
    /// what shows, opens and gets copied.
    pub href: String,
    /// Host of the Microsoft Safe Links wrapper that was taken off, or `None`.
    pub safe_link: Option<String>,
    pub kind: LinkKind,
    /// Lower-case ASCII (`xn--`) host of a web link.
    pub host: Option<String>,
    /// The host with internationalized labels decoded, when it has any.
    pub unicode_host: Option<String>,
    pub lookalike: bool,
    /// Plain http: the connection can be read and changed on the way.
    pub insecure: bool,
    /// A user name before the host.
    pub userinfo: bool,
    pub misleading: Option<Misleading>,
    pub redirect: Option<Redirect>,
    pub mailto: Option<MailtoDraft>,
    /// The domain the reader may stop being asked about, or `None` where that is not offered:
    /// disguised, plain http, internationalized or lookalike hosts, IP addresses, shared hosting.
    pub rememberable: Option<String>,
}

/// Checks a link from a mail with its visible text, or returns `None` for links that never open.
///
/// `safe_link` names the Safe Links host the reader already took off the link (see
/// [`super::safe_links`]); a link still wrapped in one is unwrapped here, so every check looks at
/// the original address. The recipients of a mail link are read by [`crate::mailto::parse`].
pub fn check_link(href: &str, text: &str, safe_link: Option<&str>) -> Option<LinkCheck> {
    let written = trim(href);
    if !is_openable_link(written) {
        return None;
    }
    // Every check below looks at the original address, not at Microsoft's wrapper around it.
    let safe = unwrap_safe_link(written);
    let trimmed = safe.as_ref().map_or(written, |safe| safe.url.as_str()).to_string();
    let safe_link = safe.map(|safe| safe.wrapper).or_else(|| safe_link.map(str::to_string));
    let misleading = misleading_link(&trimmed, text);
    if is_mailto(&trimmed) {
        let mailto = mailto::parse(&trimmed)?;
        return Some(LinkCheck {
            href: trimmed,
            safe_link,
            kind: LinkKind::Mail,
            host: None,
            unicode_host: None,
            lookalike: false,
            insecure: false,
            userinfo: false,
            misleading,
            redirect: None,
            mailto: Some(mailto),
            rememberable: None,
        });
    }
    let url = Url::parse(&trimmed).ok()?;
    let lower = url.host_str().unwrap_or_default().to_lowercase();
    let host = lower.strip_suffix('.').unwrap_or(&lower).to_string();
    let punycode = is_punycode_host(&host);
    let lookalike = punycode && is_lookalike_host(&host);
    let insecure = url.scheme() == "http";
    let userinfo = !url.username().is_empty() || url.password().is_some_and(|password| !password.is_empty());
    let domain = registrable_domain(&host);
    let redirect = detect_redirect(&trimmed);
    // A link that passes through a redirect goes somewhere else than its domain says, so trusting
    // the domain would wave through wherever it forwards to (security-audit W-13).
    let rememberable = (redirect.is_none()
        && misleading.is_none()
        && !insecure
        && !punycode
        && !userinfo
        && !is_ip_address(&host)
        && domain.contains('.')
        && !is_shared_host(&domain))
    .then_some(domain);
    Some(LinkCheck {
        href: trimmed,
        safe_link,
        kind: LinkKind::Web,
        unicode_host: punycode.then(|| unicode_host(&host)),
        host: Some(host),
        lookalike,
        insecure,
        userinfo,
        misleading,
        redirect,
        mailto: None,
        rememberable,
    })
}

/// How the reader wants links from mail handled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LinkPreferences<'a> {
    /// Ask before opening links from mail (the setting "linkConfirm").
    pub confirm: bool,
    /// Domains the reader chose to stop being asked about.
    pub domains: &'a [String],
}

/// Whether a link opens right away or the dialog asks first. Disguised links always ask: text that
/// names another address, a host that only looks like a Latin one, and a user name in front of
/// the host (security-audit W-14).
pub fn needs_confirmation(check: &LinkCheck, preferences: &LinkPreferences<'_>) -> bool {
    if check.misleading.is_some() || check.lookalike || check.userinfo {
        return true;
    }
    if !preferences.confirm {
        return false;
    }
    check.rememberable.as_ref().is_none_or(|domain| !preferences.domains.contains(domain))
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::super::text::encode_uri_component;
    use super::*;
    use crate::model::Address;

    fn misleading(shown: &str, actual: &str) -> Option<Misleading> {
        Some(Misleading { shown: shown.into(), actual: actual.into() })
    }

    fn check(href: &str, text: &str) -> LinkCheck {
        check_link(href, text, None).unwrap()
    }

    // links.test.ts

    #[test]
    fn opens_only_web_and_mail_links() {
        assert!(is_openable_link("https://uwumail.example"));
        assert!(is_openable_link("mailto:leni@example.com"));
        assert!(!is_openable_link("javascript:alert(1)"));
        assert!(!is_openable_link("file:///C:/Windows/System32/calc.exe"));
    }

    #[test]
    fn reads_the_real_and_the_claimed_host() {
        assert_eq!(target_host("https://www.PayPal.de/login?x=1").as_deref(), Some("paypal.de"));
        assert_eq!(target_host("mailto:hilfe@bank.example?subject=Hi").as_deref(), Some("bank.example"));
        assert_eq!(claimed_host("www.paypal.de").as_deref(), Some("paypal.de"));
        assert_eq!(claimed_host("https://paypal.de/konto.").as_deref(), Some("paypal.de"));
        assert_eq!(claimed_host("Hier klicken"), None);
        assert_eq!(claimed_host("support@bank.example").as_deref(), Some("bank.example"));
    }

    #[test]
    fn flags_text_that_names_another_site_than_the_target() {
        assert_eq!(
            misleading_link("https://paypa1-login.xyz/de", "paypal.de"),
            misleading("paypal.de", "paypa1-login.xyz")
        );
        assert_eq!(misleading_link("https://mail.paypal.de/abc", "www.paypal.de"), None);
        assert_eq!(misleading_link("https://tracking.example/r?u=1", "Jetzt ansehen"), None);
        assert_eq!(
            misleading_link("mailto:evil@phish.example", "service@bank.example"),
            misleading("bank.example", "phish.example")
        );
    }

    #[test]
    fn doesnt_let_a_shared_or_public_name_in_the_text_vouch_for_pages_beneath_it() {
        assert_eq!(
            misleading_link("https://evil.github.io/login", "github.io"),
            misleading("github.io", "evil.github.io")
        );
        assert_eq!(
            misleading_link("https://bank.co.uk.evil.co.uk/", "co.uk").map(|m| m.actual).as_deref(),
            Some("bank.co.uk.evil.co.uk")
        );
        assert_eq!(
            misleading_link("https://phish.s3.amazonaws.com/", "s3.amazonaws.com").map(|m| m.actual).as_deref(),
            Some("phish.s3.amazonaws.com")
        );
        // A site's own name still covers its subdomains, and a page on a platform covers itself.
        assert_eq!(misleading_link("https://login.shop.example/", "shop.example"), None);
        assert_eq!(misleading_link("https://docs.mini.github.io/", "mini.github.io"), None);
    }

    #[test]
    fn sees_through_invisible_characters_in_the_link_text() {
        // W-8
        assert_eq!(
            misleading_link("https://evil.example/", "paypal\u{200B}.com"),
            misleading("paypal.com", "evil.example")
        );
        assert_eq!(
            misleading_link("https://evil.example/", "pay\u{AD}pal.com"),
            misleading("paypal.com", "evil.example")
        );
        assert_eq!(claimed_host("paypal\u{2060}.com").as_deref(), Some("paypal.com"));
    }

    #[test]
    fn checks_every_mailto_recipient_not_only_the_first() {
        // W-9
        assert_eq!(
            misleading_link("mailto:service@bank.example?bcc=x@phish.example", "service@bank.example"),
            misleading("bank.example", "phish.example")
        );
        assert_eq!(
            misleading_link("mailto:service@bank.example,x@phish.example", "service@bank.example"),
            misleading("bank.example", "phish.example")
        );
        // Every recipient is the claimed site: nothing to warn about.
        assert_eq!(misleading_link("mailto:sales@bank.example?cc=help@bank.example", "bank.example"), None);
    }

    // In links.test.ts twice, under "links" and "link text punctuation"; ported once.
    #[test]
    fn drops_the_punctuation_after_an_address_in_the_text() {
        assert_eq!(claimed_host("bank.example?!").as_deref(), Some("bank.example"));
        assert_eq!(claimed_host("bank.example.);").as_deref(), Some("bank.example"));
        assert_eq!(claimed_host("..."), None);
    }

    // Regression (security-audit WEBMAIL-1): link text ending in a long run of punctuation froze the
    // tab for seconds each time the pointer crossed the link, as `/[.,;:!?)]+$/` retried from every
    // position of the run. Both copies in links.test.ts, one through checkLink, one through
    // misleadingLink.
    #[test]
    fn stays_fast_on_link_text_with_a_long_run_of_punctuation() {
        let started = Instant::now();
        assert_eq!(claimed_host(&format!("a{}x", ".".repeat(200_000))), None);
        assert_eq!(claimed_host(&format!("bank.example{}", ":)".repeat(100_000))).as_deref(), Some("bank.example"));
        let text = format!("bank.example{}", "!".repeat(200_000));
        assert_eq!(check("https://phish.example/", &text).misleading, misleading("bank.example", "phish.example"));
        assert_eq!(misleading_link("https://phish.example/", &text), misleading("bank.example", "phish.example"));
        assert!(started.elapsed().as_millis() < 1000);
    }

    // linkCheck.test.ts

    const RLO: char = '\u{202E}';

    #[test]
    fn shows_invisible_and_direction_characters_instead_of_obeying_them() {
        assert_eq!(visible_text(&format!("invoice{RLO}fdp.exe")), "invoice<U+202E>fdp.exe");
        assert_eq!(visible_text("a\u{200B}b\nc"), "a<U+200B>b<U+000A>c");
        assert_eq!(visible_text("https://example.org/ok"), "https://example.org/ok");
    }

    #[test]
    fn splits_an_address_so_the_registrable_domain_stands_out() {
        assert_eq!(
            url_parts("https://mail.shop.example.co.uk:8443/a/b?c=d#e"),
            Some(UrlParts {
                scheme: "https://".into(),
                userinfo: String::new(),
                subdomain: "mail.shop.".into(),
                domain: "example.co.uk".into(),
                port: ":8443".into(),
                rest: "/a/b?c=d#e".into(),
            })
        );
        let disguised = url_parts("https://bank.example:secret@evil.example/").unwrap();
        assert_eq!(disguised.userinfo, "bank.example:…@");
        assert_eq!(disguised.domain, "evil.example");
        assert_eq!(url_parts(&format!("https://example.org/{RLO}x")).unwrap().rest, "/%E2%80%AEx");
        assert_eq!(url_parts("mailto:a@example.org"), None);
        assert_eq!(url_parts("nonsense"), None);
    }

    #[test]
    fn only_checks_web_and_mail_links() {
        assert_eq!(check_link("javascript:alert(1)", "", None), None);
        assert_eq!(check_link("file:///etc/passwd", "", None), None);
        assert_eq!(check_link("#top", "", None), None);
    }

    #[test]
    fn offers_to_remember_the_domain_of_an_ordinary_https_link() {
        let link = check(" https://news.shop.example/deal ", "Zum Angebot");
        assert_eq!(link.href, "https://news.shop.example/deal");
        assert_eq!(link.kind, LinkKind::Web);
        assert_eq!(link.host.as_deref(), Some("news.shop.example"));
        assert!(!link.insecure);
        assert_eq!(link.misleading, None);
        assert_eq!(link.rememberable.as_deref(), Some("shop.example"));
    }

    #[test]
    fn never_offers_it_for_disguised_http_international_user_name_ip_or_shared_hosts() {
        assert_eq!(check("https://evil.example/", "www.bank.example").rememberable, None);
        let insecure = check("http://shop.example/", "");
        assert!(insecure.insecure);
        assert_eq!(insecure.rememberable, None);
        let lookalike = check("https://xn--pypal-4ve.example/konto", "");
        assert_eq!(lookalike.unicode_host.as_deref(), Some("p\u{430}ypal.example"));
        assert!(lookalike.lookalike);
        assert_eq!(lookalike.rememberable, None);
        let international = check("https://www.xn--mnchen-3ya.example/", "");
        assert_eq!(international.unicode_host.as_deref(), Some("www.münchen.example"));
        assert!(!international.lookalike);
        assert_eq!(international.rememberable, None);
        let userinfo = check("https://bank.example@evil.example/", "");
        assert!(userinfo.userinfo);
        assert_eq!(userinfo.rememberable, None);
        assert_eq!(check("https://192.0.2.10/login", "").rememberable, None);
        assert_eq!(check("https://bucket.s3.amazonaws.com/x", "").rememberable, None);
    }

    #[test]
    fn reads_mail_links_and_their_recipients() {
        let link = check("mailto:hallo@cafe.example?cc=team@cafe.example&subject=Tisch%20reservieren", "");
        assert_eq!(link.kind, LinkKind::Mail);
        assert_eq!(link.rememberable, None);
        let address = |email: &str| Address { name: None, email: email.into() };
        assert_eq!(
            link.mailto,
            Some(MailtoDraft {
                to: vec![address("hallo@cafe.example")],
                cc: vec![address("team@cafe.example")],
                bcc: Vec::new(),
                subject: "Tisch reservieren".into(),
                body: String::new(),
            })
        );
    }

    #[test]
    fn checks_shows_and_opens_the_original_address_of_a_microsoft_safe_link() {
        let safe = format!(
            "https://eur01.safelinks.protection.outlook.com/?url={}&data=05%7C02&reserved=0",
            encode_uri_component("https://news.shop.example/deal")
        );
        let link = check(&safe, "news.shop.example");
        assert_eq!(link.href, "https://news.shop.example/deal");
        assert_eq!(link.safe_link.as_deref(), Some("eur01.safelinks.protection.outlook.com"));
        assert_eq!(link.host.as_deref(), Some("news.shop.example"));
        assert_eq!(link.misleading, None);
        assert_eq!(link.redirect, None);
        assert_eq!(link.rememberable.as_deref(), Some("shop.example"));
        assert_eq!(check("https://news.shop.example/deal", "").safe_link, None);
        // The usual checks look at the original: disguised text, plain http and redirects inside.
        let disguised = format!(
            "https://eur01.safelinks.protection.outlook.com/?url={}",
            encode_uri_component("http://evil.example/")
        );
        let link = check(&disguised, "www.bank.example");
        assert_eq!(link.href, "http://evil.example/");
        assert!(link.insecure);
        assert_eq!(link.misleading, misleading("bank.example", "evil.example"));
        assert_eq!(link.rememberable, None);
        let tracked = format!(
            "https://eur01.safelinks.protection.outlook.com/?url={}",
            encode_uri_component("https://www.google.com/url?q=https://end.example/")
        );
        let redirect = check(&tracked, "").redirect.unwrap();
        assert_eq!(redirect.via, ["www.google.com"]);
        assert_eq!(redirect.target.as_deref(), Some("https://end.example/"));
    }

    #[test]
    fn carries_what_a_redirect_link_reveals() {
        assert_eq!(
            check("https://www.google.com/url?q=https://end.example/", "").redirect.and_then(|r| r.target).as_deref(),
            Some("https://end.example/")
        );
    }

    fn preferences(confirm: bool, domains: &[String]) -> LinkPreferences<'_> {
        LinkPreferences { confirm, domains }
    }

    fn domains(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn asks_by_default() {
        let web = check("https://shop.example/", "Shop");
        let mail = check("mailto:a@shop.example", "");
        assert!(needs_confirmation(&web, &preferences(true, &[])));
        assert!(needs_confirmation(&mail, &preferences(true, &domains(&["shop.example"]))));
    }

    #[test]
    fn skips_remembered_domains_but_only_for_links_that_could_be_remembered() {
        let web = check("https://shop.example/", "Shop");
        let insecure = check("http://shop.example/", "");
        assert!(!needs_confirmation(&web, &preferences(true, &domains(&["shop.example"]))));
        assert!(needs_confirmation(&insecure, &preferences(true, &domains(&["shop.example"]))));
        assert!(needs_confirmation(&web, &preferences(true, &domains(&["other.example"]))));
    }

    #[test]
    fn opens_right_away_when_asking_is_off() {
        for (href, text) in
            [("https://shop.example/", "Shop"), ("http://shop.example/", ""), ("mailto:a@shop.example", "")]
        {
            assert!(!needs_confirmation(&check(href, text), &preferences(false, &[])), "{href}");
        }
    }

    #[test]
    fn always_asks_for_disguised_links() {
        let disguised = check("https://evil.example/", "shop.example");
        let evil = domains(&["evil.example"]);
        assert!(needs_confirmation(&disguised, &preferences(false, &evil)));
        assert!(needs_confirmation(&disguised, &preferences(true, &evil)));
        let lookalike = check("https://xn--pypal-4ve.example/konto", "");
        let userinfo = check("https://bank.example@evil.example/", "");
        assert!(needs_confirmation(&lookalike, &preferences(false, &[])));
        assert!(needs_confirmation(&userinfo, &preferences(false, &evil)));
    }

    #[test]
    fn asks_through_a_remembered_domain_when_the_link_forwards_elsewhere() {
        let shop = domains(&["shop.example"]);
        let forwarding = check("https://shop.example/out?url=https%3A%2F%2Fevil.example%2F", "");
        assert_eq!(forwarding.redirect.as_ref().and_then(|r| r.target.as_deref()), Some("https://evil.example/"));
        assert_eq!(forwarding.rememberable, None);
        assert!(needs_confirmation(&forwarding, &preferences(true, &shop)));
        let within = check("https://shop.example/login?next=https%3A%2F%2Fshop.example%2Fcart", "");
        assert_eq!(within.redirect, None);
        assert!(!needs_confirmation(&within, &preferences(true, &shop)));
    }
}
