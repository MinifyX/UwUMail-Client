//! Microsoft Safe Links: Exchange Online / Microsoft Defender for Office 365 rewrites every link in a
//! mail to `https://<region>.safelinks.protection.outlook.com/?url=<original>&data=…`. The reader
//! shows and opens the original address instead. Display only: the stored mail stays as it came,
//! and every other link check (disguised text, redirects, http, lookalikes) applies to the original.
//!
//! The same rules as the web view's `lib/safeLinks.ts`.

use serde::Serialize;
use url::Url;

use super::redirects::{embedded_url, web_url};
use super::text::{decode_uri_component, is_space, starts_with_ignore_case, strip_prefix_ignore_case, trim};

/// A link Microsoft wrapped, read back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SafeLink {
    /// The original address the wrapper carries.
    pub url: String,
    /// Host of the (outermost) Safe Links wrapper.
    pub wrapper: String,
}

/// Safe Links hosts of Microsoft's clouds (commercial, GCC High/DoD, 21Vianet).
const SAFE_LINKS_HOSTS: &[&str] = &[
    "safelinks.protection.outlook.com",
    "safelinks.protection.office365.us",
    "safelinks.protection.apps.mil",
    "safelinks.protection.partner.outlook.cn",
];

fn is_safe_links_host(host: &str) -> bool {
    SAFE_LINKS_HOSTS.iter().any(|name| host == *name || host.strip_suffix(name).is_some_and(|rest| rest.ends_with('.')))
}

/// Teams and Office apps wrap links with Defender's page on the Office CDN.
fn is_teams_safe_links(url: &Url, host: &str) -> bool {
    host == "statics.teams.cdn.office.net" && url.path().to_lowercase().contains("/safelinks/")
}

/// Wrapped links inside wrapped links (forwarded twice through Exchange Online) unwrap this deep.
const MAX_LEVELS: usize = 3;

fn unwrap_once(url: &Url) -> Option<Url> {
    let host = url.host_str().unwrap_or_default().to_lowercase();
    let host = host.strip_suffix('.').unwrap_or(&host);
    if !is_safe_links_host(host) && !is_teams_safe_links(url, host) {
        return None;
    }
    let (_, value) = url.query_pairs().find(|(key, _)| key.to_lowercase() == "url")?;
    embedded_url(&value).or_else(|| mail_link(&value))
}

/// A wrapped mail link (Safe Links wrap `mailto:` too), plain or encoded up to twice, as the webmail reads it.
fn mail_link(value: &str) -> Option<Url> {
    let mut candidate = trim(value).to_string();
    for _ in 0..2 {
        if !starts_with_ignore_case(&candidate, "mailto%3a") {
            break;
        }
        candidate = decode_uri_component(&candidate)?;
    }
    let address = strip_prefix_ignore_case(&candidate, "mailto:")?;
    if address.is_empty() || address.chars().any(is_space) {
        return None;
    }
    Url::parse(&candidate).ok()
}

/// The original address of a Microsoft Safe Link, or `None` for any other link.
pub fn unwrap_safe_link(href: &str) -> Option<SafeLink> {
    let outer = web_url(trim(href))?;
    let mut inner: Option<Url> = None;
    for _ in 0..MAX_LEVELS {
        let Some(next) = unwrap_once(inner.as_ref().unwrap_or(&outer)) else { break };
        inner = Some(next);
    }
    Some(SafeLink { url: inner?.into(), wrapper: outer.host_str().unwrap_or_default().to_lowercase() })
}

/// What a link's visible text should read: the original address where the text is itself a Safe
/// Link (Outlook writes the wrapped address out in plain-text mail), else `None` to keep the text.
pub fn unwrapped_text(text: &str) -> Option<String> {
    let trimmed = trim(text);
    let address =
        strip_prefix_ignore_case(trimmed, "http://").or_else(|| strip_prefix_ignore_case(trimmed, "https://"))?;
    if address.is_empty() || address.chars().any(is_space) {
        return None;
    }
    unwrap_safe_link(trimmed).map(|safe| safe.url)
}

#[cfg(test)]
mod tests {
    use super::super::text::encode_uri_component;
    use super::*;

    fn wrap(host: &str, target: &str) -> String {
        format!("https://{host}/?url={}&data=05%7C02%7C%7Cabc&sdata=xyz&reserved=0", encode_uri_component(target))
    }

    fn safe(url: &str, wrapper: &str) -> Option<SafeLink> {
        Some(SafeLink { url: url.into(), wrapper: wrapper.into() })
    }

    #[test]
    fn reads_the_original_address_of_outlook_safe_links_in_every_microsoft_cloud() {
        for host in [
            "eur01.safelinks.protection.outlook.com",
            "nam12.safelinks.protection.outlook.com",
            "gcc02.safelinks.protection.office365.us",
            "safelinks.protection.apps.mil",
            "can01.safelinks.protection.partner.outlook.cn",
        ] {
            assert_eq!(
                unwrap_safe_link(&wrap(host, "https://wanders.example/clip?v=2&t=1")),
                safe("https://wanders.example/clip?v=2&t=1", host)
            );
        }
    }

    #[test]
    fn reads_defenders_newer_paths_and_the_teams_wrapper() {
        assert_eq!(
            unwrap_safe_link(&format!(
                "https://nam02.safelinks.protection.outlook.com/ap/w-59584e83/?url={}",
                encode_uri_component("https://docs.example/a")
            ))
            .map(|safe| safe.url)
            .as_deref(),
            Some("https://docs.example/a")
        );
        assert_eq!(
            unwrap_safe_link(&format!(
                "https://statics.teams.cdn.office.net/evergreen-assets/safelinks/1/atp-safelinks.html?url={}&locale=de-de",
                encode_uri_component("https://docs.example/b")
            )),
            safe("https://docs.example/b", "statics.teams.cdn.office.net")
        );
        assert_eq!(
            unwrap_safe_link("https://EUR01.SafeLinks.Protection.Outlook.com/?URL=https%3A%2F%2Fa.example%2F")
                .map(|safe| safe.url)
                .as_deref(),
            Some("https://a.example/")
        );
    }

    #[test]
    fn unwraps_a_safe_link_inside_a_safe_link() {
        let inner = wrap("eur02.safelinks.protection.outlook.com", "https://end.example/x");
        assert_eq!(
            unwrap_safe_link(&wrap("eur01.safelinks.protection.outlook.com", &inner)),
            safe("https://end.example/x", "eur01.safelinks.protection.outlook.com")
        );
    }

    #[test]
    fn leaves_everything_else_alone() {
        assert_eq!(unwrap_safe_link("https://wanders.example/?url=https%3A%2F%2Fother.example%2F"), None);
        assert_eq!(
            unwrap_safe_link(&wrap("safelinks.protection.outlook.com.evil.example", "https://a.example/")),
            None
        );
        assert_eq!(unwrap_safe_link(&wrap("fakesafelinks.protection.outlook.com.example", "https://a.example/")), None);
        assert_eq!(
            unwrap_safe_link("https://statics.teams.cdn.office.net/other/?url=https%3A%2F%2Fa.example%2F"),
            None
        );
        assert_eq!(unwrap_safe_link("https://eur01.safelinks.protection.outlook.com/?data=05"), None);
        assert_eq!(unwrap_safe_link("mailto:someone@example.org"), None);
    }

    #[test]
    fn unwraps_wrapped_mail_links_plain_and_encoded() {
        let host = "eur01.safelinks.protection.outlook.com";
        assert_eq!(
            unwrap_safe_link(&wrap(host, "mailto:leni@example.com?subject=Hi")).map(|safe| safe.url).as_deref(),
            Some("mailto:leni@example.com?subject=Hi")
        );
        assert_eq!(
            unwrap_safe_link(&wrap(host, &encode_uri_component("mailto:leni@example.com")))
                .map(|safe| safe.url)
                .as_deref(),
            Some("mailto:leni@example.com")
        );
    }

    #[test]
    fn never_unwraps_to_anything_but_a_web_or_mail_address() {
        for target in ["javascript:alert(1)", "file:///C:/Windows/System32/calc.exe", "data:text/html,hi"] {
            assert_eq!(unwrap_safe_link(&wrap("eur01.safelinks.protection.outlook.com", target)), None, "{target}");
        }
    }
}
