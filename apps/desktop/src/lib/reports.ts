import type { DomainReport, ReportAccount, ReportResult, ReportSource } from "@/backend/types";

/** At least this many report mails in 30 days before UwUMail asks where they should go. */
export const PROMPT_MIN_RECENT = 3;
/** From this share of the inbox on, the question says the mailbox gets almost only reports. */
export const MOSTLY_REPORTS = 0.6;
/** Below this share of failed mail a domain needs a look, not action (forwarders, mailing lists). */
const MINOR_SHARE = 0.02;

/** Whether some mailbox collects its reports in the overview; undefined until known. */
export function reportsAvailable(accounts: ReportAccount[] | undefined): boolean | undefined {
  return accounts && accounts.some((a) => a.separate === true);
}

/** The mailbox to ask about its reports: not asked yet and getting some regularly. */
export function promptAccount(accounts: ReportAccount[] | undefined): ReportAccount | null {
  return accounts?.find((a) => a.separate === null && a.recent >= PROMPT_MIN_RECENT) ?? null;
}

export type Verdict = "good" | "minor" | "bad" | "empty";

export interface DomainSummary {
  verdict: Verdict;
  /** Share of DMARC-passed mail, 0..1; null without aggregate data. */
  rate: number | null;
  failed: number;
  failingSources: number;
  tlsFailed: number;
  forensic: number;
}

export const failedOf = (source: Pick<ReportSource, "messages" | "passed">) => source.messages - source.passed;

/** The verdict at a glance: all good, a few failures (minor) or enough to act on (bad). */
export function summarize(domain: DomainReport): DomainSummary {
  const failed = Math.max(0, domain.messages - domain.passed);
  const tlsFailed = domain.tls?.failed ?? 0;
  const tlsTotal = tlsFailed + (domain.tls?.successful ?? 0);
  const summary = {
    rate: domain.messages > 0 ? domain.passed / domain.messages : null,
    failed,
    failingSources: domain.sources.filter((s) => failedOf(s) > 0).length,
    tlsFailed,
    forensic: domain.forensic.length,
  };
  const verdict: Verdict =
    domain.messages === 0 && tlsTotal === 0 && domain.forensic.length === 0
      ? "empty"
      : (domain.messages > 0 && failed / domain.messages >= MINOR_SHARE) ||
          (tlsTotal > 0 && tlsFailed / tlsTotal >= MINOR_SHARE)
        ? "bad"
        : failed > 0 || tlsFailed > 0 || domain.forensic.length > 0
          ? "minor"
          : "good";
  return { ...summary, verdict };
}

const RANK: Record<Verdict, number> = { bad: 0, minor: 1, good: 2, empty: 3 };

/** The domains that need something first, then the busiest. */
export function sortDomains(domains: DomainReport[]): DomainReport[] {
  return domains
    .map((domain) => ({ domain, summary: summarize(domain) }))
    .sort(
      (a, b) =>
        RANK[a.summary.verdict] - RANK[b.summary.verdict] ||
        b.summary.failed - a.summary.failed ||
        b.domain.messages - a.domain.messages ||
        a.domain.domain.localeCompare(b.domain.domain),
    )
    .map(({ domain }) => domain);
}

/** Failing sources first (most failed mail first), then by mail; the core sorts too, this keeps it so. */
export function sortSources(sources: ReportSource[]): ReportSource[] {
  return [...sources].sort((a, b) => failedOf(b) - failedOf(a) || b.messages - a.messages);
}

/**
 * Whether two domains belong together under relaxed DMARC alignment.
 * shortcut: compares the last two labels instead of the Public Suffix List, so `a.co.uk` and
 * `b.co.uk` count as aligned; upgrade if the hints ever mislead on such domains.
 */
export function aligned(a: string, b: string): boolean {
  const base = (d: string) => d.toLowerCase().replace(/\.$/, "").split(".").slice(-2).join(".");
  return base(a) === base(b);
}

export type Reason =
  | { kind: "noDkim" }
  | { kind: "dkimForeign"; domain: string }
  | { kind: "dkimFail" }
  | { kind: "spfForeign"; domain: string }
  | { kind: "spfFail" };

/** Why a source fails DMARC, as far as the report tells; empty when it passes. */
export function reasonsFor(source: ReportSource): Reason[] {
  if (failedOf(source) <= 0) return [];
  const from = source.headerFrom;
  const fits = (domain: string) => from.length === 0 || from.some((f) => aligned(f, domain));
  const reasons: Reason[] = [];
  if (source.dkim !== "pass") {
    const [first] = source.dkimDomains;
    if (first === undefined) reasons.push({ kind: "noDkim" });
    else if (!source.dkimDomains.some(fits)) reasons.push({ kind: "dkimForeign", domain: first });
    else reasons.push({ kind: "dkimFail" });
  }
  if (source.spf !== "pass") {
    const [first] = source.envelopeFrom;
    if (first !== undefined && !source.envelopeFrom.some(fits)) reasons.push({ kind: "spfForeign", domain: first });
    else reasons.push({ kind: "spfFail" });
  }
  return reasons;
}

/** DMARC of a source: passed by all of its mail, none or some. */
export function dmarcOf(source: Pick<ReportSource, "messages" | "passed">): ReportResult {
  if (source.passed >= source.messages) return "pass";
  return source.passed === 0 ? "fail" : "mixed";
}
