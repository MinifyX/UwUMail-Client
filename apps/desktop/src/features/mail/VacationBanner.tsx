import clsx from "clsx";
import { Icon, ICONS } from "@uwusuite/design";
import { useT } from "@/i18n";
import { useAccounts, useVacations } from "@/lib/queries";
import { activeVacations } from "@/lib/vacation";
import { useUi } from "@/state/ui";

/** Above the list while an out-of-office reply answers somewhere: opens where it's changed. */
export function VacationBanner({ className }: { className?: string }) {
  const { t, i18n } = useT();
  const { data: vacations } = useVacations();
  const { data: accounts = [] } = useAccounts();
  const active = activeVacations(vacations);
  if (active.length === 0) return null;
  const only = active.length === 1 ? active[0] : null;
  const mailbox = (id: string) => accounts.find((account) => account.id === id)?.email ?? "";
  const to = only?.vacation?.to;
  const detail = only
    ? to
      ? t("vacation.banner.until", {
          mailbox: mailbox(only.accountId),
          date: new Date(Date.parse(to) - 1).toLocaleDateString(i18n.language, { day: "numeric", month: "short" }),
        })
      : mailbox(only.accountId)
    : active.map((entry) => mailbox(entry.accountId)).join(", ");
  return (
    <button
      type="button"
      onClick={() => useUi.getState().openSettings("signaturesAway")}
      className={clsx(
        "flex min-h-11 w-full items-center gap-2.5 rounded-2xl border border-hairline bg-surface px-3 py-1.5 text-left",
        "hover:bg-accent-tint/50 focus-visible:shadow-focus focus-visible:outline-none",
        className,
      )}
    >
      <Icon icon={ICONS.vacation} size="sm" className="shrink-0 text-accent-ink" />
      <span className="min-w-0 flex-1 text-[13.5px] text-ink">
        <span className="font-bold">
          {only ? t("vacation.banner.one") : t("vacation.banner.other", { count: active.length })}
        </span>
        <span className="block truncate text-muted">{detail}</span>
      </span>
      <span className="shrink-0 text-[13px] font-bold text-accent-ink">{t("vacation.banner.open")}</span>
    </button>
  );
}
