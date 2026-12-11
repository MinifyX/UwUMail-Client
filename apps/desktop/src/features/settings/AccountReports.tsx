import { Toggle } from "@uwusuite/design";
import { useState } from "react";
import type { Account } from "@/backend/types";
import { useT } from "@/i18n";
import { useReportAccounts, useSetReportsSeparate } from "../reports/useReports";

/** Settings → Mailboxes: whether this mailbox's DMARC/TLS reports go to the report overview (this device only). */
export function AccountReports({ account }: { account: Account }) {
  const { t } = useT();
  const { data } = useReportAccounts();
  const setSeparate = useSetReportsSeparate();
  const [busy, setBusy] = useState(false);
  const entry = data?.find((each) => each.accountId === account.id);
  // Only mailboxes that get reports, or were asked already.
  if (!entry || (entry.separate === null && entry.recent === 0)) return null;
  return (
    <div className="basis-full border-t border-hairline pt-2.5">
      <Toggle
        checked={entry.separate === true}
        disabled={busy}
        onChange={async (on) => {
          setBusy(true);
          await setSeparate(account.id, on);
          setBusy(false);
        }}
        label={t("reports.setting.title")}
        description={t("reports.setting.description")}
      />
    </div>
  );
}
