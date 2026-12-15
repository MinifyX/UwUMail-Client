import clsx from "clsx";
import { Icon, ICONS } from "@uwusuite/design";
import { useT } from "@/i18n";
import { useUi } from "@/state/ui";
import { useApprovals } from "./useApprovals";

/** Above the list while an AI assistant waits for a yes: opens the approvals. */
export function ApprovalsBanner({ className }: { className?: string }) {
  const { t } = useT();
  const { waiting } = useApprovals();
  const openApprovals = useUi((s) => s.openApprovals);
  if (waiting.length === 0) return null;
  const only = waiting.length === 1 ? waiting[0] : null;
  return (
    <button
      type="button"
      data-approvals-banner
      onClick={() => openApprovals(only ? { accountId: only.accountId, approvalId: only.id } : null)}
      className={clsx(
        "flex min-h-11 w-full items-center gap-2.5 rounded-2xl border border-warning/60 bg-surface px-3 py-1.5 text-left",
        "hover:bg-accent-tint/50 focus-visible:shadow-focus focus-visible:outline-none",
        className,
      )}
    >
      <Icon icon={ICONS.ai} size="sm" className="shrink-0 text-warning" />
      <span className="min-w-0 flex-1 text-[13.5px] text-ink">
        <span className="font-bold">{t("approvals.banner.title", { count: waiting.length })}</span>
        <span className="block truncate text-muted">{only ? only.summary : t("approvals.banner.many")}</span>
      </span>
      <span className="shrink-0 text-[13px] font-bold text-accent-ink">{t("approvals.banner.open")}</span>
    </button>
  );
}
