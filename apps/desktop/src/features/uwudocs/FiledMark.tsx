import { Icon, ICONS } from "@uwusuite/design";
import type { Message } from "@/backend/types";
import { useT } from "@/i18n";
import { useFilingService, useUwudocsFiled } from "./useUwudocs";

/** "Filed in Papra" above a mail whose document service has it. */
export function FiledMark({ message }: { message: Message }) {
  const { t } = useT();
  const service = useFilingService(message.accountId);
  const { data: filed } = useUwudocsFiled(service ? message.id : undefined);
  if (!service || !filed?.mail) return null;
  return (
    <p className="inline-flex items-center gap-1.5 self-start text-[12.5px] font-semibold text-muted">
      <Icon icon={ICONS.done} size="sm" />
      {t("uwudocs.filed", { service })}
    </p>
  );
}
