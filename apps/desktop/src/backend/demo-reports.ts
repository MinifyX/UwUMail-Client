// The report overview of the demo: made-up DMARC/TLS results for the studio's domains. Only
// reserved names and documentation addresses (RFC 2606, RFC 5737, RFC 3849).

import type { DomainReport, Message, ReportOverview, ReportSource } from "./types";

/** Whether a mail is a DMARC aggregate, TLS or failure report; the demo's stand-in for the engine's check. */
export function isReportMail(message: Pick<Message, "subject" | "attachments">): boolean {
  return (
    /Report Domain:.*Submitter:|DMARC Failure Report/i.test(message.subject) ||
    message.attachments.some((a) => /tlsrpt|feedback-report/i.test(a.mimeType))
  );
}

const DAY = 86_400_000;

/** Per day over `days`, a gentle wave so the bars don't all look the same. */
function dailyOf(days: number, now: number, perDay: number, failedEvery: number, failed: number) {
  return Array.from({ length: days }, (_, i) => {
    const day = new Date(now - (days - 1 - i) * DAY).toISOString().slice(0, 10);
    const messages = Math.round(perDay * (0.7 + 0.3 * Math.sin(i * 1.3) ** 2));
    const lost = i % failedEvery === 2 ? failed : 0;
    return { day, messages, passed: Math.max(0, messages - lost) };
  });
}

const scale = (n: number, days: number) => Math.max(1, Math.round((n * days) / 30));

function source(partial: Partial<ReportSource> & Pick<ReportSource, "ip" | "messages" | "passed">): ReportSource {
  return {
    dkim: "pass",
    spf: "pass",
    disposition: "none",
    headerFrom: ["pixelstudio.example"],
    envelopeFrom: ["pixelstudio.example"],
    dkimDomains: ["pixelstudio.example"],
    reporters: ["Google", "Outlook.com"],
    ...partial,
  };
}

function totals(sources: ReportSource[]) {
  const sum = (pick: (s: ReportSource) => number) => sources.reduce((n, s) => n + pick(s), 0);
  return {
    messages: sum((s) => s.messages),
    passed: sum((s) => s.passed),
    dkimPassed: sum((s) => (s.dkim === "pass" ? s.messages : 0)),
    spfPassed: sum((s) => (s.spf === "pass" ? s.messages : 0)),
  };
}

/** The overview of the report mails given (those of mailboxes that collect them). */
export function demoReportOverview(days: number, mails: Message[], now = Date.now()): ReportOverview {
  const idsFor = (domain: string) =>
    mails
      .filter((m) => m.subject.includes(domain))
      .sort((a, b) => b.date.localeCompare(a.date))
      .map((m) => m.id);
  const domains: DomainReport[] = [];

  const studioIds = idsFor("pixelstudio.example");
  if (studioIds.length > 0) {
    const forensic = mails.find((m) => /DMARC Failure Report/i.test(m.subject));
    const sources = [
      // A newsletter service that signs with its own domain and sends from its own bounce address.
      source({
        ip: "198.51.100.24",
        messages: scale(184, days),
        passed: 0,
        dkim: "fail",
        spf: "fail",
        envelopeFrom: ["bounces.mailer.example.net"],
        dkimDomains: ["mailer.example.net"],
      }),
      // Someone else using the name: neither signed nor allowed.
      source({
        ip: "203.0.113.77",
        messages: scale(12, days),
        passed: 0,
        dkim: "fail",
        spf: "fail",
        envelopeFrom: ["203-0-113-77.dsl.example.org"],
        dkimDomains: [],
        reporters: ["Google"],
      }),
      // Forwarded by a mailing list: SPF breaks, the signature mostly survives.
      source({
        ip: "2001:db8:4860:4864:20::1b",
        messages: scale(40, days),
        passed: scale(31, days),
        spf: "fail",
        dkim: "mixed",
        envelopeFrom: ["lists.example.org"],
        reporters: ["Outlook.com"],
      }),
      source({ ip: "2001:db8:4860:4864:20::2a", messages: scale(3_920, days), passed: scale(3_920, days) }),
      source({ ip: "192.0.2.15", messages: scale(612, days), passed: scale(612, days) }),
    ];
    domains.push({
      domain: "pixelstudio.example",
      policy: { p: "none", sp: null, pct: 100, adkim: "r", aspf: "r" },
      ...totals(sources),
      quarantined: 0,
      rejected: 0,
      reporters: [
        { org: "Google", reports: scale(30, days), messages: scale(3_410, days) },
        { org: "Outlook.com", reports: scale(28, days), messages: scale(1_358, days) },
      ],
      sources,
      daily: dailyOf(days, now, 160, 5, 9),
      tls: {
        successful: scale(1_184, days),
        failed: scale(6, days),
        failures: [
          { resultType: "certificate-expired", receivingMx: "mx2.pixelstudio.example", count: scale(6, days) },
        ],
        reporters: ["Google", "Microsoft"],
      },
      forensic: forensic
        ? [
            {
              date: forensic.date,
              sourceIp: "203.0.113.77",
              from: "rechnung@pixelstudio.example",
              subject: "Ihre Rechnung #4711",
              authFailure: "dmarc",
              messageId: forensic.id,
            },
          ]
        : [],
      lastReport: mails.find((m) => m.id === studioIds[0])?.date ?? null,
      messageIds: studioIds.slice(0, 50),
    });
  }

  const shopIds = idsFor("studio-shop.example");
  if (shopIds.length > 0) {
    const sources = [
      source({
        ip: "192.0.2.80",
        messages: scale(240, days),
        passed: scale(240, days),
        headerFrom: ["studio-shop.example"],
        envelopeFrom: ["studio-shop.example"],
        dkimDomains: ["studio-shop.example"],
        reporters: ["Yahoo"],
      }),
    ];
    domains.push({
      domain: "studio-shop.example",
      policy: { p: "reject", sp: null, pct: null, adkim: "s", aspf: "s" },
      ...totals(sources),
      quarantined: 0,
      rejected: 0,
      reporters: [{ org: "Yahoo", reports: scale(9, days), messages: scale(240, days) }],
      sources,
      daily: dailyOf(days, now, 8, 1_000, 0),
      tls: null,
      forensic: [],
      lastReport: mails.find((m) => m.id === shopIds[0])?.date ?? null,
      messageIds: shopIds.slice(0, 50),
    });
  }

  return { days, pending: 0, unreadable: 0, domains };
}
