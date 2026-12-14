//! The report overview at a glance (as the Tauri app's `lib/reports.ts`): a verdict per domain,
//! the domains that need something first, and why a source fails DMARC.

use crate::model::{DomainReport, ReportAccount, ReportSource};

/// At least this many report mails in 30 days before UwUMail asks where they should go.
pub const PROMPT_MIN_RECENT: u32 = 3;
/// From this share of the inbox on, the question says the mailbox gets almost only reports.
pub const MOSTLY_REPORTS: f64 = 0.6;
/// Below this share of failed mail a domain needs a look, not action (forwarders, mailing lists).
const MINOR_SHARE: f64 = 0.02;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Verdict {
    /// Enough fails to act on.
    Bad,
    /// A few fails.
    Minor,
    Good,
    /// No data.
    Empty,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DomainSummary {
    pub verdict: Verdict,
    /// Share of DMARC-passed mail, 0..1; `None` without aggregate data.
    pub rate: Option<f64>,
    pub failed: u64,
    pub failing_sources: usize,
    pub tls_failed: u64,
    pub forensic: usize,
}

pub fn failed_of(source: &ReportSource) -> u64 {
    source.messages.saturating_sub(source.passed)
}

/// Whether some mailbox collects its reports in the overview.
pub fn available(accounts: &[ReportAccount]) -> bool {
    accounts.iter().any(|a| a.separate == Some(true))
}

/// The mailbox to ask about its reports: not asked yet and getting some regularly.
pub fn prompt_account(accounts: &[ReportAccount]) -> Option<&ReportAccount> {
    accounts.iter().find(|a| a.separate.is_none() && a.recent >= PROMPT_MIN_RECENT)
}

pub fn summarize(domain: &DomainReport) -> DomainSummary {
    let failed = domain.messages.saturating_sub(domain.passed);
    let tls_failed = domain.tls.as_ref().map_or(0, |t| t.failed);
    let tls_total = tls_failed + domain.tls.as_ref().map_or(0, |t| t.successful);
    let share = |part: u64, whole: u64| whole > 0 && part as f64 / whole as f64 >= MINOR_SHARE;
    let verdict = if domain.messages == 0 && tls_total == 0 && domain.forensic.is_empty() {
        Verdict::Empty
    } else if share(failed, domain.messages) || share(tls_failed, tls_total) {
        Verdict::Bad
    } else if failed > 0 || tls_failed > 0 || !domain.forensic.is_empty() {
        Verdict::Minor
    } else {
        Verdict::Good
    };
    DomainSummary {
        verdict,
        rate: (domain.messages > 0).then(|| domain.passed as f64 / domain.messages as f64),
        failed,
        failing_sources: domain.sources.iter().filter(|s| failed_of(s) > 0).count(),
        tls_failed,
        forensic: domain.forensic.len(),
    }
}

/// The domains that need something first, then the busiest.
pub fn sort_domains(domains: &mut [DomainReport]) {
    domains.sort_by_cached_key(|d| {
        let summary = summarize(d);
        (summary.verdict, std::cmp::Reverse(summary.failed), std::cmp::Reverse(d.messages), d.domain.clone())
    });
}

/// Whether two domains belong together under relaxed DMARC alignment.
/// shortcut: compares the last two labels instead of the Public Suffix List, so `a.co.uk` and
/// `b.co.uk` count as aligned; upgrade if the hints ever mislead on such domains.
pub fn aligned(a: &str, b: &str) -> bool {
    let base = |d: &str| {
        let d = d.trim_end_matches('.').to_lowercase();
        let labels: Vec<&str> = d.split('.').collect();
        labels[labels.len().saturating_sub(2)..].join(".")
    };
    base(a) == base(b)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reason {
    NoDkim,
    DkimForeign(String),
    DkimFail,
    SpfForeign(String),
    SpfFail,
}

/// Why a source fails DMARC, as far as the report tells; empty when it passes.
pub fn reasons_for(source: &ReportSource) -> Vec<Reason> {
    if failed_of(source) == 0 {
        return Vec::new();
    }
    let fits = |domain: &str| source.header_from.is_empty() || source.header_from.iter().any(|f| aligned(f, domain));
    let mut reasons = Vec::new();
    if source.dkim != "pass" {
        reasons.push(match source.dkim_domains.first() {
            None => Reason::NoDkim,
            Some(first) if !source.dkim_domains.iter().any(|d| fits(d)) => Reason::DkimForeign(first.clone()),
            Some(_) => Reason::DkimFail,
        });
    }
    if source.spf != "pass" {
        reasons.push(match source.envelope_from.first() {
            Some(first) if !source.envelope_from.iter().any(|d| fits(d)) => Reason::SpfForeign(first.clone()),
            _ => Reason::SpfFail,
        });
    }
    reasons
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::TlsSummary;

    fn source(messages: u64, passed: u64, dkim: &str, dkim_domains: &[&str]) -> ReportSource {
        ReportSource {
            ip: "192.0.2.1".into(),
            messages,
            passed,
            dkim: dkim.into(),
            spf: "pass".into(),
            disposition: "none".into(),
            header_from: vec!["example.com".into()],
            envelope_from: vec![],
            dkim_domains: dkim_domains.iter().map(|d| d.to_string()).collect(),
            reporters: vec![],
        }
    }

    #[test]
    fn verdicts_and_order() {
        let good = DomainReport { domain: "b.example".into(), messages: 100, passed: 100, ..Default::default() };
        let minor = DomainReport {
            domain: "c.example".into(),
            messages: 1000,
            passed: 999,
            sources: vec![source(1, 0, "fail", &[])],
            ..Default::default()
        };
        let bad = DomainReport {
            domain: "d.example".into(),
            tls: Some(TlsSummary { successful: 10, failed: 5, ..Default::default() }),
            ..Default::default()
        };
        let empty = DomainReport { domain: "a.example".into(), ..Default::default() };
        assert_eq!(summarize(&good).verdict, Verdict::Good);
        assert_eq!(summarize(&minor).failing_sources, 1);
        let mut all = vec![empty, good, minor, bad];
        sort_domains(&mut all);
        let names: Vec<_> = all.iter().map(|d| d.domain.as_str()).collect();
        assert_eq!(names, ["d.example", "c.example", "b.example", "a.example"]);
    }

    #[test]
    fn reasons_name_the_fix() {
        assert_eq!(reasons_for(&source(5, 0, "fail", &[])), [Reason::NoDkim]);
        assert_eq!(
            reasons_for(&source(5, 0, "fail", &["mailer.example.net"])),
            [Reason::DkimForeign("mailer.example.net".into())]
        );
        assert_eq!(reasons_for(&source(5, 0, "fail", &["mail.example.com"])), [Reason::DkimFail]);
        assert!(reasons_for(&source(5, 5, "pass", &[])).is_empty());
        assert!(aligned("news.example.com", "EXAMPLE.com."));
    }
}
