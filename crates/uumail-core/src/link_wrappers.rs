//! Links that lead somewhere else: aggregators wrap the article's address in their own, so the
//! reader shows an unreadable `news.google.com/rss/articles/CBMi…` instead of the site's URL.
//!
//! Google News cannot be followed with a plain redirect — its answer points back at itself and the
//! real address only comes out of an internal call its page makes. This module does that call, and
//! says nothing when it fails: the wrapped link is then still usable, just ugly.

/// Whether this address is a Google News wrapper worth resolving.
pub fn is_google_news(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    lower.starts_with("https://news.google.com/rss/articles/")
        || lower.starts_with("http://news.google.com/rss/articles/")
        || lower.starts_with("https://news.google.com/articles/")
        || lower.starts_with("http://news.google.com/articles/")
}

/// The article's real address, when Google tells us. `None` when it doesn't — the caller keeps the
/// wrapped link then, so a change on Google's side never costs the reader the article.
pub async fn resolve(http: &reqwest::Client, url: &str) -> Option<String> {
    if !is_google_news(url) {
        return None;
    }
    let page = http
        .get(url)
        .header(reqwest::header::USER_AGENT, USER_AGENT)
        .timeout(std::time::Duration::from_secs(15))
        .send()
        .await
        .ok()?
        .text()
        .await
        .ok()?;
    let (timestamp, signature) = signatures(&page)?;
    let id = article_id(url)?;
    let payload = format!(
        "[[\"Fbv4je\",\"[\\\"garturlreq\\\",[[\\\"X\\\",\\\"X\\\",[\\\"X\\\",\\\"X\\\"],null,null,1,1,\\\"US:en\\\",null,1,null,null,null,null,null,0,1],\\\"X\\\",\\\"X\\\",1,[1,1,1],1,1,null,0,0,null,0],\\\"{id}\\\",{timestamp},\\\"{signature}\\\"]]\"]"
    );
    let body = format!("f.req={}", urlencode(&payload));
    let answer = http
        .post("https://news.google.com/_/DotsSplashUi/data/batchexecute")
        .header(reqwest::header::USER_AGENT, USER_AGENT)
        .header(reqwest::header::CONTENT_TYPE, "application/x-www-form-urlencoded;charset=UTF-8")
        .timeout(std::time::Duration::from_secs(15))
        .body(body)
        .send()
        .await
        .ok()?
        .text()
        .await
        .ok()?;
    first_external_url(&answer)
}

const USER_AGENT: &str =
    "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36";

/// The article's id inside the wrapper: what follows `/articles/`, without the query.
fn article_id(url: &str) -> Option<String> {
    let rest = url.split("/articles/").nth(1)?;
    let id = rest.split(['?', '#']).next()?.trim();
    (!id.is_empty()).then(|| id.to_string())
}

/// The signature and timestamp Google's own page carries for that article.
fn signatures(page: &str) -> Option<(String, String)> {
    let timestamp = attribute(page, "data-n-a-ts")?;
    let signature = attribute(page, "data-n-a-sg")?;
    Some((timestamp, signature))
}

fn attribute(page: &str, name: &str) -> Option<String> {
    let at = page.find(name)?;
    let rest = &page[at + name.len()..];
    let rest = rest.trim_start().strip_prefix('=')?.trim_start();
    let quote = rest.chars().next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let value = &rest[1..];
    let end = value.find(quote)?;
    let value = value[..end].trim();
    (!value.is_empty()).then(|| value.to_string())
}

/// The first address in Google's answer that is not Google's own: the article's page. The answer is
/// a nest of arrays with escaped URLs, so the URLs are taken as they are rather than by position.
fn first_external_url(answer: &str) -> Option<String> {
    let unescaped = answer.replace("\\/", "/");
    let mut rest = unescaped.as_str();
    while let Some(at) = rest.find("https://") {
        let tail = &rest[at..];
        let end = tail.find(['"', '\\', ' ', '\n', ']']).unwrap_or(tail.len());
        let candidate = &tail[..end];
        if !candidate.contains("news.google.com")
            && !candidate.contains("googleusercontent.com")
            && !candidate.contains("gstatic.com")
            && candidate.len() > 20
        {
            return Some(candidate.to_string());
        }
        rest = &tail[end.min(tail.len())..];
        if rest.is_empty() {
            break;
        }
    }
    None
}

/// Percent-encodes the form value the way a browser sends it.
fn urlencode(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 3);
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(byte as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Resolves several at once, in order, at most `limit` of them. Failures are simply absent.
pub async fn resolve_all(http: &reqwest::Client, urls: &[String], limit: usize) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for url in urls.iter().filter(|url| is_google_news(url)).take(limit) {
        if let Some(real) = resolve(http, url).await {
            out.push((url.clone(), real));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = r#"<c-wiz><div data-n-a-sg="Af0ZsDg2M2x1c2Vy" data-n-a-ts="1701234567">
    <c-wiz data-n-a-sg="Af0ZsDg2M2x1c2Vy"></c-wiz></div></c-wiz>"#;

    #[test]
    fn knows_the_wrappers_it_handles() {
        assert!(is_google_news("https://news.google.com/rss/articles/CBMiqAFBVV95?oc=5"));
        assert!(is_google_news("http://news.google.com/articles/CBMi"));
        assert!(!is_google_news("https://example.org/article"));
        assert_eq!(
            article_id("https://news.google.com/rss/articles/CBMiqAFBVV95?oc=5&hl=en-US").as_deref(),
            Some("CBMiqAFBVV95")
        );
    }

    #[test]
    fn reads_the_signature_from_the_page() {
        let (timestamp, signature) = signatures(PAGE).expect("both present");
        assert_eq!(timestamp, "1701234567");
        assert_eq!(signature, "Af0ZsDg2M2x1c2Vy");
        assert!(signatures("<html>nothing here</html>").is_none());
    }

    #[test]
    fn finds_the_article_behind_the_google_answer() {
        // What Google's answer looks like: a nest with escaped URLs, article first.
        let answer = ")]}'\n\n[[\"wrb.fr\",\"Fbv4je\",\"[\\\"garturlres\\\",\\\"https:\\/\\/example.org\\/2026\\/12\\/story.html\\\",1]\",null,null,null,\"generic\"]]";
        assert_eq!(first_external_url(answer).as_deref(), Some("https://example.org/2026/12/story.html"));
        // Nothing usable: Google's own addresses are not the article.
        assert_eq!(first_external_url("[\"https:\\/\\/news.google.com\\/x\"]"), None);
        assert_eq!(first_external_url("no urls here"), None);
    }

    #[test]
    fn the_form_value_is_encoded() {
        assert_eq!(urlencode("a b\"c"), "a+b%22c");
    }

    #[tokio::test]
    async fn a_link_that_is_not_wrapped_is_left_alone() {
        let http = reqwest::Client::new();
        assert_eq!(resolve(&http, "https://example.org/a").await, None);
        let resolved = resolve_all(&http, &["https://example.org/a".to_string()], 5).await;
        assert!(resolved.is_empty());
    }
}
