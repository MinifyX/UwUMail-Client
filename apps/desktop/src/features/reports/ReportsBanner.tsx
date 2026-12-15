import clsx from "clsx";
import { Button, Icon, ICONS } from "@uwusuite/design";
import { useState } from "react";
import { useT } from "@/i18n";
import { accountLabel } from "@/lib/accountLabel";
import { useAccounts } from "@/lib/queries";
import { MOSTLY_REPORTS, promptAccount } from "@/lib/reports";
import { useUi } from "@/state/ui";
import { useReportAccounts, useSetReportsSeparate } from "./useReports";

/**
 * Above the list: while the reports are shown in it, a line to hide them again; otherwise, once
 * per mailbox that gets DMARC/TLS reports regularly, the question whether they go to the overview.
 */
export function ReportsBanner({ className }: { className?: string }) {
  const { t } = useT();
  const showReports = useUi((s) => s.showReports);
  const setShowReports = useUi((s) => s.setShowReports);
  const { data: reportAccounts } = useReportAccounts();
  const { data: accounts = [] } = useAccounts();
  const setSeparate = useSetReportsSeparate();
  const [busy, setBusy] = useState(false);

  if (showReports) {
    return (
      <p
        className={clsx(
          "flex min-h-9 items-center gap-2 rounded-2xl bg-canvas px-3 py-1 text-meta text-muted",
          className,
        )}
      >
        <Icon icon={ICONS.securityCheck} size="sm" className="shrink-0" />
        <span className="min-w-0 flex-1">{t("reports.shown")}</span>
        <button
          type="button"
          onClick={() => setShowReports(false)}
          className="min-h-8 shrink-0 rounded-lg px-1.5 font-semibold text-accent-ink hover:underline focus-visible:shadow-focus focus-visible:outline-none"
        >
          {t("reports.hide")}
        </button>
      </p>
    );
  }

  const ask = promptAccount(reportAccounts);
  const account = ask && accounts.find((a) => a.id === ask.accountId);
  if (!ask || !account) return null;
  const answer = async (separate: boolean) => {
    setBusy(true);
    await setSeparate(ask.accountId, separate);
    setBusy(false);
  };
  const name = accountLabel(account);

  return (
    <section
      aria-label={t("reports.prompt.label")}
      className={clsx("flex flex-col gap-2 rounded-2xl border border-hairline bg-surface p-3", className)}
    >
      <p className="flex gap-2.5 text-[13.5px] text-ink">
        <Icon icon={ICONS.securityCheck} size="sm" className="mt-0.5 shrink-0 text-accent-ink" />
        <span className="min-w-0 break-words">
          {t(ask.share >= MOSTLY_REPORTS ? "reports.prompt.mostly" : "reports.prompt.text", {
            name,
            count: ask.recent,
          })}
        </span>
      </p>
      <div className="flex flex-wrap justify-end gap-2">
        <Button size="sm" variant="ghost" disabled={busy} onClick={() => void answer(false)}>
          {t("reports.prompt.keep")}
        </Button>
        <Button size="sm" disabled={busy} onClick={() => void answer(true)}>
          {t("reports.prompt.collect")}
        </Button>
      </div>
    </section>
  );
}
