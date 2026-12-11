import { useEffect } from "react";
import { backend } from "@/backend/backend";
import { useT } from "@/i18n";
import { digestDays, digestLines, nextDigest, type DigestLine } from "@/lib/reportDigest";
import { reportsAvailable } from "@/lib/reports";
import { useSettings } from "@/state/settings";
import { useReportAccounts } from "./useReports";

/** How often it looks whether the summary is due; the app may sleep through 8:00. */
const CHECK_EVERY = 15 * 60 * 1000;
/** The engine reads 25 reports per call: this many calls before summing up what was read. */
const MAX_CALLS = 8;

/**
 * Desktop: the report summary (Settings → `reportDigest`) as a local notification, daily or on
 * Monday mornings. Nothing goes to a server; another device keeps its own schedule.
 */
export function useReportDigest() {
  const { t, i18n } = useT();
  const mode = useSettings((s) => s.reportDigest);
  const available = reportsAvailable(useReportAccounts().data) === true;

  useEffect(() => {
    if (mode === "off" || !available) return;
    let busy = false;
    const percent = (rate: number) =>
      (Math.floor(rate * 1000) / 1000).toLocaleString(i18n.language, { style: "percent", maximumFractionDigits: 1 });
    const line = ({ domain, rate, failingSources, tlsFailed }: DigestLine) => {
      const parts = [
        rate === null ? null : t("reports.digest.passed", { rate: percent(rate) }),
        failingSources > 0 ? t("reports.verdict.sources", { count: failingSources }) : null,
        tlsFailed > 0 ? t("reports.verdict.tls", { count: tlsFailed }) : null,
      ].filter(Boolean);
      return `${domain}: ${parts.join(", ")}`;
    };
    const check = async () => {
      if (busy) return;
      busy = true;
      try {
        const { reportDigestAt, update } = useSettings.getState();
        const now = Date.now();
        // The first look only starts the count: no summary of reports from before it was set up.
        if (!reportDigestAt) return update({ reportDigestAt: now });
        if (now < nextDigest(mode, reportDigestAt)) return;
        let overview = await backend().reportOverview(digestDays(mode));
        for (let call = 1; overview.pending > 0 && call < MAX_CALLS; call++) {
          overview = await backend().reportOverview(digestDays(mode));
        }
        const lines = digestLines(overview);
        if (lines) {
          const shown = await backend().showReportDigest(t(`reports.digest.title.${mode}`), lines.map(line).join("\n"));
          // Quiet hours: again at the next look.
          if (!shown) return;
        }
        update({ reportDigestAt: now });
      } catch {
        // Offline or the engine is busy: the next look tries again.
      } finally {
        busy = false;
      }
    };
    void check();
    const timer = window.setInterval(() => void check(), CHECK_EVERY);
    return () => window.clearInterval(timer);
  }, [mode, available, t, i18n.language]);
}
