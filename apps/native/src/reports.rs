//! The report overview (Tauri: features/reports): `Engine::report_overview` as one card per
//! domain, judged and sorted by `uwumail_core::report_summary`; asks again while reports are still
//! being read. And the question above the mail whether a mailbox's reports go there
//! (`set_reports_separate`). Without an engine it shows two demo domains.

use std::cell::RefCell;
use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use uwumail_core::model::{DomainReport, ReportOverview};
use uwumail_core::report_summary::{self, Reason, Verdict};

use crate::engine::Online;
use crate::sections::toast;
use crate::{AppWindow, ReportBar, ReportDomain, ReportTag, ReportsData};

const PERIODS: [u32; 3] = [7, 30, 90];
/// How soon it asks again while reports are still being read (the engine reads 25 per call).
const AGAIN: Duration = Duration::from_millis(1500);

struct Page {
    online: Option<Arc<Online>>,
    weak: slint::Weak<AppWindow>,
    overview: ReportOverview,
    /// Domains whose details are shown, by name; `None` until first shown (then the ones that
    /// need attention are open).
    open: Option<HashSet<String>>,
    /// The mailbox the question is about.
    prompt: Option<String>,
    timer: slint::Timer,
}

thread_local! {
    static PAGE: RefCell<Option<Page>> = const { RefCell::new(None) };
}

fn with_page<T>(f: impl FnOnce(&mut Page) -> T) -> Option<T> {
    PAGE.with(|page| page.borrow_mut().as_mut().map(f))
}

/// `98,7 %`, floored so 99.97 % with failures never reads as 100 %.
pub fn percent(rate: f64) -> String {
    let tenths = (rate * 1000.0).floor() / 10.0;
    if tenths.fract() == 0.0 { format!("{tenths:.0} %") } else { format!("{tenths:.1} %").replace('.', ",") }
}

/// `12.345`, as German writes numbers.
pub fn number(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(c);
    }
    out
}

fn plural(count: usize, one: &str, many: &str) -> String {
    if count == 1 { one.replace("{}", "1") } else { many.replace("{}", &count.to_string()) }
}

pub fn attach(ui: &AppWindow, online: Option<Arc<Online>>) {
    let data = ui.global::<ReportsData>();
    let demo = online.is_none();
    PAGE.with(|page| {
        *page.borrow_mut() = Some(Page {
            online,
            weak: ui.as_weak(),
            overview: ReportOverview::default(),
            open: None,
            prompt: None,
            timer: slint::Timer::default(),
        })
    });
    data.on_set_period(|period| {
        with_page(|page| {
            if let Some(ui) = page.weak.upgrade() {
                ui.global::<ReportsData>().set_period(period);
            }
        });
        load();
    });
    data.on_reload(load);
    data.on_toggle(|index| {
        with_page(|page| {
            let Some(domain) = page.overview.domains.get(index as usize).map(|d| d.domain.clone()) else { return };
            let open = page.open.get_or_insert_with(HashSet::new);
            if !open.remove(&domain) {
                open.insert(domain);
            }
            show(page);
        });
    });
    data.on_answer(|separate| {
        let Some((online, account)) = with_page(|page| page.online.clone().zip(page.prompt.clone())).flatten() else {
            return;
        };
        with_page(|page| {
            if let Some(ui) = page.weak.upgrade() {
                ui.global::<ReportsData>().set_prompt_busy(true);
            }
        });
        let engine = online.engine.clone();
        online.run(async move { engine.set_reports_separate(&account, separate) }, |result| {
            if let Err(error) = result {
                toast(&format!("Konnte nicht gespeichert werden: {error}"), true, None);
            }
            accounts();
            load();
        });
    });
    if demo {
        data.set_available(true);
        with_page(|page| {
            page.overview = demo_overview();
            report_summary::sort_domains(&mut page.overview.domains);
            show(page);
        });
    } else {
        accounts();
        load();
    }
}

/// Which mailboxes collect their reports: the section, and the question above the mail.
fn accounts() {
    let Some(online) = with_page(|page| page.online.clone()).flatten() else { return };
    let engine = online.engine.clone();
    online.run(async move { (engine.report_accounts(), engine.list_accounts()) }, |(reports, names)| {
        with_page(|page| {
            let Some(ui) = page.weak.upgrade() else { return };
            let data = ui.global::<ReportsData>();
            let reports = reports.unwrap_or_default();
            data.set_available(report_summary::available(&reports));
            data.set_prompt_busy(false);
            let ask = report_summary::prompt_account(&reports);
            page.prompt = ask.map(|a| a.account_id.clone());
            let text = ask.map(|ask| {
                let name = names
                    .ok()
                    .and_then(|n| n.into_iter().find(|n| n.id == ask.account_id))
                    .map(|n| if n.display_name.trim().is_empty() { n.email } else { n.display_name })
                    .unwrap_or_default();
                if ask.share >= report_summary::MOSTLY_REPORTS {
                    format!("{name} empfängt fast nur DMARC-/TLS-Reports ({} in 30 Tagen). Sollen sie ausgewertet in der Report-Übersicht statt als Mails erscheinen?", ask.recent)
                } else {
                    format!("In {name} kommen regelmäßig DMARC-/TLS-Reports an ({} in 30 Tagen). Sollen sie gesammelt in der Report-Übersicht statt im Postfach erscheinen?", ask.recent)
                }
            });
            data.set_prompt(text.unwrap_or_default().into());
        });
    });
}

fn load() {
    let Some((online, days)) = with_page(|page| {
        let ui = page.weak.upgrade()?;
        let data = ui.global::<ReportsData>();
        data.set_loading(true);
        let days = PERIODS.get(data.get_period() as usize).copied().unwrap_or(30);
        Some((page.online.clone()?, days))
    })
    .flatten() else {
        return;
    };
    let engine = online.engine.clone();
    online.run(async move { engine.report_overview(days).await }, |result| {
        with_page(|page| {
            let Some(ui) = page.weak.upgrade() else { return };
            let data = ui.global::<ReportsData>();
            data.set_loading(false);
            match result {
                Ok(mut overview) => {
                    data.set_error(SharedString::new());
                    report_summary::sort_domains(&mut overview.domains);
                    let again = overview.pending > 0;
                    page.overview = overview;
                    if again {
                        page.timer.start(slint::TimerMode::SingleShot, AGAIN, load);
                    }
                }
                Err(error) => data.set_error(error.to_string().into()),
            }
            show(page);
        });
    });
}

fn show(page: &mut Page) {
    let Some(ui) = page.weak.upgrade() else { return };
    let data = ui.global::<ReportsData>();
    let overview = &page.overview;
    let summaries: Vec<_> = overview.domains.iter().map(report_summary::summarize).collect();
    let open = page.open.get_or_insert_with(|| {
        overview
            .domains
            .iter()
            .zip(&summaries)
            .filter(|(_, s)| matches!(s.verdict, Verdict::Bad | Verdict::Minor))
            .map(|(d, _)| d.domain.clone())
            .collect()
    });
    let needs = summaries.iter().filter(|s| matches!(s.verdict, Verdict::Bad | Verdict::Minor)).count();
    let total = overview.domains.len();
    let messages: u64 = overview.domains.iter().map(|d| d.messages).sum();
    let passed: u64 = overview.domains.iter().map(|d| d.passed).sum();
    let overall = if total == 0 {
        String::new()
    } else if needs > 0 {
        let verb = if needs == 1 { "braucht" } else { "brauchen" };
        let place = if needs == 1 { "der Karte" } else { "den Karten" };
        format!("{needs} von {total} Domains {verb} Aufmerksamkeit. Details stehen in {place}.")
    } else {
        let rate = if messages > 0 { percent(passed as f64 / messages as f64) } else { "–".into() };
        if total == 1 {
            format!("Alles in Ordnung: {} Mails, {rate} DMARC bestanden.", number(messages))
        } else {
            format!("Alles in Ordnung: {total} Domains, {} Mails, {rate} DMARC bestanden.", number(messages))
        }
    };
    data.set_overall(overall.into());
    data.set_overall_good(needs == 0);
    let pending = overview.pending as usize;
    data.set_pending(if pending > 0 {
        plural(pending, "{} Report wird noch ausgewertet …", "{} Reports werden noch ausgewertet …").into()
    } else {
        SharedString::new()
    });
    data.set_unreadable(if overview.unreadable > 0 {
        plural(
            overview.unreadable as usize,
            "{} Report konnte nicht gelesen werden.",
            "{} Reports konnten nicht gelesen werden.",
        )
        .into()
    } else {
        SharedString::new()
    });
    let days = PERIODS.get(data.get_period() as usize).copied().unwrap_or(30) as usize;
    data.set_empty_body(
        plural(
            days,
            "Im letzten Tag kamen keine DMARC- oder TLS-Reports an. Wähle einen längeren Zeitraum.",
            "In den letzten {} Tagen kamen keine DMARC- oder TLS-Reports an. Wähle einen längeren Zeitraum.",
        )
        .into(),
    );
    let domains: Vec<_> =
        overview.domains.iter().zip(&summaries).map(|(d, s)| domain_of(d, s, open.contains(&d.domain))).collect();
    data.set_domains(ModelRc::new(VecModel::from(domains)));
}

fn reason_text(reason: &Reason, ip: &str, domain: &str) -> String {
    match reason {
        Reason::NoDkim => format!("Keine DKIM-Signatur. Ist das dein Dienst, richte dort DKIM für {domain} ein."),
        Reason::DkimForeign(other) => format!("Signiert mit {other} statt mit deiner Domain. Richte im Dienst eine DKIM-Signatur für deine eigene Domain ein."),
        Reason::DkimFail => "Die DKIM-Signatur ist ungültig, etwa weil die Mail unterwegs verändert wurde oder der Schlüssel im DNS nicht mehr passt.".into(),
        Reason::SpfForeign(other) => format!("Absender im Umschlag ist {other}, nicht deine Domain – SPF zählt dann nicht für DMARC. Stell im Dienst eine eigene Bounce-Domain ein."),
        Reason::SpfFail => format!("{ip} steht nicht in deinem SPF-Eintrag. Ist das dein Server, nimm ihn dort auf."),
    }
}

fn domain_of(domain: &DomainReport, summary: &report_summary::DomainSummary, open: bool) -> ReportDomain {
    let tone = match summary.verdict {
        Verdict::Good => 1,
        Verdict::Minor => 2,
        Verdict::Bad => 3,
        Verdict::Empty => 0,
    };
    let mut tags: Vec<ReportTag> = match summary.verdict {
        Verdict::Good => vec!["Alles bestanden".to_string()],
        Verdict::Empty => vec!["Keine Daten".to_string()],
        _ => [
            (summary.failing_sources > 0)
                .then(|| plural(summary.failing_sources, "{} Quelle schlägt fehl", "{} Quellen schlagen fehl")),
            (summary.tls_failed > 0).then(|| format!("{} TLS-Fehler", number(summary.tls_failed))),
            (summary.forensic > 0).then(|| plural(summary.forensic, "{} Fehlerbericht", "{} Fehlerberichte")),
        ]
        .into_iter()
        .flatten()
        .collect(),
    }
    .into_iter()
    .map(|text| ReportTag { text: text.into(), tone })
    .collect();
    if let Some(policy) = &domain.policy {
        let pct = policy.pct.filter(|&p| p < 100).map(|p| format!(" · pct={p}")).unwrap_or_default();
        tags.push(ReportTag {
            text: format!("p={}{pct}", policy.p).into(),
            tone: if policy.p == "none" { 0 } else { 1 },
        });
    }
    let max = domain.daily.iter().map(|d| d.messages).max().unwrap_or(1).max(1) as f32;
    let failed_days = domain.daily.iter().filter(|d| d.messages > d.passed).count();
    let bars = domain
        .daily
        .iter()
        .map(|d| ReportBar {
            total: d.messages as f32 / max,
            failed: d.messages.saturating_sub(d.passed) as f32 / max,
            spoken: format!("{}: {} Mails, {} fehlgeschlagen", d.day, d.messages, d.messages.saturating_sub(d.passed))
                .into(),
        })
        .collect::<Vec<_>>();
    let mut sources = domain.sources.clone();
    sources.sort_by_key(|s| (std::cmp::Reverse(report_summary::failed_of(s)), std::cmp::Reverse(s.messages)));
    let failing: Vec<_> = sources.iter().filter(|s| report_summary::failed_of(s) > 0).collect();
    let mut todo: Vec<SharedString> = failing
        .iter()
        .take(5)
        .map(|s| {
            let failed = report_summary::failed_of(s);
            let head = if s.messages == 1 {
                format!("{}: {failed} von 1 Mail fehlgeschlagen", s.ip)
            } else {
                format!("{}: {failed} von {} Mails fehlgeschlagen", s.ip, number(s.messages))
            };
            let reasons = report_summary::reasons_for(s);
            let spoof = s.passed == 0 && reasons.contains(&Reason::NoDkim);
            let mut lines: Vec<String> = reasons.iter().map(|r| reason_text(r, &s.ip, &domain.domain)).collect();
            if spoof {
                lines.push("Kennst du diese Quelle nicht, versucht vermutlich jemand, in deinem Namen zu senden. Eine strengere Policy (quarantine oder reject) hält das auf.".into());
            }
            let reasons = lines.join(" ");
            SharedString::from(format!("{head}. {reasons}"))
        })
        .collect();
    if failing.len() > 5 {
        todo.push(
            plural(failing.len() - 5, "{} weitere Quelle schlägt fehl.", "{} weitere Quellen schlagen fehl.").into(),
        );
    }
    let disposition = |d: &str| match d {
        "quarantine" => "Spam",
        "reject" => "Abgelehnt",
        "mixed" => "Gemischt",
        _ => "Zugestellt",
    };
    let source_lines = sources
        .iter()
        .map(|s| {
            let result = if s.passed >= s.messages {
                "OK"
            } else if s.passed == 0 {
                "Fehler"
            } else {
                "Teils"
            };
            SharedString::from(format!(
                "{} · {} Mails · DMARC {result} · {}{}",
                s.ip,
                number(s.messages),
                disposition(&s.disposition),
                if s.header_from.is_empty() { String::new() } else { format!(" · {}", s.header_from.join(", ")) }
            ))
        })
        .collect::<Vec<_>>();
    let tls = domain
        .tls
        .iter()
        .flat_map(|tls| {
            let head =
                format!("{} Verbindungen verschlüsselt, {} fehlgeschlagen", number(tls.successful), number(tls.failed));
            std::iter::once(head).chain(tls.failures.iter().map(|f| {
                let what = tls_text(&f.result_type);
                let mx = f.receiving_mx.as_deref().map(|mx| format!(" ({mx})")).unwrap_or_default();
                format!("{}-mal: {what}{mx}", number(f.count))
            }))
        })
        .map(SharedString::from)
        .collect::<Vec<_>>();
    let forensic = domain
        .forensic
        .iter()
        .map(|f| {
            let subject = f.subject.clone().unwrap_or_else(|| "(ohne Betreff)".into());
            let parts = [
                Some(crate::sections::when_text(&f.date)),
                Some(subject),
                f.source_ip.as_ref().map(|ip| format!("von {ip}")),
                f.auth_failure.as_ref().map(|what| format!("Grund: {what}")),
            ];
            SharedString::from(parts.into_iter().flatten().collect::<Vec<_>>().join(" · "))
        })
        .collect::<Vec<_>>();
    let policy_hint = match &domain.policy {
        Some(policy) if policy.p == "none" && summary.verdict == Verdict::Good => {
            "Die Policy steht auf p=none (nur beobachten). Alle Quellen bestehen: Hebe sie auf p=quarantine an, damit gefälschte Mails im Spam landen."
        }
        Some(policy) if policy.p == "none" => {
            "Die Policy steht auf p=none (nur beobachten). Bring erst die fehlschlagenden eigenen Quellen in Ordnung, dann hebe sie auf p=quarantine an."
        }
        _ => "",
    };
    ReportDomain {
        name: domain.domain.clone().into(),
        tone: if tone == 1 { 0 } else { tone },
        tags: ModelRc::new(VecModel::from(tags)),
        has_numbers: domain.messages > 0,
        rate: percent(summary.rate.unwrap_or(0.0)).into(),
        messages: number(domain.messages).into(),
        failed: number(summary.failed).into(),
        held: if domain.quarantined > 0 || domain.rejected > 0 {
            format!("{} Spam · {} abgelehnt", number(domain.quarantined), number(domain.rejected)).into()
        } else {
            SharedString::new()
        },
        bars: ModelRc::new(VecModel::from(bars)),
        bars_caption: plural(failed_days, "{} Tag mit Fehlschlägen", "{} Tage mit Fehlschlägen").into(),
        policy_hint: policy_hint.into(),
        reporters: if domain.reporters.is_empty() {
            SharedString::new()
        } else {
            let list = domain
                .reporters
                .iter()
                .map(|r| format!("{} ({})", r.org, number(r.reports as u64)))
                .collect::<Vec<_>>();
            format!("Gemeldet von {}", list.join(", ")).into()
        },
        open,
        details: plural(domain.sources.len(), "Details · {} Quelle", "Details · {} Quellen").into(),
        todo: ModelRc::new(VecModel::from(todo)),
        sources: ModelRc::new(VecModel::from(source_lines)),
        tls: ModelRc::new(VecModel::from(tls)),
        forensic: ModelRc::new(VecModel::from(forensic)),
        last_report: domain
            .last_report
            .as_deref()
            .map(|at| format!("Neuester Report: {}", crate::sections::when_text(at)))
            .unwrap_or_default()
            .into(),
    }
}

fn tls_text(kind: &str) -> &str {
    match kind {
        "starttls-not-supported" => "Dein Mailserver bietet kein STARTTLS an.",
        "certificate-host-mismatch" => "Das Zertifikat passt nicht zum Namen des Mailservers.",
        "certificate-expired" => "Das Zertifikat des Mailservers ist abgelaufen. Erneuere es.",
        "certificate-not-trusted" => {
            "Dem Zertifikat wird nicht vertraut (selbst signiert oder Zwischenzertifikat fehlt)."
        }
        "validation-failure" => "Das Zertifikat konnte nicht geprüft werden.",
        "sts-policy-fetch-error" => "Die MTA-STS-Policy war nicht abrufbar.",
        "sts-policy-invalid" => "Die MTA-STS-Policy ist fehlerhaft.",
        "sts-webpki-invalid" => "Das Zertifikat der MTA-STS-Seite ist ungültig.",
        "tlsa-invalid" => "Der TLSA-Eintrag (DANE) passt nicht zum Zertifikat.",
        "dnssec-invalid" => "Die DNSSEC-Prüfung ist fehlgeschlagen.",
        "dane-required" => "DANE ist verlangt, aber nicht nutzbar.",
        other => other,
    }
}

/// Two domains for the demo: one fine, one with a foreign sender and a TLS failure.
fn demo_overview() -> ReportOverview {
    use uwumail_core::model::{ReportDay, ReportPolicy, ReportReporter, ReportSource, TlsFailure, TlsSummary};
    let day = |n: u32, messages: u64, passed: u64| ReportDay { day: format!("2026-12-{n:02}"), messages, passed };
    let source = |ip: &str, messages: u64, passed: u64, dkim: &str, domains: &[&str]| ReportSource {
        ip: ip.into(),
        messages,
        passed,
        dkim: dkim.into(),
        spf: if passed == messages { "pass".into() } else { "fail".into() },
        disposition: "none".into(),
        header_from: vec!["example.com".into()],
        envelope_from: vec![],
        dkim_domains: domains.iter().map(|d| d.to_string()).collect(),
        reporters: vec!["google.com".into()],
    };
    let reporter = |org: &str, reports: u32| ReportReporter { org: org.into(), reports, messages: 0 };
    ReportOverview {
        days: 30,
        pending: 0,
        unreadable: 0,
        domains: vec![
            DomainReport {
                domain: "example.org".into(),
                policy: Some(ReportPolicy { p: "reject".into(), sp: None, pct: None, adkim: None, aspf: None }),
                messages: 812,
                passed: 812,
                dkim_passed: 812,
                spf_passed: 812,
                reporters: vec![reporter("google.com", 30), reporter("Yahoo", 12)],
                sources: vec![source("198.51.100.7", 812, 812, "pass", &["example.org"])],
                daily: (1..=14).map(|n| day(n, 40 + u64::from(n % 5) * 9, 40 + u64::from(n % 5) * 9)).collect(),
                ..Default::default()
            },
            DomainReport {
                domain: "example.com".into(),
                policy: Some(ReportPolicy { p: "none".into(), sp: None, pct: None, adkim: None, aspf: None }),
                messages: 1240,
                passed: 1180,
                dkim_passed: 1190,
                spf_passed: 1200,
                quarantined: 12,
                rejected: 0,
                reporters: vec![reporter("google.com", 30), reporter("Microsoft", 28)],
                sources: vec![
                    source("192.0.2.10", 1180, 1180, "pass", &["example.com"]),
                    source("203.0.113.44", 60, 0, "fail", &["mailer.example.net"]),
                ],
                daily: (1..=14)
                    .map(|n| day(n, 80 + u64::from(n % 4) * 7, 80 + u64::from(n % 4) * 7 - u64::from(n % 3) * 3))
                    .collect(),
                tls: Some(TlsSummary {
                    successful: 940,
                    failed: 6,
                    failures: vec![TlsFailure {
                        result_type: "certificate-expired".into(),
                        receiving_mx: Some("mx.example.com".into()),
                        count: 6,
                    }],
                    reporters: vec!["google.com".into()],
                }),
                ..Default::default()
            },
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_read_german() {
        assert_eq!(number(1234567), "1.234.567");
        assert_eq!(number(12), "12");
        assert_eq!(percent(0.9997), "99,9 %");
        assert_eq!(percent(1.0), "100 %");
    }

    #[test]
    fn the_demo_card_says_what_to_do() {
        let mut overview = demo_overview();
        report_summary::sort_domains(&mut overview.domains);
        let first = &overview.domains[0];
        let card = domain_of(first, &report_summary::summarize(first), true);
        assert_eq!(card.name, "example.com");
        use slint::Model;
        let todo = card.todo.row_data(0).unwrap();
        assert!(todo.contains("mailer.example.net"), "{todo}");
        assert!(card.policy_hint.contains("p=none"));
    }
}
