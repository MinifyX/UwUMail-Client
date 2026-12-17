//! Where a wrapped link goes, read from the link alone. Nothing is ever fetched: link scanners,
//! click trackers and redirect services often carry their destination in the address itself, and
//! where they don't, the reader at least learns that the link passes through such a service.
//! The result is information only. What opens is always the real href.
//!
//! The same rules as the web view's `lib/redirects.ts`.

use std::collections::HashMap;

use base64::Engine as _;
use base64::alphabet;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};
use serde::Serialize;
use url::Url;

use super::domains::registrable_domain;
use super::text::{decode_uri_component, starts_with_ignore_case, trim};

/// What kind of service hides a link's destination.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RedirectService {
    /// Click tracking of a newsletter service.
    Tracking,
    /// A link scanner or a short link.
    Service,
}

/// The innermost address of a redirect, where it belongs to a service that hides where it goes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HiddenTarget {
    pub service: RedirectService,
    pub host: String,
}

/// What a link reveals about where it leads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Redirect {
    /// Hosts of the services the link passes through, outermost first, whose destination could be read.
    pub via: Vec<String>,
    /// The innermost destination read from the link, or `None` when none could be read.
    pub target: Option<String>,
    /// The innermost address belongs to a service that hides where it goes.
    pub hidden: Option<HiddenTarget>,
}

/// Wrappers inside wrappers are unwrapped this deep.
const MAX_LEVELS: usize = 3;

/// Query parameters that carry the destination of common redirect links.
const TARGET_PARAMS: &[&str] = &[
    "url",
    "u",
    "q",
    "target",
    "dest",
    "destination",
    "redirect",
    "redirect_url",
    "redirect_uri",
    "goto",
    "link",
    "r",
    "to",
];

/// The first value of a query parameter.
fn param(url: &Url, name: &str) -> Option<String> {
    url.query_pairs().find(|(key, _)| key == name).map(|(_, value)| value.into_owned())
}

/// Newsletter hosts whose click links never show the destination:
/// `(?:.+\.)?(?:klclick\d?\.com|mjt\.lu|cmail\d+\.com|createsend\d*\.com)`.
fn is_newsletter_click_host(host: &str) -> bool {
    let digits = |text: &str| text.bytes().all(|b| b.is_ascii_digit());
    let matches = |name: &str| {
        name == "mjt.lu"
            || name.strip_suffix(".com").is_some_and(|name| {
                name.strip_prefix("klclick").is_some_and(|n| n.len() <= 1 && digits(n))
                    || name.strip_prefix("cmail").is_some_and(|n| !n.is_empty() && digits(n))
                    || name.strip_prefix("createsend").is_some_and(digits)
            })
    };
    if matches(host) {
        return true;
    }
    // Every name above has exactly two labels, so a subdomain ends in the last two.
    let mut dots = host.rmatch_indices('.');
    match (dots.next(), dots.next()) {
        (Some(_), Some((at, _))) => at > 0 && matches(&host[at + 1..]),
        _ => false,
    }
}

/// Click tracking of newsletter services: the destination sits on their server, not in the link.
fn is_tracking(url: &Url, host: &str) -> bool {
    let path = url.path().to_lowercase();
    if host.ends_with(".list-manage.com") {
        return true; // Mailchimp
    }
    if host.ends_with("ct.sendgrid.net") || (path.starts_with("/ls/click") && param(url, "upn").is_some()) {
        return true; // SendGrid, also on its customers' own link domains
    }
    if host == "hubspotlinks.com" || host.ends_with(".hubspotlinks.com") {
        return true;
    }
    if host == "mandrillapp.com" && path.starts_with("/track/click") {
        return true;
    }
    is_newsletter_click_host(host)
}

/// Link scanners and short links that hide the destination.
fn is_hiding_service(host: &str) -> bool {
    for scanner in ["mimecast.com", "mimecastprotect.com"] {
        if host == scanner || host.strip_suffix(scanner).is_some_and(|rest| rest.ends_with('.')) {
            return true;
        }
    }
    ["bit.ly", "t.co", "tinyurl.com", "ow.ly", "buff.ly", "rebrand.ly", "lnkd.in", "is.gd", "cutt.ly"].contains(&host)
}

/// An absolute `http` or `https` address.
pub(crate) fn web_url(value: &str) -> Option<Url> {
    let url = Url::parse(value).ok()?;
    matches!(url.scheme(), "http" | "https").then_some(url)
}

/// The value without its `=` padding.
fn without_padding(value: &str) -> &str {
    value.trim_end_matches('=')
}

/// Base64 (standard or URL alphabet, padded or not) that decodes to UTF-8 text, read like the
/// browser's `atob` and a strict `TextDecoder` (which drops a leading byte order mark).
fn base64_text(value: &str) -> Option<String> {
    const FORGIVING: GeneralPurpose = GeneralPurpose::new(
        &alphabet::STANDARD,
        GeneralPurposeConfig::new()
            .with_decode_allow_trailing_bits(true)
            .with_decode_padding_mode(DecodePaddingMode::RequireNone),
    );
    let normal = value.replace('-', "+").replace('_', "/");
    let bytes = FORGIVING.decode(without_padding(&normal)).ok()?;
    let text = String::from_utf8(bytes).ok()?;
    Some(match text.strip_prefix('\u{FEFF}') {
        Some(rest) => rest.to_string(),
        None => text,
    })
}

/// Whether a value starts with `http://` or `https://`, in any case.
fn is_web_address(value: &str) -> bool {
    starts_with_ignore_case(value, "http://") || starts_with_ignore_case(value, "https://")
}

/// `^aHR0c[A-Za-z0-9+/_-]{6,}={0,2}$`: base64 that starts like "http" does.
fn looks_like_base64_web_address(value: &str) -> bool {
    let Some(rest) = value.strip_prefix("aHR0c") else { return false };
    let body = rest.trim_end_matches('=');
    rest.len() - body.len() <= 2
        && body.len() >= 6
        && body.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'_' | b'-'))
}

/// A parameter value that is itself a web address: plain, percent-encoded once more, or base64.
pub fn embedded_url(value: &str) -> Option<Url> {
    let mut candidate = trim(value).to_string();
    for _ in 0..3 {
        if !starts_with_ignore_case(&candidate, "http%3a") && !starts_with_ignore_case(&candidate, "https%3a") {
            break;
        }
        candidate = decode_uri_component(&candidate)?;
    }
    if is_web_address(&candidate) {
        return web_url(&candidate);
    }
    // "aHR0c" is how "http" starts in base64.
    if looks_like_base64_web_address(&candidate)
        && let Some(decoded) = base64_text(&candidate)
        && is_web_address(&decoded)
    {
        return web_url(&decoded);
    }
    None
}

/// Proofpoint URL Defense v1/v2 (`?u=` with `-XX` for `%XX` and `_` for `/`) and v3 (`/v3/__…__;…`).
fn proofpoint(url: &Url) -> Option<Url> {
    let path = url.path();
    if path.starts_with("/v3/") {
        return proofpoint_v3(url.as_str());
    }
    let encoded = param(url, "u").filter(|encoded| !encoded.is_empty())?;
    if path.starts_with("/v1/") {
        return embedded_url(&encoded);
    }
    if !path.starts_with("/v2/") {
        return None;
    }
    let slashed = encoded.replace('_', "/");
    let bytes = slashed.as_bytes();
    let mut escaped = String::with_capacity(slashed.len());
    let mut index = 0;
    while index < slashed.len() {
        let hex = bytes.get(index + 1..index + 3).filter(|pair| pair.iter().all(u8::is_ascii_hexdigit));
        if bytes[index] == b'-'
            && let Some(hex) = hex
        {
            escaped.push('%');
            escaped.extend(hex.iter().map(|b| *b as char));
            index += 3;
        } else {
            let c = slashed[index..].chars().next().unwrap_or_default();
            escaped.push(c);
            index += c.len_utf8();
        }
    }
    web_url(&decode_uri_component(&escaped)?)
}

const V3_RUN_LENGTHS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

fn is_v3_encoded(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=' | b'_' | b'-')
}

/// The parts of `/v3/__<wrapped>__;<encoded>!`, read like `/\/v3\/__(.+?)__;([A-Za-z0-9+/=_-]*)!/`
/// would, in one pass. The regex tried every `/v3/__` and every `__;` after it again and again and
/// froze the tab on a crafted link (security-audit WEBMAIL-1). A `href` never holds a line break,
/// so the regex's `.` and any character are the same here.
fn v3_parts(href: &str) -> Option<(&str, &str)> {
    // A later `/v3/__` sees only `__;` the first one already tried, so the first is the only one to read.
    let start = href.find("/v3/__")?;
    let wrapped_start = start + "/v3/__".len();
    let bytes = href.as_bytes();
    // How far the encoded characters after an earlier `__;` reached. A later `__;` inside that run
    // ends at the same place, which is not a `!`, so it is not read again.
    let mut reached = 0;
    let mut from = wrapped_start + 1;
    while let Some(found) = href.get(from..).and_then(|rest| rest.find("__;")) {
        let end = from + found;
        let encoded_start = end + "__;".len();
        let mut pos = encoded_start.max(reached);
        while pos < bytes.len() && is_v3_encoded(bytes[pos]) {
            pos += 1;
        }
        if bytes.get(pos) == Some(&b'!') {
            return Some((&href[wrapped_start..end], &href[encoded_start..pos]));
        }
        reached = pos;
        from = end + 1;
    }
    None
}

/// v3 swaps some characters for `*` (or `**X` for a run) and lists them, base64, after `__;`.
fn proofpoint_v3(href: &str) -> Option<Url> {
    let (wrapped, encoded) = v3_parts(href)?;
    let replacements: Vec<char> =
        if encoded.is_empty() { Vec::new() } else { base64_text(encoded).unwrap_or_default().chars().collect() };
    let chars: Vec<char> = wrapped.chars().collect();
    let mut restored = String::with_capacity(wrapped.len());
    let mut next = 0;
    let mut index = 0;
    while index < chars.len() {
        if chars[index] != '*' {
            restored.push(chars[index]);
            index += 1;
            continue;
        }
        // `\*\*(.)|\*`: the regex's `.` takes anything but a line break.
        let run = chars
            .get(index + 2)
            .copied()
            .filter(|run| chars[index + 1] == '*' && !matches!(run, '\n' | '\r' | '\u{2028}' | '\u{2029}'));
        index += if run.is_some() { 3 } else { 1 };
        let length = match run {
            None => 1,
            Some(run) => V3_RUN_LENGTHS.find(run).map_or(1, |position| position + 2),
        };
        if (length < 2 && run.is_some()) || next + length > replacements.len() {
            continue;
        }
        restored.extend(&replacements[next..next + length]);
        next += length;
    }
    web_url(&restored)
}

enum Step {
    Target(Url),
    Hidden(RedirectService),
}

fn host_of(url: &Url) -> String {
    url.host_str().unwrap_or_default().to_lowercase()
}

fn unwrap(url: &Url) -> Option<Step> {
    let host = host_of(url);
    if host == "urldefense.com" || host == "urldefense.proofpoint.com" {
        return Some(proofpoint(url).map_or(Step::Hidden(RedirectService::Service), Step::Target));
    }
    if is_tracking(url, &host) {
        return Some(Step::Hidden(RedirectService::Tracking));
    }
    if is_hiding_service(&host) {
        return Some(Step::Hidden(RedirectService::Service));
    }
    let site = registrable_domain(&host);
    let mut params: HashMap<String, String> = HashMap::new();
    for (key, value) in url.query_pairs() {
        params.entry(key.to_lowercase()).or_insert_with(|| value.into_owned());
    }
    for name in TARGET_PARAMS {
        // A site sending its own visitors on within itself (`/login?redirect=…`) is no redirect worth naming.
        if let Some(value) = params.get(*name).filter(|value| !value.is_empty())
            && let Some(target) = embedded_url(value)
            && registrable_domain(target.host_str().unwrap_or_default()) != site
        {
            return Some(Step::Target(target));
        }
    }
    None
}

/// What a link reveals about where it leads, or `None` for a plain link.
pub fn detect_redirect(href: &str) -> Option<Redirect> {
    let mut current = web_url(trim(href))?;
    let mut via = Vec::new();
    let mut hidden = None;
    for level in 0..=MAX_LEVELS {
        let Some(step) = unwrap(&current) else { break };
        match step {
            Step::Hidden(service) => {
                hidden = Some(HiddenTarget { service, host: host_of(&current) });
                break;
            }
            Step::Target(url) => {
                if level == MAX_LEVELS {
                    break;
                }
                via.push(host_of(&current));
                current = url;
            }
        }
    }
    if via.is_empty() && hidden.is_none() {
        return None;
    }
    let target = (!via.is_empty()).then(|| current.as_str().to_string());
    Some(Redirect { via, target, hidden })
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::super::text::encode_uri_component;
    use super::*;

    fn target(href: &str) -> Option<String> {
        detect_redirect(href).and_then(|redirect| redirect.target)
    }

    fn hidden_service(href: &str) -> Option<RedirectService> {
        detect_redirect(href).and_then(|redirect| redirect.hidden).map(|hidden| hidden.service)
    }

    fn via(hosts: &[&str]) -> Vec<String> {
        hosts.iter().map(|host| host.to_string()).collect()
    }

    fn hidden_by_urldefense() -> Option<Redirect> {
        Some(Redirect {
            via: Vec::new(),
            target: None,
            hidden: Some(HiddenTarget { service: RedirectService::Service, host: "urldefense.com".into() }),
        })
    }

    #[test]
    fn leaves_plain_links_alone() {
        assert_eq!(detect_redirect("https://shop.example/sets/bubblegum"), None);
        assert_eq!(detect_redirect("https://shop.example/search?q=keycaps"), None);
        assert_eq!(detect_redirect("mailto:someone@example.org"), None);
    }

    #[test]
    fn reads_outlook_safelinks() {
        let href = "https://eur01.safelinks.protection.outlook.com/?url=https%3A%2F%2Fwanders.example%2Fclip%3Fv%3D2&data=05%7C01&reserved=0";
        assert_eq!(
            detect_redirect(href),
            Some(Redirect {
                via: via(&["eur01.safelinks.protection.outlook.com"]),
                target: Some("https://wanders.example/clip?v=2".into()),
                hidden: None,
            })
        );
    }

    #[test]
    fn reads_google_facebook_linkedin_and_slack_redirects() {
        assert_eq!(
            target("https://www.google.com/url?q=https://mood.example/a&sa=D").as_deref(),
            Some("https://mood.example/a")
        );
        assert_eq!(
            target("https://www.google.de/url?url=https%3A%2F%2Fmood.example%2Fb").as_deref(),
            Some("https://mood.example/b")
        );
        assert_eq!(
            target("https://l.facebook.com/l.php?u=https%3A%2F%2Fnews.example%2Fpost&h=AT0").as_deref(),
            Some("https://news.example/post")
        );
        assert_eq!(
            target("https://www.linkedin.com/redir/redirect?url=https%3A%2F%2Fjobs.example%2F1").as_deref(),
            Some("https://jobs.example/1")
        );
        assert_eq!(
            target("https://slack-redir.net/link?url=https%3A%2F%2Fdocs.example").as_deref(),
            Some("https://docs.example/")
        );
    }

    #[test]
    fn reads_the_common_parameter_names_in_any_case() {
        for name in ["target", "dest", "destination", "redirect", "redirect_uri", "goto", "link", "r", "to"] {
            assert_eq!(
                target(&format!("https://go.tracker.example/c?{name}=https%3A%2F%2Fend.example%2F")).as_deref(),
                Some("https://end.example/"),
                "{name}"
            );
        }
        assert_eq!(
            target("https://go.tracker.example/c?URL=https://end.example/x").as_deref(),
            Some("https://end.example/x")
        );
    }

    #[test]
    fn decodes_doubly_encoded_and_base64_destinations() {
        assert_eq!(
            target("https://go.tracker.example/c?u=https%253A%252F%252Fend.example%252Fpath").as_deref(),
            Some("https://end.example/path")
        );
        assert_eq!(
            target("https://go.tracker.example/c?r=aHR0cHM6Ly9iZWlzcGllbC5leGFtcGxlL3BmYWQ_YT0x").as_deref(),
            Some("https://beispiel.example/pfad?a=1")
        );
    }

    #[test]
    fn ignores_a_site_sending_visitors_on_within_itself() {
        assert_eq!(detect_redirect("https://shop.example/login?redirect=https://www.shop.example/account"), None);
    }

    #[test]
    fn reads_proofpoint_url_defense_v2_and_v3() {
        assert_eq!(
            target("https://urldefense.proofpoint.com/v2/url?u=https-3A__intranet.example_path-3Fa-3D1&d=DwMF&c=x")
                .as_deref(),
            Some("https://intranet.example/path?a=1")
        );
        assert_eq!(
            target("https://urldefense.com/v3/__https://mood.example/playlist__;!!AbC!xyz$").as_deref(),
            Some("https://mood.example/playlist")
        );
        // A `*` stands for a character listed, base64, after `__;`: here a "+".
        assert_eq!(
            target("https://urldefense.com/v3/__https://mood.example/a*b__;Kw!!AbC!xyz$").as_deref(),
            Some("https://mood.example/a+b")
        );
        // `**X` stands for a run of characters; "A" means two.
        assert_eq!(
            target("https://urldefense.com/v3/__https://mood.example/a**Ab__;KyY!!AbC!xyz$").as_deref(),
            Some("https://mood.example/a+&b")
        );
    }

    #[test]
    fn names_services_that_hide_the_destination() {
        assert_eq!(
            detect_redirect("https://pixelparts.us1.list-manage.com/track/click?u=abc&id=def"),
            Some(Redirect {
                via: Vec::new(),
                target: None,
                hidden: Some(HiddenTarget {
                    service: RedirectService::Tracking,
                    host: "pixelparts.us1.list-manage.com".into()
                }),
            })
        );
        assert_eq!(hidden_service("https://u123.ct.sendgrid.net/ls/click?upn=xyz"), Some(RedirectService::Tracking));
        assert_eq!(hidden_service("https://links.shop.example/ls/click?upn=xyz"), Some(RedirectService::Tracking));
        assert_eq!(hidden_service("https://d1abc.na1.hubspotlinks.com/Ctc/abc"), Some(RedirectService::Tracking));
        assert_eq!(
            hidden_service("https://protect-eu.mimecast.com/s/abcdef?domain=end.example"),
            Some(RedirectService::Service)
        );
        assert_eq!(
            detect_redirect("https://bit.ly/3abcdef").and_then(|redirect| redirect.hidden),
            Some(HiddenTarget { service: RedirectService::Service, host: "bit.ly".into() })
        );
        assert_eq!(hidden_service("https://urldefense.com/v3/garbage"), Some(RedirectService::Service));
    }

    #[test]
    fn unwraps_nested_wrappers_up_to_three_levels() {
        let inner = "https://urldefense.com/v3/__https://mood.example/playlist__;!!AbC!xyz$";
        let google = format!("https://www.google.com/url?q={}", encode_uri_component(inner));
        assert_eq!(
            detect_redirect(&google),
            Some(Redirect {
                via: via(&["www.google.com", "urldefense.com"]),
                target: Some("https://mood.example/playlist".into()),
                hidden: None,
            })
        );
        let tracked = format!(
            "https://eur01.safelinks.protection.outlook.com/?url={}",
            encode_uri_component("https://x.list-manage.com/track/click?u=1")
        );
        assert_eq!(
            detect_redirect(&tracked),
            Some(Redirect {
                via: via(&["eur01.safelinks.protection.outlook.com"]),
                target: Some("https://x.list-manage.com/track/click?u=1".into()),
                hidden: Some(HiddenTarget { service: RedirectService::Tracking, host: "x.list-manage.com".into() }),
            })
        );
        let mut deep = "https://end.example/".to_string();
        for level in 0..5 {
            deep = format!("https://w{level}.wrap{level}.example/?url={}", encode_uri_component(&deep));
        }
        let result = detect_redirect(&deep).unwrap();
        assert_eq!(result.via.len(), 3);
        assert!(result.target.unwrap().starts_with("https://w1.wrap1.example/"));
    }

    #[test]
    fn survives_garbage() {
        assert_eq!(detect_redirect(""), None);
        assert_eq!(detect_redirect("not a url"), None);
        assert_eq!(detect_redirect("javascript:alert(1)"), None);
        assert_eq!(detect_redirect("https://go.tracker.example/c?url=%E0%A4%A"), None);
        assert_eq!(detect_redirect("https://go.tracker.example/c?url=javascript:alert(1)"), None);
        assert_eq!(detect_redirect("https://go.tracker.example/c?url=https%3A%2F%2F"), None);
        assert_eq!(detect_redirect("https://go.tracker.example/c?r=aHR0cHM6Ly9!!!"), None);
        assert_eq!(
            hidden_service("https://urldefense.proofpoint.com/v2/url?u=garbage-2"),
            Some(RedirectService::Service)
        );
    }

    // In redirects.test.ts twice, under "detectRedirect" and "Proofpoint v3 links"; ported once.
    #[test]
    fn reads_the_proofpoint_v3_part_list_after_the_first_marker_that_ends_in_a_bang() {
        assert_eq!(
            target("https://urldefense.com/v3/__https://mood.example/a__;b*c__;Kw!!AbC!xyz$").as_deref(),
            Some("https://mood.example/a__;b+c")
        );
        assert_eq!(
            target("https://urldefense.com/v3/__https://mood.example/a*b__;Kw==!!AbC!xyz$").as_deref(),
            Some("https://mood.example/a+b")
        );
        assert_eq!(hidden_service("https://urldefense.com/v3/____;!!AbC!xyz$"), Some(RedirectService::Service));
    }

    // Regression (security-audit WEBMAIL-1): a Proofpoint v3 link built from repeated `/v3/__` or
    // `__;`, or with a long run of `=`, froze the tab for seconds each time the pointer crossed it.
    // In redirects.test.ts twice as well; ported once.
    #[test]
    fn stays_fast_on_proofpoint_v3_links_built_to_make_it_backtrack() {
        let started = Instant::now();
        assert_eq!(
            detect_redirect(&format!("https://urldefense.com/v3/__x__;{}A!", "=".repeat(200_000))),
            hidden_by_urldefense()
        );
        assert_eq!(
            detect_redirect(&format!("https://urldefense.com/v3/__x__;A{}!", "=".repeat(200_000))),
            hidden_by_urldefense()
        );
        assert_eq!(
            detect_redirect(&format!("https://urldefense.com{}", "/v3/__".repeat(30_000))),
            hidden_by_urldefense()
        );
        assert_eq!(
            detect_redirect(&format!("https://urldefense.com/v3/__x{}", "__;A".repeat(50_000))),
            hidden_by_urldefense()
        );
        assert!(started.elapsed().as_millis() < 1000);
    }

    #[test]
    fn keeps_bidi_and_invisible_characters_out_of_the_host_and_encodes_them_in_the_path() {
        let rlo = '\u{202E}';
        let sneaky = format!(
            "https://go.tracker.example/c?url={}",
            encode_uri_component(&format!("https://end.example/{rlo}gpj.exe"))
        );
        let result = target(&sneaky).unwrap();
        assert_eq!(Url::parse(&result).unwrap().host_str(), Some("end.example"));
        assert!(!result.contains(rlo));
        assert_eq!(
            detect_redirect(&format!(
                "https://go.tracker.example/c?url={}",
                encode_uri_component(&format!("https://ex{rlo}ample.org/"))
            )),
            None
        );
    }

    #[test]
    fn embedded_url_only_accepts_absolute_web_addresses() {
        assert_eq!(embedded_url("https://end.example/").map(String::from).as_deref(), Some("https://end.example/"));
        assert_eq!(embedded_url("/relative/path"), None);
        assert_eq!(embedded_url("ftp://files.example/"), None);
        assert_eq!(embedded_url("aHR0cDovL2VuZC5leGFtcGxl").map(String::from).as_deref(), Some("http://end.example/"));
    }
}
