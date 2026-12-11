import type { ReportDigest } from "@/state/settings";
import type { ReportOverview } from "@/backend/types";
import { sortDomains, summarize } from "./reports";

/** The summary comes at this hour, local time: daily every morning, weekly on Monday morning. */
const HOUR = 8;

/** When the next summary is due after the one at `last` (ms): the next 8:00 (on a Monday for weekly). */
export function nextDigest(mode: Exclude<ReportDigest, "off">, last: number): number {
  const next = new Date(last);
  next.setHours(HOUR, 0, 0, 0);
  if (next.getTime() <= last) next.setDate(next.getDate() + 1);
  // getDay: 0 = Sunday, 1 = Monday.
  if (mode === "weekly") next.setDate(next.getDate() + ((8 - next.getDay()) % 7));
  return next.getTime();
}

/** How many days the summary looks back. */
export const digestDays = (mode: Exclude<ReportDigest, "off">) => (mode === "daily" ? 1 : 7);

export interface DigestLine {
  domain: string;
  /** DMARC-passed share, 0..1; null without aggregate data. */
  rate: number | null;
  failingSources: number;
  tlsFailed: number;
}

/** One line per domain that had reports, the ones needing a look first; null when none came. */
export function digestLines(overview: ReportOverview): DigestLine[] | null {
  const lines = sortDomains(overview.domains)
    .map((domain) => ({ domain, summary: summarize(domain) }))
    .filter(({ summary }) => summary.verdict !== "empty")
    .map(({ domain, summary }) => ({
      domain: domain.domain,
      rate: summary.rate,
      failingSources: summary.failingSources,
      tlsFailed: summary.tlsFailed,
    }));
  return lines.length > 0 ? lines : null;
}
