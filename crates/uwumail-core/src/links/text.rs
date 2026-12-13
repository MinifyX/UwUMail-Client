//! Text helpers that read strings the way the web view's JavaScript does, so the link checks here
//! decide exactly like `lib/links.ts` and its neighbours: what `trim()` and `\s` count as space,
//! and when `decodeURIComponent` gives up.

use icu_properties::CodePointMapData;
use icu_properties::props::GeneralCategory;

/// White space as JavaScript's `trim()` and `\s` see it: Unicode `White_Space` without U+0085
/// (NEL), plus the byte order mark U+FEFF.
pub(crate) fn is_space(c: char) -> bool {
    (c.is_whitespace() && c != '\u{85}') || c == '\u{FEFF}'
}

/// The text without leading and trailing space, like JavaScript's `trim()`.
pub(crate) fn trim(text: &str) -> &str {
    text.trim_matches(is_space)
}

/// The rest of `text` after `prefix`, compared without regard to ASCII case.
pub(crate) fn strip_prefix_ignore_case<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix).then(|| &text[prefix.len()..])
}

/// Whether `text` starts with `prefix`, without regard to ASCII case.
pub(crate) fn starts_with_ignore_case(text: &str, prefix: &str) -> bool {
    strip_prefix_ignore_case(text, prefix).is_some()
}

/// `decodeURIComponent`: every `%XX` decoded, or `None` where JavaScript throws (a `%` without two
/// hex digits after it, or bytes that are not UTF-8).
pub(crate) fn decode_uri_component(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let digit = |at: usize| bytes.get(at).and_then(|b| (*b as char).to_digit(16));
            decoded.push((digit(index + 1)? * 16 + digit(index + 2)?) as u8);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(decoded).ok()
}

/// The Unicode general category of a character.
pub(crate) fn category(c: char) -> GeneralCategory {
    CodePointMapData::<GeneralCategory>::new().get(c)
}

/// Invisible format characters (`\p{Cf}`): zero-width spaces, soft hyphens, bidi overrides.
pub(crate) fn is_format(c: char) -> bool {
    category(c) == GeneralCategory::Format
}

/// `encodeURIComponent`, for building wrapped links in tests.
#[cfg(test)]
pub(crate) fn encode_uri_component(text: &str) -> String {
    use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
    const COMPONENT: &AsciiSet = &NON_ALPHANUMERIC
        .remove(b'-')
        .remove(b'_')
        .remove(b'.')
        .remove(b'!')
        .remove(b'~')
        .remove(b'*')
        .remove(b'\'')
        .remove(b'(')
        .remove(b')');
    utf8_percent_encode(text, COMPONENT).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trims_like_javascript() {
        assert_eq!(trim("\u{FEFF}\u{A0} a b\u{2028}\n"), "a b");
        assert_eq!(trim("\u{85}a"), "\u{85}a");
    }

    #[test]
    fn decodes_like_decode_uri_component() {
        assert_eq!(decode_uri_component("https%3A%2F%2Fa.example%2F%C3%BC").as_deref(), Some("https://a.example/ü"));
        assert_eq!(decode_uri_component("a+b").as_deref(), Some("a+b"));
        assert_eq!(decode_uri_component("%E0%A4%A"), None);
        assert_eq!(decode_uri_component("%C3"), None);
        assert_eq!(decode_uri_component("100%"), None);
        assert_eq!(encode_uri_component("https://a.example/?b=c d"), "https%3A%2F%2Fa.example%2F%3Fb%3Dc%20d");
    }
}
