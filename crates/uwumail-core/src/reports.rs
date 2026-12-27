//! DMARC aggregate reports (RFC 7489, XML in .zip/.gz/.xml), SMTP TLS reports (RFC 8460, JSON)
//! and DMARC failure reports (ARF, RFC 6591): which mails are reports, reading them, and the
//! overview per domain.
//!
//! Everything read here comes from strangers: sizes and counts are capped, nothing indexes or
//! unwraps on input, and archives are only unpacked up to [`MAX_UNPACKED`].

use std::collections::{BTreeMap, HashMap};
use std::io::Read;

use mail_parser::{MessageParser, MimeHeaders};
use serde::{Deserialize, Serialize};

use crate::model::{
    Attachment, DomainReport, ForensicItem, ReportDay, ReportKind, ReportOverview, ReportPolicy, ReportReporter,
    ReportSource, TlsFailure, TlsSummary,
};

/// The largest report mail downloaded.
pub const MAX_RAW: usize = 4 * 1024 * 1024;
/// The most a report unpacks to, all its files together.
const MAX_UNPACKED: usize = 8 * 1024 * 1024;
/// Files looked at in one zip.
const MAX_ZIP_ENTRIES: usize = 16;
/// MIME parts looked at in one mail.
const MAX_PARTS: usize = 64;
/// Records kept from one DMARC report, failure details from one TLS report.
const MAX_RECORDS: usize = 5000;
/// Names kept per list of a source (header froms, DKIM domains …).
const MAX_NAMES: usize = 10;
const MAX_SOURCES: usize = 100;
const MAX_FORENSIC: usize = 100;
const MAX_MESSAGE_IDS: usize = 50;
/// Longest text kept from a report field.
const MAX_FIELD: usize = 255;

/// The same test as [`kind_of`], as SQL over `messages m` (`LIKE` ignores ASCII case, as
/// `kind_of` does). Only subject and the attachment list: cheap enough for every list.
pub const SQL_MATCH: &str = r#"(m.subject LIKE '%report domain:%submitter:%'
 OR m.subject LIKE '%dmarc failure report%' OR m.subject LIKE '%dmarc forensic report%'
 OR m.attachments_json LIKE '%"mimeType":"message/feedback-report"%'
 OR m.attachments_json LIKE '%"mimeType":"application/tlsrpt%'
 OR m.attachments_json LIKE '%"filename":"%!%!%!%.xml"%'
 OR m.attachments_json LIKE '%"filename":"%!%!%!%.zip"%'
 OR m.attachments_json LIKE '%"filename":"%!%!%!%.gz"%'
 OR m.attachments_json LIKE '%"filename":"%!%!%!%.json"%')"#;

/// Report file names: `receiver!domain!begin!end[!id].ext` (RFC 7489 §7.2.1.1, RFC 8460 §5.1).
fn report_file(name: &str) -> Option<&'static str> {
    if name.matches('!').count() < 3 {
        return None;
    }
    [".json.gz", ".json", ".xml", ".zip", ".gz"].into_iter().find(|ext| name.ends_with(ext))
}

/// Whether a mail is a report, from its subject and attachments (see [`SQL_MATCH`]).
pub fn kind_of(subject: &str, attachments: &[Attachment]) -> Option<ReportKind> {
    let subject = subject.to_ascii_lowercase();
    let files: Vec<(String, String)> =
        attachments.iter().map(|a| (a.filename.to_ascii_lowercase(), a.mime_type.to_ascii_lowercase())).collect();
    if files.iter().any(|(_, mime)| mime == "message/feedback-report")
        || subject.contains("dmarc failure report")
        || subject.contains("dmarc forensic report")
    {
        return Some(ReportKind::Forensic);
    }
    if files.iter().any(|(name, mime)| {
        mime.starts_with("application/tlsrpt") || matches!(report_file(name), Some(".json" | ".json.gz"))
    }) {
        return Some(ReportKind::Tlsrpt);
    }
    let subject_says = subject.find("report domain:").is_some_and(|at| subject[at..].contains("submitter:"));
    if subject_says || files.iter().any(|(name, _)| report_file(name).is_some()) {
        return Some(ReportKind::Dmarc);
    }
    None
}

// ----------------------------------------------------------------- what is kept per report mail

/// One report mail, read; kept as JSON in `report_data`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Parsed {
    Dmarc(Aggregate),
    Tlsrpt(TlsReport),
    Forensic(Forensic),
}

impl Parsed {
    pub fn kind(&self) -> ReportKind {
        match self {
            Parsed::Dmarc(_) => ReportKind::Dmarc,
            Parsed::Tlsrpt(_) => ReportKind::Tlsrpt,
            Parsed::Forensic(_) => ReportKind::Forensic,
        }
    }

    /// The domain it's about (the first policy's of a TLS report).
    pub fn domain(&self) -> &str {
        match self {
            Parsed::Dmarc(a) => &a.domain,
            Parsed::Tlsrpt(t) => t.policies.first().map(|p| p.domain.as_str()).unwrap_or_default(),
            Parsed::Forensic(f) => &f.domain,
        }
    }

    pub fn org(&self) -> &str {
        match self {
            Parsed::Dmarc(a) => &a.org,
            Parsed::Tlsrpt(t) => &t.org,
            Parsed::Forensic(_) => "",
        }
    }

    /// Start and end of the period it covers (Unix seconds).
    pub fn range(&self) -> (Option<i64>, Option<i64>) {
        match self {
            Parsed::Dmarc(a) => (a.begin, a.end),
            Parsed::Tlsrpt(t) => (t.begin, t.end),
            Parsed::Forensic(f) => (f.arrival, f.arrival),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Aggregate {
    pub org: String,
    pub domain: String,
    pub begin: Option<i64>,
    pub end: Option<i64>,
    pub policy: Option<ReportPolicy>,
    pub records: Vec<Record>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Record {
    pub ip: String,
    pub count: u64,
    pub disposition: String,
    pub dkim: bool,
    pub spf: bool,
    pub header_from: String,
    pub envelope_from: String,
    pub dkim_domains: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TlsReport {
    pub org: String,
    pub begin: Option<i64>,
    pub end: Option<i64>,
    pub policies: Vec<TlsPolicy>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TlsPolicy {
    pub domain: String,
    pub successful: u64,
    pub failed: u64,
    pub failures: Vec<TlsFailure>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Forensic {
    pub domain: String,
    pub arrival: Option<i64>,
    pub source_ip: Option<String>,
    pub from: Option<String>,
    pub subject: Option<String>,
    pub auth_failure: Option<String>,
}

// ----------------------------------------------------------------- reading

/// Reads a report mail. The error says why it couldn't, for `report_data.error`.
pub fn parse(raw: &[u8]) -> Result<Parsed, String> {
    if raw.len() > MAX_RAW {
        return Err("too large".into());
    }
    let message = crate::mime_limits::parse_message(raw).ok_or("not a mail")?;
    let mut failure = String::from("no report found");
    let mut budget = MAX_UNPACKED;
    for part in message.parts.iter().take(MAX_PARTS) {
        let Some(ct) = part.content_type() else { continue };
        let ctype = ct.ctype().to_ascii_lowercase();
        let subtype = ct.subtype().unwrap_or_default().to_ascii_lowercase();
        if ctype == "multipart" || (ctype == "text" && (subtype == "plain" || subtype == "html")) {
            continue;
        }
        if ctype == "message" && subtype == "feedback-report" {
            return Ok(Parsed::Forensic(forensic(&message, part.contents())));
        }
        if ctype == "message" {
            continue;
        }
        let files = match unpack(part.contents(), &mut budget) {
            Ok(files) => files,
            Err(error) => {
                failure = error;
                continue;
            }
        };
        for file in files {
            match read_file(&file) {
                Ok(parsed) => return Ok(parsed),
                Err(error) => failure = error,
            }
        }
    }
    Err(failure)
}

/// A report file by what it starts with: JSON is TLS-RPT, XML is DMARC.
fn read_file(bytes: &[u8]) -> Result<Parsed, String> {
    let text = std::str::from_utf8(bytes).map_err(|_| "not UTF-8")?;
    let text = text.trim_start_matches('\u{feff}').trim_start();
    if text.starts_with('{') {
        tls_report(text).map(Parsed::Tlsrpt)
    } else if text.starts_with('<') {
        aggregate(text).map(Parsed::Dmarc)
    } else {
        Err("unknown file".into())
    }
}

/// A part's files: unzipped, gunzipped or as they are. `budget` is what may still be unpacked.
fn unpack(data: &[u8], budget: &mut usize) -> Result<Vec<Vec<u8>>, String> {
    if data.starts_with(b"PK\x03\x04") {
        unzip(data, budget)
    } else if data.starts_with(&[0x1f, 0x8b]) {
        let decoder = flate2::read::MultiGzDecoder::new(data);
        Ok(vec![inflate(decoder, budget)?])
    } else {
        take_budget(data.len(), budget)?;
        Ok(vec![data.to_vec()])
    }
}

fn take_budget(len: usize, budget: &mut usize) -> Result<(), String> {
    *budget = budget.checked_sub(len).ok_or("unpacks too large")?;
    Ok(())
}

/// Reads a decoder to its end, or fails once it yields more than the budget (zip bombs).
fn inflate(decoder: impl Read, budget: &mut usize) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    decoder.take(*budget as u64 + 1).read_to_end(&mut out).map_err(|_| "broken archive")?;
    take_budget(out.len(), budget)?;
    Ok(out)
}

fn u16_at(data: &[u8], at: usize) -> Option<usize> {
    let bytes = data.get(at..at.checked_add(2)?)?;
    Some(u16::from_le_bytes([bytes[0], bytes[1]]) as usize)
}

fn u32_at(data: &[u8], at: usize) -> Option<usize> {
    let bytes = data.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize)
}

/// The files of a zip, read through its central directory; only stored and deflated ones.
fn unzip(data: &[u8], budget: &mut usize) -> Result<Vec<Vec<u8>>, String> {
    const END: &[u8] = b"PK\x05\x06";
    // The end record sits in the last 22 bytes plus a comment of up to 64 KiB.
    let from = data.len().saturating_sub(22 + 0xffff);
    let end = data
        .get(from..)
        .and_then(|tail| tail.windows(4).rposition(|w| w == END))
        .map(|at| from + at)
        .ok_or("broken zip")?;
    let entries = u16_at(data, end + 10).ok_or("broken zip")?;
    let mut at = u32_at(data, end + 16).ok_or("broken zip")?;
    let mut files = Vec::new();
    for _ in 0..entries.min(MAX_ZIP_ENTRIES) {
        if data.get(at..at + 4) != Some(b"PK\x01\x02") {
            return Err("broken zip".into());
        }
        let field = |offset: usize| u16_at(data, at + offset).ok_or("broken zip");
        let method = field(10)?;
        let packed = u32_at(data, at + 20).ok_or("broken zip")?;
        let (name_len, extra_len, comment_len) = (field(28)?, field(30)?, field(32)?);
        let local = u32_at(data, at + 42).ok_or("broken zip")?;
        at += 46 + name_len + extra_len + comment_len;

        if data.get(local..local + 4) != Some(b"PK\x03\x04") {
            return Err("broken zip".into());
        }
        let start = local
            + 30
            + u16_at(data, local + 26).ok_or("broken zip")?
            + u16_at(data, local + 28).ok_or("broken zip")?;
        let packed = data.get(start..start.saturating_add(packed)).ok_or("broken zip")?;
        match method {
            0 => {
                take_budget(packed.len(), budget)?;
                files.push(packed.to_vec());
            }
            8 => files.push(inflate(flate2::read::DeflateDecoder::new(packed), budget)?),
            _ => {}
        }
    }
    Ok(files)
}

/// Text of a report field, without control or direction characters, trimmed and cut to a sane length.
fn clean(text: &str) -> String {
    text.trim().chars().filter(|&c| !c.is_control() && !crate::notify::is_hidden(c)).take(MAX_FIELD).collect()
}

/// An IP address as the report states it, or nothing: the UI shows and copies it as one.
fn ip_address(text: &str) -> Option<String> {
    text.trim().parse::<std::net::IpAddr>().ok().map(|ip| ip.to_string())
}

fn some(text: &str) -> Option<String> {
    Some(clean(text)).filter(|t| !t.is_empty())
}

/// A list of which only the first `N` items are kept; the rest is skipped as it is read, so a
/// report of millions of tiny entries never sits in memory whole.
fn capped<'de, D, T, const N: usize>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    struct Capped<T, const N: usize>(std::marker::PhantomData<T>);
    impl<'de, T: Deserialize<'de>, const N: usize> serde::de::Visitor<'de> for Capped<T, N> {
        type Value = Vec<T>;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("a list")
        }
        fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<Vec<T>, A::Error> {
            let mut items = Vec::new();
            while items.len() < N {
                match seq.next_element()? {
                    Some(item) => items.push(item),
                    None => return Ok(items),
                }
            }
            while seq.next_element::<serde::de::IgnoredAny>()?.is_some() {}
            Ok(items)
        }
    }
    deserializer.deserialize_seq(Capped::<T, N>(std::marker::PhantomData))
}

// DMARC aggregate XML. Every field is optional: reporters leave out what they like.
#[derive(Deserialize, Default)]
#[serde(default)]
struct Feedback {
    report_metadata: Metadata,
    policy_published: Published,
    #[serde(deserialize_with = "capped::<_, _, MAX_RECORDS>")]
    record: Vec<XmlRecord>,
}
#[derive(Deserialize, Default)]
#[serde(default)]
struct Metadata {
    org_name: String,
    date_range: DateRange,
}
#[derive(Deserialize, Default)]
#[serde(default)]
struct DateRange {
    begin: String,
    end: String,
}
#[derive(Deserialize, Default)]
#[serde(default)]
struct Published {
    domain: String,
    p: String,
    sp: String,
    pct: String,
    adkim: String,
    aspf: String,
}
#[derive(Deserialize, Default)]
#[serde(default)]
struct XmlRecord {
    row: Row,
    identifiers: Identifiers,
    auth_results: AuthResults,
}
#[derive(Deserialize, Default)]
#[serde(default)]
struct Row {
    source_ip: String,
    count: String,
    policy_evaluated: Evaluated,
}
#[derive(Deserialize, Default)]
#[serde(default)]
struct Evaluated {
    disposition: String,
    dkim: String,
    spf: String,
}
#[derive(Deserialize, Default)]
#[serde(default)]
struct Identifiers {
    header_from: String,
    envelope_from: String,
}
#[derive(Deserialize, Default)]
#[serde(default)]
struct AuthResults {
    #[serde(deserialize_with = "capped::<_, _, MAX_NAMES>")]
    dkim: Vec<AuthResult>,
}
#[derive(Deserialize, Default)]
#[serde(default)]
struct AuthResult {
    domain: String,
}

fn aggregate(xml: &str) -> Result<Aggregate, String> {
    let feedback: Feedback = quick_xml::de::from_str(xml).map_err(|_| "broken DMARC report")?;
    let domain = clean(&feedback.policy_published.domain).to_ascii_lowercase();
    if domain.is_empty() {
        return Err("DMARC report without a domain".into());
    }
    let published = &feedback.policy_published;
    let policy = some(&published.p).map(|p| ReportPolicy {
        p: p.to_ascii_lowercase(),
        sp: some(&published.sp),
        pct: published.pct.trim().parse().ok(),
        adkim: some(&published.adkim),
        aspf: some(&published.aspf),
    });
    let records = feedback
        .record
        .iter()
        .take(MAX_RECORDS)
        .map(|r| {
            let evaluated = &r.row.policy_evaluated;
            Record {
                ip: ip_address(&r.row.source_ip).unwrap_or_default(),
                count: r.row.count.trim().parse().unwrap_or(0),
                disposition: clean(&evaluated.disposition).to_ascii_lowercase(),
                dkim: evaluated.dkim.trim().eq_ignore_ascii_case("pass"),
                spf: evaluated.spf.trim().eq_ignore_ascii_case("pass"),
                header_from: clean(&r.identifiers.header_from).to_ascii_lowercase(),
                envelope_from: clean(&r.identifiers.envelope_from).to_ascii_lowercase(),
                dkim_domains: r
                    .auth_results
                    .dkim
                    .iter()
                    .filter_map(|d| some(&d.domain).map(|d| d.to_ascii_lowercase()))
                    .take(MAX_NAMES)
                    .collect(),
            }
        })
        .collect();
    let range = &feedback.report_metadata.date_range;
    Ok(Aggregate {
        org: clean(&feedback.report_metadata.org_name),
        domain,
        begin: range.begin.trim().parse().ok(),
        end: range.end.trim().parse().ok(),
        policy,
        records,
    })
}

// SMTP TLS report JSON (RFC 8460 §4.4).
#[derive(Deserialize, Default)]
#[serde(default, rename_all = "kebab-case")]
struct TlsJson {
    organization_name: String,
    date_range: TlsRange,
    #[serde(deserialize_with = "capped::<_, _, MAX_RECORDS>")]
    policies: Vec<TlsPolicyJson>,
}
#[derive(Deserialize, Default)]
#[serde(default, rename_all = "kebab-case")]
struct TlsRange {
    start_datetime: String,
    end_datetime: String,
}
#[derive(Deserialize, Default)]
#[serde(default, rename_all = "kebab-case")]
struct TlsPolicyJson {
    policy: TlsPolicyName,
    summary: TlsCounts,
    #[serde(deserialize_with = "capped::<_, _, MAX_RECORDS>")]
    failure_details: Vec<TlsDetail>,
}
#[derive(Deserialize, Default)]
#[serde(default, rename_all = "kebab-case")]
struct TlsPolicyName {
    policy_domain: String,
}
#[derive(Deserialize, Default)]
#[serde(default, rename_all = "kebab-case")]
struct TlsCounts {
    total_successful_session_count: u64,
    total_failure_session_count: u64,
}
#[derive(Deserialize, Default)]
#[serde(default, rename_all = "kebab-case")]
struct TlsDetail {
    result_type: String,
    receiving_mx_hostname: String,
    failed_session_count: u64,
}

fn timestamp(text: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(text.trim()).ok().map(|d| d.timestamp())
}

fn tls_report(json: &str) -> Result<TlsReport, String> {
    let report: TlsJson = serde_json::from_str(json).map_err(|_| "broken TLS report")?;
    let policies: Vec<TlsPolicy> = report
        .policies
        .iter()
        .take(MAX_RECORDS)
        .filter_map(|p| {
            Some(TlsPolicy {
                domain: some(&p.policy.policy_domain)?.to_ascii_lowercase(),
                successful: p.summary.total_successful_session_count,
                failed: p.summary.total_failure_session_count,
                failures: p
                    .failure_details
                    .iter()
                    .take(MAX_RECORDS)
                    .map(|d| TlsFailure {
                        result_type: some(&d.result_type).unwrap_or_else(|| "unknown".into()),
                        receiving_mx: some(&d.receiving_mx_hostname),
                        count: d.failed_session_count,
                    })
                    .collect(),
            })
        })
        .collect();
    if policies.is_empty() {
        return Err("TLS report without a domain".into());
    }
    Ok(TlsReport {
        org: clean(&report.organization_name),
        begin: timestamp(&report.date_range.start_datetime),
        end: timestamp(&report.date_range.end_datetime),
        policies,
    })
}

/// A failure report: the fields of its `message/feedback-report` part and the reported mail.
fn forensic(message: &mail_parser::Message<'_>, report: &[u8]) -> Forensic {
    let mut fields: HashMap<String, String> = HashMap::new();
    for line in String::from_utf8_lossy(report).lines().take(200) {
        if let Some((name, value)) = line.split_once(':') {
            fields.entry(name.trim().to_ascii_lowercase()).or_insert_with(|| clean(value));
        }
    }
    let field = |name: &str| fields.get(name).filter(|v| !v.is_empty()).cloned();
    // The reported mail: a message/rfc822 part, or just its headers (text/rfc822-headers).
    let mut reported: Option<(Option<String>, Option<String>)> = None;
    for part in message.parts.iter().take(MAX_PARTS) {
        let headers_only = part.content_type().is_some_and(|ct| {
            ct.ctype().eq_ignore_ascii_case("text")
                && ct.subtype().is_some_and(|s| s.eq_ignore_ascii_case("rfc822-headers"))
        });
        let parsed;
        let inner = match part.message() {
            Some(inner) => inner,
            None if headers_only => match MessageParser::default().parse_headers(part.contents()) {
                Some(found) => {
                    parsed = found;
                    &parsed
                }
                None => continue,
            },
            None => continue,
        };
        let from = inner.from().and_then(|f| f.first()).and_then(|a| a.address()).and_then(some);
        reported = Some((from, inner.subject().and_then(some)));
        break;
    }
    let (from, subject) = reported.unwrap_or_default();
    let from = from.or_else(|| field("original-mail-from").map(|f| f.trim_matches(['<', '>']).to_string()));
    let domain = field("reported-domain")
        .or_else(|| from.as_deref().and_then(|f| f.rsplit_once('@')).map(|(_, d)| d.to_string()))
        .unwrap_or_default()
        .to_ascii_lowercase();
    Forensic {
        domain,
        arrival: field("arrival-date").and_then(|d| mail_parser::DateTime::parse_rfc822(&d)).map(|d| d.to_timestamp()),
        source_ip: field("source-ip").and_then(|ip| ip_address(&ip)),
        from,
        subject,
        auth_failure: field("auth-failure"),
    }
}

// ----------------------------------------------------------------- the overview

/// One read report mail, for [`overview`].
pub struct ReadReport {
    pub message_id: String,
    /// Unix seconds of the mail.
    pub date: i64,
    pub report: Parsed,
}

fn day(timestamp: i64) -> Option<String> {
    chrono::DateTime::from_timestamp(timestamp, 0).map(|d| d.format("%Y-%m-%d").to_string())
}

fn push_name(list: &mut Vec<String>, name: &str) {
    if !name.is_empty() && list.len() < MAX_NAMES && !list.iter().any(|n| n == name) {
        list.push(name.to_string());
    }
}

/// "pass"/"fail" (or a disposition) of one record merged into a source's, "mixed" once they differ.
fn merge_state(state: &mut String, value: &str) {
    if state.is_empty() {
        *state = value.to_string();
    } else if state != value {
        *state = "mixed".into();
    }
}

fn pass(ok: bool) -> &'static str {
    if ok { "pass" } else { "fail" }
}

/// One domain while the overview is put together.
#[derive(Default)]
struct DomainAcc {
    report: DomainReport,
    daily: BTreeMap<String, ReportDay>,
    sources: HashMap<String, ReportSource>,
    tls: Option<TlsSummary>,
}

impl DomainAcc {
    fn saw(&mut self, read: &ReadReport) {
        // Reports come newest first.
        if self.report.last_report.is_none() {
            self.report.last_report = Some(crate::mime::iso8601(read.date));
        }
        if self.report.message_ids.len() < MAX_MESSAGE_IDS && !self.report.message_ids.contains(&read.message_id) {
            self.report.message_ids.push(read.message_id.clone());
        }
    }

    fn add_dmarc(&mut self, a: &Aggregate, date: i64) {
        // A period can't begin after the mail reporting it (made-up far-future days).
        let begin = a.begin.map_or(date, |begin| begin.min(date));
        // The policy of the newest mail (reports come newest first), not of the latest claimed
        // period: a made-up far-future period would keep its policy over every real report.
        if self.report.policy.is_none() {
            self.report.policy = a.policy.clone();
        }
        let org = if a.org.is_empty() { "?" } else { a.org.as_str() };
        let total = a.records.iter().fold(0u64, |sum, r| sum.saturating_add(r.count));
        match self.report.reporters.iter_mut().find(|r| r.org == org) {
            Some(r) => {
                r.reports = r.reports.saturating_add(1);
                r.messages = r.messages.saturating_add(total);
            }
            None => self.report.reporters.push(ReportReporter { org: org.into(), reports: 1, messages: total }),
        }
        let bucket = day(begin).unwrap_or_default();
        let report = &mut self.report;
        for r in &a.records {
            let passed = if r.dkim || r.spf { r.count } else { 0 };
            report.messages = report.messages.saturating_add(r.count);
            report.passed = report.passed.saturating_add(passed);
            if r.dkim {
                report.dkim_passed = report.dkim_passed.saturating_add(r.count);
            }
            if r.spf {
                report.spf_passed = report.spf_passed.saturating_add(r.count);
            }
            let disposition = match r.disposition.as_str() {
                "quarantine" => {
                    report.quarantined = report.quarantined.saturating_add(r.count);
                    "quarantine"
                }
                "reject" => {
                    report.rejected = report.rejected.saturating_add(r.count);
                    "reject"
                }
                _ => "none",
            };
            let today = self.daily.entry(bucket.clone()).or_insert_with(|| ReportDay {
                day: bucket.clone(),
                messages: 0,
                passed: 0,
            });
            today.messages = today.messages.saturating_add(r.count);
            today.passed = today.passed.saturating_add(passed);

            let source = self.sources.entry(r.ip.clone()).or_insert_with(|| ReportSource {
                ip: r.ip.clone(),
                messages: 0,
                passed: 0,
                dkim: String::new(),
                spf: String::new(),
                disposition: String::new(),
                header_from: Vec::new(),
                envelope_from: Vec::new(),
                dkim_domains: Vec::new(),
                reporters: Vec::new(),
            });
            source.messages = source.messages.saturating_add(r.count);
            source.passed = source.passed.saturating_add(passed);
            merge_state(&mut source.dkim, pass(r.dkim));
            merge_state(&mut source.spf, pass(r.spf));
            merge_state(&mut source.disposition, disposition);
            push_name(&mut source.header_from, &r.header_from);
            push_name(&mut source.envelope_from, &r.envelope_from);
            for d in &r.dkim_domains {
                push_name(&mut source.dkim_domains, d);
            }
            push_name(&mut source.reporters, org);
        }
    }

    fn add_tls(&mut self, org: &str, policy: &TlsPolicy) {
        let tls = self.tls.get_or_insert_with(TlsSummary::default);
        tls.successful = tls.successful.saturating_add(policy.successful);
        tls.failed = tls.failed.saturating_add(policy.failed);
        for f in &policy.failures {
            let known =
                tls.failures.iter().position(|t| t.result_type == f.result_type && t.receiving_mx == f.receiving_mx);
            if let Some(t) = known.and_then(|i| tls.failures.get_mut(i)) {
                t.count = t.count.saturating_add(f.count);
            } else if tls.failures.len() < MAX_SOURCES {
                tls.failures.push(f.clone());
            }
        }
        push_name(&mut tls.reporters, org);
    }

    fn finish(mut self) -> DomainReport {
        let mut sources: Vec<ReportSource> = self.sources.into_values().collect();
        sources.sort_by(|a, b| {
            let failed = |s: &ReportSource| s.messages.saturating_sub(s.passed);
            failed(b).cmp(&failed(a)).then(b.messages.cmp(&a.messages)).then(a.ip.cmp(&b.ip))
        });
        sources.truncate(MAX_SOURCES);
        self.report.sources = sources;
        self.report.daily = self.daily.into_values().filter(|d| !d.day.is_empty()).collect();
        self.report.reporters.sort_by(|a, b| b.messages.cmp(&a.messages).then(a.org.cmp(&b.org)));
        if let Some(tls) = self.tls.as_mut() {
            tls.failures.sort_by_key(|f| std::cmp::Reverse(f.count));
        }
        self.report.tls = self.tls;
        self.report
    }
}

/// The overview per domain of read report mails.
pub fn overview(days: u32, pending: u32, unreadable: u32, mut reports: Vec<ReadReport>) -> ReportOverview {
    reports.sort_by_key(|r| std::cmp::Reverse(r.date));
    let mut domains: BTreeMap<String, DomainAcc> = BTreeMap::new();
    fn acc<'a>(domains: &'a mut BTreeMap<String, DomainAcc>, domain: &str) -> &'a mut DomainAcc {
        domains.entry(domain.to_string()).or_insert_with(|| DomainAcc {
            report: DomainReport { domain: domain.to_string(), ..Default::default() },
            ..Default::default()
        })
    }
    for read in &reports {
        match &read.report {
            Parsed::Dmarc(a) => {
                let d = acc(&mut domains, &a.domain);
                d.saw(read);
                d.add_dmarc(a, read.date);
            }
            // A report about several domains counts for each of them.
            Parsed::Tlsrpt(t) => {
                for policy in &t.policies {
                    let d = acc(&mut domains, &policy.domain);
                    d.saw(read);
                    d.add_tls(&t.org, policy);
                }
            }
            Parsed::Forensic(f) if !f.domain.is_empty() => {
                let d = acc(&mut domains, &f.domain);
                d.saw(read);
                if d.report.forensic.len() < MAX_FORENSIC {
                    d.report.forensic.push(ForensicItem {
                        date: crate::mime::iso8601(f.arrival.unwrap_or(read.date)),
                        source_ip: f.source_ip.clone(),
                        from: f.from.clone(),
                        subject: f.subject.clone(),
                        auth_failure: f.auth_failure.clone(),
                        message_id: read.message_id.clone(),
                    });
                }
            }
            Parsed::Forensic(_) => {}
        }
    }
    let mut list: Vec<DomainReport> = domains.into_values().map(DomainAcc::finish).collect();
    // The busiest domains first.
    list.sort_by(|a, b| {
        let weight = |d: &DomainReport| {
            d.messages.saturating_add(d.tls.as_ref().map_or(0, |t| t.successful.saturating_add(t.failed)))
        };
        weight(b).cmp(&weight(a)).then(a.domain.cmp(&b.domain))
    });
    ReportOverview { days, pending, unreadable, domains: list }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io::Write;

    use base64::Engine as _;

    use super::*;

    #[test]
    fn report_fields_lose_direction_marks() {
        assert_eq!(clean(" bank\u{202E}moc.example\u{2066} "), "bankmoc.example");
    }

    pub(crate) const DMARC_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" ?>
<feedback>
  <report_metadata><org_name>google.com</org_name><email>noreply-dmarc-support@google.com</email>
    <report_id>123</report_id><date_range><begin>1796428800</begin><end>1796515199</end></date_range></report_metadata>
  <policy_published><domain>example.com</domain><adkim>r</adkim><aspf>r</aspf><p>none</p><sp>none</sp><pct>100</pct></policy_published>
  <record>
    <row><source_ip>192.0.2.10</source_ip><count>12</count>
      <policy_evaluated><disposition>none</disposition><dkim>pass</dkim><spf>pass</spf></policy_evaluated></row>
    <identifiers><header_from>example.com</header_from></identifiers>
    <auth_results><dkim><domain>example.com</domain><result>pass</result><selector>s1</selector></dkim>
      <spf><domain>example.com</domain><result>pass</result></spf></auth_results>
  </record>
  <record>
    <row><source_ip>203.0.113.7</source_ip><count>3</count>
      <policy_evaluated><disposition>quarantine</disposition><dkim>fail</dkim><spf>fail</spf></policy_evaluated></row>
    <identifiers><header_from>example.com</header_from><envelope_from>spoof.example</envelope_from></identifiers>
    <auth_results><spf><domain>spoof.example</domain><result>fail</result></spf></auth_results>
  </record>
</feedback>"#;

    pub(crate) const TLS_JSON: &str = r#"{"organization-name":"Google Inc.",
 "date-range":{"start-datetime":"2026-12-01T00:00:00Z","end-datetime":"2026-12-01T23:59:59Z"},
 "contact-info":"smtp-tls-reporting@google.com","report-id":"2026-12-01T00:00:00Z_example.com",
 "policies":[{"policy":{"policy-type":"sts","policy-string":["version: STSv1","mode: testing"],"policy-domain":"example.com","mx-host":["mx.example.com"]},
   "summary":{"total-successful-session-count":40,"total-failure-session-count":2},
   "failure-details":[{"result-type":"certificate-expired","sending-mta-ip":"198.51.100.5","receiving-mx-hostname":"mx.example.com","failed-session-count":2}]}]}"#;

    pub(crate) fn gzip(data: &[u8]) -> Vec<u8> {
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(data).unwrap();
        encoder.finish().unwrap()
    }

    /// A zip with one deflated file.
    pub(crate) fn zip(name: &str, data: &[u8]) -> Vec<u8> {
        let mut encoder = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(data).unwrap();
        let packed = encoder.finish().unwrap();
        let mut out = Vec::new();
        let local = |out: &mut Vec<u8>| {
            out.extend_from_slice(b"PK\x03\x04");
            out.extend_from_slice(&[20, 0, 0, 0, 8, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            out.extend_from_slice(&(packed.len() as u32).to_le_bytes());
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(&(name.len() as u16).to_le_bytes());
            out.extend_from_slice(&[0, 0]);
            out.extend_from_slice(name.as_bytes());
        };
        local(&mut out);
        out.extend_from_slice(&packed);
        let central = out.len();
        out.extend_from_slice(b"PK\x01\x02");
        out.extend_from_slice(&[20, 0, 20, 0, 0, 0, 8, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        out.extend_from_slice(&(packed.len() as u32).to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(&[0; 12]);
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        let size = out.len() - central;
        out.extend_from_slice(b"PK\x05\x06\0\0\0\0\x01\0\x01\0");
        out.extend_from_slice(&(size as u32).to_le_bytes());
        out.extend_from_slice(&(central as u32).to_le_bytes());
        out.extend_from_slice(&[0, 0]);
        out
    }

    /// A report mail with one attachment.
    pub(crate) fn mail(subject: &str, mime: &str, name: &str, data: &[u8]) -> Vec<u8> {
        let body = base64::engine::general_purpose::STANDARD.encode(data);
        format!(
            "From: noreply-dmarc-support@google.com\r\nTo: dmarc@example.com\r\nSubject: {subject}\r\n\
             Date: Wed, 02 Dec 2026 10:00:00 +0000\r\nMessage-ID: <{name}@report.example>\r\nMIME-Version: 1.0\r\n\
             Content-Type: multipart/mixed; boundary=\"b\"\r\n\r\n--b\r\nContent-Type: text/plain\r\n\r\nReport\r\n\
             --b\r\nContent-Type: {mime}; name=\"{name}\"\r\nContent-Disposition: attachment; filename=\"{name}\"\r\n\
             Content-Transfer-Encoding: base64\r\n\r\n{body}\r\n--b--\r\n"
        )
        .into_bytes()
    }

    pub(crate) fn arf() -> Vec<u8> {
        b"From: dmarc@report.example\r\nTo: dmarc@example.com\r\nSubject: DMARC Failure Report for example.com\r\n\
Date: Wed, 02 Dec 2026 10:00:00 +0000\r\nMIME-Version: 1.0\r\n\
Content-Type: multipart/report; report-type=feedback-report; boundary=\"r\"\r\n\r\n\
--r\r\nContent-Type: text/plain\r\n\r\nA mail failed DMARC.\r\n\
--r\r\nContent-Type: message/feedback-report\r\n\r\nFeedback-Type: auth-failure\r\nVersion: 1\r\n\
Source-IP: 203.0.113.9\r\nReported-Domain: example.com\r\nAuth-Failure: dmarc\r\n\
Original-Mail-From: <bounce@spoof.example>\r\nArrival-Date: Tue, 01 Dec 2026 08:00:00 +0000\r\n\r\n\
--r\r\nContent-Type: text/rfc822-headers\r\n\r\nFrom: Bank <ceo@example.com>\r\nSubject: Urgent invoice\r\n\r\n--r--\r\n"
            .to_vec()
    }

    fn attachment(name: &str, mime: &str) -> Attachment {
        Attachment {
            id: "x".into(),
            filename: name.into(),
            mime_type: mime.into(),
            size: 1,
            inline: false,
            content_id: None,
        }
    }

    #[test]
    fn tells_report_mails_from_others() {
        let none: [Attachment; 0] = [];
        let cases: Vec<(&str, Vec<Attachment>, Option<ReportKind>)> = vec![
            (
                "Report domain: example.com Submitter: google.com Report-ID: 123",
                vec![attachment("google.com!example.com!1796428800!1796515199.zip", "application/zip")],
                Some(ReportKind::Dmarc),
            ),
            (
                "[Preview] Report Domain: example.com Submitter: protection.outlook.com Report-ID: <a>",
                vec![],
                Some(ReportKind::Dmarc),
            ),
            (
                "Report Domain: example.com Submitter: mimecast.org Report-ID: x",
                vec![attachment("mimecast.org!example.com!1796428800!1796515199!12.xml.gz", "application/gzip")],
                Some(ReportKind::Dmarc),
            ),
            (
                "Report Domain: example.com Submitter: Yahoo Report-ID: <1>",
                vec![attachment("yahoo.com!example.com!1796428800!1796515199.xml.gz", "application/gzip")],
                Some(ReportKind::Dmarc),
            ),
            (
                "Report Domain: example.com Submitter: google.com Report-ID: <2026.12.01T00.00.00Z+example.com@google.com>",
                vec![attachment("google.com!example.com!1796428800!1796515199.json.gz", "application/tlsrpt+gzip")],
                Some(ReportKind::Tlsrpt),
            ),
            (
                "Report Domain: example.com Submitter: microsoft.com Report-ID: <x>",
                vec![attachment("microsoft.com!example.com!1796428800!1796515199.json.gz", "application/octet-stream")],
                Some(ReportKind::Tlsrpt),
            ),
            ("DMARC Failure Report for example.com", vec![], Some(ReportKind::Forensic)),
            ("Hi", vec![attachment("attachment", "message/feedback-report")], Some(ReportKind::Forensic)),
            ("Quarterly report: domain sales", vec![attachment("report.zip", "application/zip")], None),
            ("Wow!!! Great!!!", vec![attachment("photo.jpg", "image/jpeg")], None),
        ];
        for (subject, attachments, kind) in cases {
            assert_eq!(kind_of(subject, &attachments), kind, "{subject}");
        }
        assert_eq!(kind_of("", &none), None);
    }

    #[test]
    fn reads_dmarc_reports_zipped_gzipped_and_plain() {
        for (mime, name, data) in [
            (
                "application/zip",
                "google.com!example.com!1796428800!1796515199.zip",
                zip("report.xml", DMARC_XML.as_bytes()),
            ),
            ("application/gzip", "google.com!example.com!1796428800!1796515199.xml.gz", gzip(DMARC_XML.as_bytes())),
            ("text/xml", "google.com!example.com!1796428800!1796515199.xml", DMARC_XML.as_bytes().to_vec()),
        ] {
            let Parsed::Dmarc(report) = parse(&mail("Report domain: example.com", mime, name, &data)).unwrap() else {
                panic!("not DMARC: {name}")
            };
            assert_eq!(report.domain, "example.com");
            assert_eq!(report.org, "google.com");
            assert_eq!(report.begin, Some(1796428800));
            assert_eq!(report.policy.as_ref().map(|p| p.p.as_str()), Some("none"));
            assert_eq!(report.records.len(), 2);
            assert_eq!(report.records[1].count, 3);
            assert!(!report.records[1].dkim);
            assert_eq!(report.records[0].dkim_domains, ["example.com"]);
        }
    }

    #[test]
    fn reads_tls_and_failure_reports() {
        let raw = mail(
            "Report Domain: example.com",
            "application/tlsrpt+gzip",
            "g!example.com!1!2.json.gz",
            &gzip(TLS_JSON.as_bytes()),
        );
        let Parsed::Tlsrpt(tls) = parse(&raw).unwrap() else { panic!("not TLS") };
        assert_eq!(tls.org, "Google Inc.");
        assert_eq!(tls.policies[0].domain, "example.com");
        assert_eq!((tls.policies[0].successful, tls.policies[0].failed), (40, 2));
        assert_eq!(tls.policies[0].failures[0].receiving_mx.as_deref(), Some("mx.example.com"));

        let Parsed::Forensic(f) = parse(&arf()).unwrap() else { panic!("not ARF") };
        assert_eq!(f.domain, "example.com");
        assert_eq!(f.source_ip.as_deref(), Some("203.0.113.9"));
        assert_eq!(f.auth_failure.as_deref(), Some("dmarc"));
        assert_eq!(f.from.as_deref(), Some("ceo@example.com"));
        assert_eq!(f.subject.as_deref(), Some("Urgent invoice"));
        assert!(f.arrival.is_some());
    }

    #[test]
    fn sums_reports_per_domain() {
        // When the DMARC report's period ended.
        const SENT: i64 = 1796515199;
        let dmarc = parse(&mail("x", "application/gzip", "a!b!c!d.xml.gz", &gzip(DMARC_XML.as_bytes()))).unwrap();
        let tls = parse(&mail("x", "application/tlsrpt+json", "a!b!c!d.json", TLS_JSON.as_bytes())).unwrap();
        let forensic = parse(&arf()).unwrap();
        let reads = vec![
            ReadReport { message_id: "m1".into(), date: SENT + 100, report: dmarc.clone() },
            ReadReport { message_id: "m2".into(), date: SENT + 300, report: dmarc },
            ReadReport { message_id: "m3".into(), date: SENT + 200, report: tls },
            ReadReport { message_id: "m4".into(), date: SENT + 50, report: forensic },
        ];
        let view = overview(30, 1, 2, reads);
        assert_eq!((view.days, view.pending, view.unreadable), (30, 1, 2));
        let [d] = view.domains.as_slice() else { panic!("one domain") };
        assert_eq!((d.messages, d.passed, d.quarantined, d.rejected), (30, 24, 6, 0));
        assert_eq!(d.reporters, [ReportReporter { org: "google.com".into(), reports: 2, messages: 30 }]);
        // The failing source first.
        assert_eq!(d.sources[0].ip, "203.0.113.7");
        assert_eq!((d.sources[0].dkim.as_str(), d.sources[0].disposition.as_str()), ("fail", "quarantine"));
        assert_eq!(d.sources[0].envelope_from, ["spoof.example"]);
        assert_eq!(d.daily.len(), 1);
        assert_eq!(d.daily[0].day, "2026-12-05");
        let tls = d.tls.as_ref().unwrap();
        assert_eq!((tls.successful, tls.failed), (40, 2));
        assert_eq!(d.forensic.len(), 1);
        assert_eq!(d.message_ids, ["m2", "m3", "m1", "m4"]);
        assert_eq!(d.last_report, Some(crate::mime::iso8601(SENT + 300)));

        // A report claiming a period far after its mail counts on the mail's day, and its
        // policy doesn't beat the newer real one.
        let mut future =
            parse(&mail("x", "text/xml", "a!b!c!d.xml", DMARC_XML.replace("<p>none</p>", "<p>reject</p>").as_bytes()))
                .unwrap();
        let Parsed::Dmarc(a) = &mut future else { panic!("not DMARC") };
        a.begin = Some(4_000_000_000);
        let real = parse(&mail("x", "text/xml", "a!b!c!d.xml", DMARC_XML.as_bytes())).unwrap();
        let view = overview(
            30,
            0,
            0,
            vec![
                ReadReport { message_id: "old".into(), date: SENT, report: future },
                ReadReport { message_id: "new".into(), date: SENT + 86_400, report: real },
            ],
        );
        let [d] = view.domains.as_slice() else { panic!("one domain") };
        assert_eq!(d.policy.as_ref().map(|p| p.p.as_str()), Some("none"));
        assert!(d.daily.iter().all(|day| day.day.as_str() < "2027"));
    }

    #[test]
    fn huge_lists_are_not_kept_whole() {
        // A report unpacked to the limit with tiny entries: millions of them must not all be
        // held in memory before being cut to MAX_RECORDS.
        let xml = format!(
            "<feedback><policy_published><domain>example.com</domain></policy_published>{}</feedback>",
            "<record/>".repeat(MAX_UNPACKED / 9 - 20)
        );
        let Ok(Parsed::Dmarc(a)) = read_file(xml.as_bytes()) else { panic!("not read") };
        assert_eq!(a.records.len(), MAX_RECORDS);
        let json = format!(
            "{{\"policies\":[{{\"policy\":{{\"policy-domain\":\"example.com\"}},\"failure-details\":[{}{{}}]}}]}}",
            "{},".repeat(MAX_UNPACKED / 3 - 30)
        );
        let Ok(Parsed::Tlsrpt(t)) = read_file(json.as_bytes()) else { panic!("not read") };
        assert_eq!(t.policies[0].failures.len(), MAX_RECORDS);
    }

    #[test]
    fn survives_broken_and_hostile_reports() {
        // Zip bombs and gzip bombs stop at the limit.
        let zeros = vec![0u8; MAX_UNPACKED + 1024];
        assert!(parse(&mail("x", "application/gzip", "a!b!c!d.xml.gz", &gzip(&zeros))).is_err());
        assert!(parse(&mail("x", "application/zip", "a!b!c!d.zip", &zip("r.xml", &zeros))).is_err());
        // Deep nesting, no domain, garbage.
        let deep = format!("<feedback>{}</feedback>", "<a>".repeat(50_000));
        assert!(read_file(deep.as_bytes()).is_err());
        assert!(read_file(b"<feedback></feedback>").is_err());
        assert!(read_file(b"{\"policies\":[]}").is_err());
        assert!(read_file(&[0xff, 0xfe, 0x00]).is_err());
        assert!(parse(b"").is_err());
        assert!(parse(&vec![b'A'; MAX_RAW + 1]).is_err());
        // Every cut of a zip, and junk in its fields, gives an answer, never a panic.
        let good = zip("report.xml", DMARC_XML.as_bytes());
        for end in 0..good.len() {
            let _ = unzip(&good[..end], &mut MAX_UNPACKED.clone());
        }
        let mut seed: u32 = 7;
        for _ in 0..2000 {
            let mut bent = good.clone();
            for _ in 0..4 {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
                let at = seed as usize % bent.len();
                bent[at] = (seed >> 16) as u8;
            }
            let _ = unzip(&bent, &mut MAX_UNPACKED.clone());
        }
        // Cut mails.
        for raw in [arf(), mail("x", "application/gzip", "a!b!c!d.xml.gz", &gzip(DMARC_XML.as_bytes()))] {
            for end in (0..raw.len()).step_by(7) {
                let _ = parse(&raw[..end]);
            }
        }
    }
}
