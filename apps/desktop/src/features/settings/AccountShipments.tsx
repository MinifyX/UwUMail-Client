import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { Button, IconButton, ICONS, Toggle } from "@uwusuite/design";
import { backend } from "@/backend/backend";
import type { Account } from "@/backend/types";
import { Dialog } from "@/components/ui/Dialog";
import { useT } from "@/i18n";
import { queryKeys } from "@/lib/queries";
import { toast } from "@/state/toasts";
import { useShipmentAccounts } from "../shipments/useShipments";

/** Settings → Mailboxes, per mailbox whose UwUMail server offers parcels: switching them on or off, and the ignored senders. */
export function AccountShipments({ account }: { account: Account }) {
  const { t } = useT();
  const client = useQueryClient();
  const { data } = useShipmentAccounts();
  const [busy, setBusy] = useState(false);
  const [asking, setAsking] = useState(false);
  const entry = data?.find((each) => each.accountId === account.id);
  if (!entry?.switchable) return null;

  const change = async (on: boolean) => {
    setAsking(false);
    setBusy(true);
    try {
      const saved = await backend().saveUserSettings(account.id, { shipments: on ? "on" : "off" });
      if (!saved.ok) throw new Error(saved.type);
    } catch (error) {
      toast(t("accountShipments.failed", { reason: error instanceof Error ? error.message : String(error) }), "error");
    } finally {
      setBusy(false);
      void client.invalidateQueries({ queryKey: queryKeys.shipments });
    }
  };

  return (
    <div className="basis-full border-t border-hairline pt-2.5">
      <Toggle
        checked={entry.on}
        disabled={busy}
        // The server deletes the parcels it found when they go off, so that asks first.
        onChange={(on) => (on ? void change(true) : setAsking(true))}
        label={t("accountShipments.title")}
        description={t("accountShipments.description")}
      />
      <Dialog
        open={asking}
        onClose={() => setAsking(false)}
        title={t("accountShipments.offTitle")}
        tone="warning"
        width="sm"
        footer={
          <>
            <Button variant="ghost" autoFocus onClick={() => setAsking(false)}>
              {t("common.cancel")}
            </Button>
            <Button variant="danger" onClick={() => void change(false)}>
              {t("accountShipments.offAction")}
            </Button>
          </>
        }
      >
        <p className="px-6 pt-1 pb-5 text-[13px] text-muted">
          {t("accountShipments.offConfirm", { email: account.email })}
        </p>
      </Dialog>
      {entry.on && <ArchiveSwitch account={account} />}
      {entry.on && <SenderList account={account} kind="ignored" />}
      {entry.on && entry.recognize && <SenderList account={account} kind="learned" />}
    </div>
  );
}

/** Tracking mail is kept in Archive/Pakete once its parcel is gone, unless switched off (then the Trash). Server default on. */
function ArchiveSwitch({ account }: { account: Account }) {
  const { t } = useT();
  const client = useQueryClient();
  const key = ["shipmentArchive", account.id];
  const { data: on = true } = useQuery({
    queryKey: key,
    queryFn: async () => (await backend().loadUserSettings(account.id)).values.shipmentArchive !== "off",
    retry: false,
  });

  const change = async (next: boolean) => {
    try {
      const saved = await backend().saveUserSettings(account.id, { shipmentArchive: next ? "on" : "off" });
      if (!saved.ok) throw new Error(saved.type);
    } catch (error) {
      toast(t("accountShipments.failed", { reason: error instanceof Error ? error.message : String(error) }), "error");
    } finally {
      void client.invalidateQueries({ queryKey: key });
    }
  };

  return (
    <div className="mt-2.5">
      <Toggle
        checked={on}
        onChange={(next) => void change(next)}
        label={t("accountShipments.archiveTitle")}
        description={t("accountShipments.archiveDescription")}
      />
    </div>
  );
}

/**
 * Senders whose mail no longer makes a card ("Not a parcel"; servers before 0.40.0 have none), or
 * whose mail always counts as parcel mail ("Als Paket erkennen"). Nothing shows while empty.
 */
function SenderList({ account, kind }: { account: Account; kind: "ignored" | "learned" }) {
  const { t } = useT();
  const client = useQueryClient();
  const key = kind === "ignored" ? ["shipmentIgnored", account.id] : ["shipmentLearned", account.id];
  const load = (remove?: string[]) =>
    kind === "ignored" ? backend().shipmentIgnored(account.id, remove) : backend().shipmentLearned(account.id, remove);
  const { data = [] } = useQuery({ queryKey: key, queryFn: () => load(), retry: false });
  if (data.length === 0) return null;

  const remove = async (id: string, sender: string) => {
    try {
      client.setQueryData(key, await load([id]));
      toast(t(`accountShipments.${kind}Removed`, { sender }), "success");
    } catch (error) {
      toast(t("accountShipments.failed", { reason: error instanceof Error ? error.message : String(error) }), "error");
    }
  };

  return (
    <div className="mt-2.5 basis-full">
      <p className="text-[13.5px] font-semibold">{t(`accountShipments.${kind}Title`)}</p>
      <p className="text-[12px] text-muted">{t(`accountShipments.${kind}Hint`)}</p>
      <ul className="mt-1.5 flex max-h-56 flex-col overflow-y-auto rounded-2xl border border-hairline p-1">
        {data.map((row) => (
          <li key={row.id} className="flex items-center gap-3 rounded-xl py-1 pr-1 pl-3 hover:bg-elevated">
            <span className="selectable min-w-0 flex-1 truncate text-[13.5px]">{row.sender}</span>
            <IconButton
              icon={ICONS.close}
              size="sm"
              label={t(`accountShipments.${kind}Remove`, { sender: row.sender })}
              onClick={() => void remove(row.id, row.sender)}
            />
          </li>
        ))}
      </ul>
    </div>
  );
}
