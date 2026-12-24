import { Button, Field, Hint, Select, TextInput } from "@uwusuite/design";
import { useId, useState, type FormEvent } from "react";
import { CARRIERS, type ShipmentCarrier } from "@/backend/types";
import { Dialog } from "@/components/ui/Dialog";
import { useT } from "@/i18n";
import { accountLabel } from "@/lib/accountLabel";
import { useVisibleAccounts } from "@/lib/queries";
import { useShipmentActions } from "./useShipments";

/** What "Als Paket erkennen" knew when it found no number: the mailbox, the shop's name and the mail. */
export interface AddShipmentPrefill {
  accountId: string;
  title: string;
  messageId: string;
  carrier: ShipmentCarrier | null;
  /** The sender was taught on the way here: cancelling offers to take that back. */
  learnedSender: string | null;
}

/** "Sendung hinzufügen": a parcel by hand, from the parcels page or a mail whose number wasn't found. */
export function AddShipment({
  open,
  onClose,
  onCancel,
  prefill,
}: {
  open: boolean;
  onClose: () => void;
  /** Closed without adding (after `onClose`). */
  onCancel?: () => void;
  prefill?: AddShipmentPrefill;
}) {
  const { t } = useT();
  const actions = useShipmentActions();
  // Shared mailboxes keep no parcels of their own.
  const accounts = useVisibleAccounts().accounts.filter((account) => !account.parentId);
  const [chosen, setChosen] = useState<string | null>(null);
  const accountId = prefill?.accountId ?? (chosen && accounts.some((a) => a.id === chosen) ? chosen : accounts[0]?.id);
  const [carrier, setCarrier] = useState<ShipmentCarrier>(prefill?.carrier ?? "dhl");
  const [number, setNumber] = useState("");
  const [title, setTitle] = useState(prefill?.title ?? "");
  const [busy, setBusy] = useState(false);
  const [missing, setMissing] = useState(false);
  const formId = useId();
  const close = () => {
    setNumber("");
    setTitle("");
    setMissing(false);
    onClose();
  };
  const cancel = () => {
    close();
    onCancel?.();
  };
  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (!number.trim()) {
      setMissing(true);
      return;
    }
    if (!accountId) return;
    setBusy(true);
    if (await actions.add({ accountId, carrier, number, title, messageId: prefill?.messageId })) close();
    setBusy(false);
  };
  return (
    <Dialog
      open={open}
      onClose={cancel}
      title={t("shipments.add")}
      width="sm"
      footer={
        <>
          <Button variant="ghost" onClick={cancel}>
            {t("common.cancel")}
          </Button>
          <Button variant="primary" type="submit" form={formId} busy={busy}>
            {t("shipments.addButton")}
          </Button>
        </>
      }
    >
      <form
        id={formId}
        className="flex flex-col gap-4 px-6 pt-1 pb-5"
        onSubmit={(event) => void submit(event)}
        noValidate
      >
        {prefill && <Hint tone="info">{t("shipments.recognize.noNumber")}</Hint>}
        {!prefill && accounts.length > 1 && (
          <Field label={t("shipments.account")}>
            {(id) => (
              <Select id={id} value={accountId} onChange={(event) => setChosen(event.target.value)}>
                {accounts.map((account) => (
                  <option key={account.id} value={account.id}>
                    {accountLabel(account)}
                  </option>
                ))}
              </Select>
            )}
          </Field>
        )}
        <Field label={t("shipments.carrierLabel")}>
          {(id) => (
            <Select id={id} value={carrier} onChange={(event) => setCarrier(event.target.value as ShipmentCarrier)}>
              {CARRIERS.map((value) => (
                <option key={value} value={value}>
                  {t(`shipments.carrier.${value}`)}
                </option>
              ))}
            </Select>
          )}
        </Field>
        <Field label={t("shipments.number")} error={missing ? t("shipments.numberMissing") : undefined}>
          {(id, describedBy) => (
            <TextInput
              id={id}
              aria-describedby={describedBy}
              aria-invalid={missing || undefined}
              required
              autoFocus={prefill !== undefined}
              value={number}
              maxLength={64}
              autoComplete="off"
              spellCheck={false}
              onChange={(event) => {
                setNumber(event.target.value);
                setMissing(false);
              }}
            />
          )}
        </Field>
        <Field label={t("shipments.nameOptional")}>
          {(id) => (
            <TextInput id={id} value={title} maxLength={200} onChange={(event) => setTitle(event.target.value)} />
          )}
        </Field>
      </form>
    </Dialog>
  );
}
