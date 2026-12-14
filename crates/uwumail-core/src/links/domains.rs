//! Host names in links: the part that says who owns a site, internationalized names read back
//! from their `xn--` form, and names that only look like another one.
//!
//! The same rules as the web view's `lib/domains.ts`. On purpose not the full Public Suffix List
//! (`psl`) nor the lists in [`crate::phishing`]: the link dialog has to decide like the page does.

use icu_properties::CodePointMapData;
use icu_properties::props::{GeneralCategoryGroup, Script as UnicodeScript};

use super::text::category;

/// Public suffixes with more than one label that a site can sit directly under. Not the whole
/// Public Suffix List, just the ones mail links actually use: country second levels and
/// hosting platforms where every subdomain belongs to someone else.
const MULTI_LABEL_SUFFIXES: &[&str] = &[
    // United Kingdom, Australia, New Zealand, South Africa
    "co.uk",
    "org.uk",
    "ac.uk",
    "gov.uk",
    "ltd.uk",
    "plc.uk",
    "me.uk",
    "net.uk",
    "com.au",
    "net.au",
    "org.au",
    "edu.au",
    "gov.au",
    "co.nz",
    "org.nz",
    "net.nz",
    "govt.nz",
    "co.za",
    "org.za",
    // Asia
    "co.jp",
    "ne.jp",
    "or.jp",
    "ac.jp",
    "go.jp",
    "co.kr",
    "or.kr",
    "com.cn",
    "net.cn",
    "org.cn",
    "com.hk",
    "com.tw",
    "com.sg",
    "com.my",
    "co.in",
    "net.in",
    "org.in",
    "co.id",
    "co.th",
    "com.vn",
    "com.ph",
    "com.pk",
    // Europe, Middle East
    "co.at",
    "or.at",
    "gv.at",
    "ac.at",
    "com.tr",
    "com.pl",
    "com.ua",
    "com.cy",
    "co.il",
    "org.il",
    "com.sa",
    "com.eg",
    // Americas
    "com.br",
    "net.br",
    "org.br",
    "com.mx",
    "com.ar",
    "com.co",
    "com.pe",
    "com.uy",
    // Hosting platforms: each subdomain is its own site
    "github.io",
    "gitlab.io",
    "blogspot.com",
    "wordpress.com",
    "wixsite.com",
    "herokuapp.com",
    "netlify.app",
    "vercel.app",
    "pages.dev",
    "workers.dev",
    "web.app",
    "firebaseapp.com",
    "appspot.com",
    "azurewebsites.net",
    "sharepoint.com",
    "myshopify.com",
    "onrender.com",
    "fly.dev",
    "glitch.me",
    "ngrok.io",
    "ngrok-free.app",
    "duckdns.org",
    "a.run.app",
    "trycloudflare.com",
    "ngrok.app",
    "replit.app",
    "repl.co",
    "surge.sh",
    "neocities.org",
    "webflow.io",
    "framer.app",
    "notion.site",
    "weebly.com",
    "000webhostapp.com",
    "azurestaticapps.net",
    "cloudfunctions.net",
    "deno.dev",
    "csb.app",
    "loca.lt",
];

/// Second levels that many country domains sell names under (`shop.co.ke`, `bank.com.ng`,
/// `amt.gov.br`). Not every country is in the list above, so under a two-letter country domain
/// these always count as part of the suffix. Wrong for the rare site that is itself called
/// `co.xx`, but that only means it can't be remembered as a whole (security-audit W-15).
const GENERIC_SECOND_LEVELS: &[&str] = &[
    "ac", "biz", "co", "com", "edu", "go", "gob", "gouv", "gov", "govt", "gv", "info", "ltd", "mil", "ne", "net",
    "nom", "or", "org", "plc", "sch",
];

/// Shared storage and delivery hosts: anyone can put a page there, so trusting the whole name is
/// never offered.
const SHARED_HOSTS: &[&str] = &[
    "amazonaws.com",
    "cloudfront.net",
    "googleapis.com",
    "googleusercontent.com",
    "windows.net",
    "azureedge.net",
    "r2.dev",
    "digitaloceanspaces.com",
    "backblazeb2.com",
    "ipfs.io",
];

/// A public suffix: nobody owns a site by owning this name, anyone can register below it.
fn is_public_suffix(name: &str) -> bool {
    if MULTI_LABEL_SUFFIXES.contains(&name) {
        return true;
    }
    let labels: Vec<&str> = name.split('.').collect();
    labels.len() == 2
        && labels[1].len() == 2
        && labels[1].bytes().all(|b| b.is_ascii_lowercase())
        && GENERIC_SECOND_LEVELS.contains(&labels[0])
}

/// An IPv4 address written as four numbers, or an IPv6 address in brackets.
pub fn is_ip_address(host: &str) -> bool {
    let parts: Vec<&str> = host.split('.').collect();
    let dotted_quad = parts.len() == 4
        && parts.iter().all(|part| (1..=3).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit()));
    dotted_quad || host.starts_with('[')
}

/// The part of a host name its owner registered: `mail.shop.example.co.uk` → `example.co.uk`.
/// A heuristic (the label below the longest known suffix, otherwise the last two labels), not the
/// full Public Suffix List.
pub fn registrable_domain(host: &str) -> String {
    let lower = host.to_lowercase();
    let clean = lower.strip_suffix('.').unwrap_or(&lower);
    if is_ip_address(clean) {
        return clean.to_string();
    }
    let labels: Vec<&str> = clean.split('.').collect();
    for suffix_length in [3, 2] {
        if labels.len() > suffix_length && is_public_suffix(&labels[labels.len() - suffix_length..].join(".")) {
            return labels[labels.len() - suffix_length - 1..].join(".");
        }
    }
    labels[labels.len().saturating_sub(2)..].join(".")
}

/// A name where anyone can host a page, so a whole site cannot be trusted by it.
pub fn is_shared_host(domain: &str) -> bool {
    SHARED_HOSTS.contains(&domain) || is_public_suffix(domain)
}

/// Decodes the part after `xn--` (RFC 3492), or returns `None` for anything that is not valid
/// Punycode: `mnchen-3ya` → `münchen`.
pub fn decode_punycode(input: &str) -> Option<String> {
    idna::punycode::decode_to_string(input)
}

/// The label after an `xn--` prefix in any case.
fn punycode_part(label: &str) -> Option<&str> {
    label.get(..4).filter(|prefix| prefix.eq_ignore_ascii_case("xn--")).map(|_| &label[4..])
}

/// The host with every `xn--` label decoded; labels that don't decode stay as they are.
pub fn unicode_host(host: &str) -> String {
    host.split('.')
        .map(|label| {
            punycode_part(label)
                .and_then(|encoded| decode_punycode(&encoded.to_lowercase()))
                .unwrap_or_else(|| label.to_string())
        })
        .collect::<Vec<_>>()
        .join(".")
}

/// Whether any label of the host is internationalized (`xn--`).
pub fn is_punycode_host(host: &str) -> bool {
    host.split('.').any(|label| punycode_part(label).is_some())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Script {
    Latin,
    Cyrillic,
    Greek,
    Armenian,
    Cherokee,
    Other,
}

/// The script of a letter (`\p{L}`), or `None` for anything that is not a letter.
fn script_of(c: char) -> Option<Script> {
    if !GeneralCategoryGroup::Letter.contains(category(c)) {
        return None;
    }
    let script = CodePointMapData::<UnicodeScript>::new().get(c);
    Some(if script == UnicodeScript::Latin {
        Script::Latin
    } else if script == UnicodeScript::Cyrillic {
        Script::Cyrillic
    } else if script == UnicodeScript::Greek {
        Script::Greek
    } else if script == UnicodeScript::Armenian {
        Script::Armenian
    } else if script == UnicodeScript::Cherokee {
        Script::Cherokee
    } else {
        Script::Other
    })
}

/// Cyrillic and Greek letters that are hard to tell from Latin ones.
const LATIN_LOOKALIKES: &str = "аеорсухіјѕԁһӏԛԝкмнтвпьѵѡοαικνρτυχεβζημ";

/// Whether a letter, lower-cased, is one of [`LATIN_LOOKALIKES`].
fn looks_latin(c: char) -> bool {
    let mut lower = c.to_lowercase();
    match (lower.next(), lower.next()) {
        (Some(single), None) => LATIN_LOOKALIKES.contains(single),
        _ => false,
    }
}

/// A decoded host whose letters pretend to be Latin: scripts mixed within one label (`pаypal`
/// with a Cyrillic а), or a label made only of Cyrillic or Greek letters that all look Latin.
pub fn is_lookalike_host(host: &str) -> bool {
    unicode_host(host).split('.').any(|label| {
        let mut scripts: Vec<Script> = Vec::new();
        let mut letters: Vec<char> = Vec::new();
        for c in label.chars() {
            let Some(script) = script_of(c) else { continue };
            if !scripts.contains(&script) {
                scripts.push(script);
            }
            letters.push(c);
        }
        let confusable: Vec<Script> = scripts.iter().copied().filter(|script| *script != Script::Other).collect();
        if confusable.len() > 1 {
            return true;
        }
        scripts.len() == 1
            && confusable.first().is_some_and(|only| *only != Script::Latin)
            && !letters.is_empty()
            && letters.iter().all(|c| looks_latin(*c))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_last_two_labels() {
        assert_eq!(registrable_domain("mail.shop.example.org"), "example.org");
        assert_eq!(registrable_domain("EXAMPLE.org."), "example.org");
        assert_eq!(registrable_domain("example.org"), "example.org");
        assert_eq!(registrable_domain("localhost"), "localhost");
    }

    #[test]
    fn knows_common_multi_label_suffixes() {
        assert_eq!(registrable_domain("www.shop.example.co.uk"), "example.co.uk");
        assert_eq!(registrable_domain("a.b.example.com.au"), "example.com.au");
        assert_eq!(registrable_domain("news.example.co.jp"), "example.co.jp");
        assert_eq!(registrable_domain("someone.github.io"), "someone.github.io");
        assert_eq!(registrable_domain("co.uk"), "co.uk");
    }

    #[test]
    fn treats_the_usual_second_levels_under_country_domains_as_suffixes_too() {
        assert_eq!(registrable_domain("login.shop.co.ke"), "shop.co.ke");
        assert_eq!(registrable_domain("www.bank.com.ng"), "bank.com.ng");
        assert_eq!(registrable_domain("amt.gov.br"), "amt.gov.br");
        assert_eq!(registrable_domain("service-abc.a.run.app"), "service-abc.a.run.app");
        // A generic word under a real top-level domain is an ordinary name.
        assert_eq!(registrable_domain("www.co.example"), "co.example");
        assert!(is_shared_host("co.ke"));
        assert!(is_shared_host("com.ng"));
        assert!(!is_shared_host("shop.co.ke"));
    }

    #[test]
    fn leaves_ip_addresses_whole() {
        assert_eq!(registrable_domain("192.0.2.10"), "192.0.2.10");
        assert!(is_ip_address("192.0.2.10"));
        assert!(is_ip_address("[2001:db8::1]"));
        assert!(!is_ip_address("example.org"));
    }

    #[test]
    fn marks_hosts_where_anyone_can_publish() {
        assert!(is_shared_host("amazonaws.com"));
        assert!(is_shared_host("github.io"));
        assert!(is_shared_host("co.uk"));
        assert!(!is_shared_host("example.org"));
    }

    #[test]
    fn decodes_internationalized_labels() {
        assert_eq!(decode_punycode("mnchen-3ya").as_deref(), Some("münchen"));
        assert_eq!(decode_punycode("bcher-kva").as_deref(), Some("bücher"));
        assert_eq!(decode_punycode("fiqs8s").as_deref(), Some("中国"));
        assert_eq!(decode_punycode("ls8h").as_deref(), Some("💩"));
        assert_eq!(unicode_host("www.xn--mnchen-3ya.example"), "www.münchen.example");
    }

    #[test]
    fn gives_up_on_garbage_instead_of_guessing() {
        assert_eq!(decode_punycode("99999999999999999999"), None);
        assert_eq!(decode_punycode("abc-!!"), None);
        assert_eq!(decode_punycode("ü-abc"), None);
        assert_eq!(unicode_host("xn--!!.example"), "xn--!!.example");
    }

    #[test]
    fn tells_punycode_hosts_apart() {
        assert!(is_punycode_host("xn--mnchen-3ya.example"));
        assert!(!is_punycode_host("example.org"));
    }

    #[test]
    fn flags_mixed_scripts_and_all_lookalike_labels() {
        assert!(is_lookalike_host("xn--pypal-4ve.example")); // pаypal with a Cyrillic а
        assert!(is_lookalike_host("xn--80ak6aa92e.example")); // аррӏе, all Cyrillic
    }

    #[test]
    fn lets_honest_international_names_be() {
        assert!(!is_lookalike_host("xn--mnchen-3ya.example"));
        assert!(!is_lookalike_host("xn--e1afmkfd.example")); // пример
        assert!(!is_lookalike_host("xn--fiqs8s.example"));
        assert!(!is_lookalike_host("example.org"));
    }
}
