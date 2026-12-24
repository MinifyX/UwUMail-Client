import { Button, Toggle } from "@uwusuite/design";
import { useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { create } from "zustand";
import { backend } from "@/backend/backend";
import { CARRIERS, type Message } from "@/backend/types";
import { Dialog } from "@/components/ui/Dialog";
import { translate, useT } from "@/i18n";
import { displayName } from "@/lib/format";
import { queryKeys } from "@/lib/queries";
import { toast } from "@/state/toasts";
import { AddShipment, type AddShipmentPrefill } from "./AddShipment";
import { shipmentErrorText, useShipmentAccounts } from "./useShipments";

interface RecognizeState {
  /** The mail the question is about. */
  asking: Message | null;
  /** No number was found: "Sendung hinzufügen", filled in from the mail. */
  adding: AddShipmentPrefill | null;
  /** Whether "also future mail from this sender" starts on: off for mail in Junk. */
  learn: boolean;
  ask: (message: Message, learn?: boolean) => void;
  setLearn: (learn: boolean) => void;
  close: () => void;
}

export const useRecognize = create<RecognizeState>()((set) => ({
  asking: null,
  adding: null,
  learn: true,
  ask: (message, learn = true) => set({ asking: message, learn }),
  setLearn: (learn) => set({ learn }),
  close: () => set({ asking: null, adding: null }),
}));

/** "Als Paket erkennen" is offered: the mailbox's UwUMail server has parcels on and can do it. */
export function useCanRecognize(message: Message | undefined): boolean {
  const { data = [] } = useShipmentAccounts();
  if (!message || message.flags.draft) return false;
  const entry = data.find((each) => each.accountId === message.accountId);
  return entry?.on === true && entry.recognize === true;
}

/** Runs it; the toast takes it back. Returns whether a parcel came out (else the form opens). */
export async function recognizeParcel(message: Message, learnSender: boolean): Promise<boolean> {
  const { accountId, id } = message;
  const found = await backend().recognizeShipment(accountId, id, learnSender);
  if (!found.shipment) {
    const carrier = CARRIERS.find((each) => each === found.suggestion?.carrier) ?? null;
    const title = found.suggestion?.merchant ?? displayName(message.from);
    useRecognize.setState({
      asking: null,
      adding: { accountId, messageId: id, title, carrier, learnedSender: found.learnedSender },
    });
    return false;
  }
  const forgetSender = found.learnedSender !== null;
  useRecognize.setState({ asking: null });
  const name = found.shipment.title ?? found.shipment.merchant ?? displayName(message.from);
  toast(
    translate(found.created ? "shipments.recognize.created" : "shipments.recognize.joined", { name }),
    "success",
    undefined,
    {
      duration: 8000,
      action: {
        label: translate("shipments.undo"),
        run: () =>
          void backend()
            .undoRecognizeShipment(accountId, id, forgetSender)
            .then(() => toast(translate("shipments.recognize.undone"), "info"))
            .catch((error: unknown) => toast(shipmentErrorText(error), "error")),
      },
    },
  );
  return true;
}

/** "Sendung hinzufügen" was cancelled after the sender was taught: the toast takes that back. */
export function offerForget(prefill: AddShipmentPrefill) {
  const sender = prefill.learnedSender;
  if (!sender) return;
  toast(translate("shipments.recognize.learned", { sender }), "info", undefined, {
    duration: 8000,
    action: {
      label: translate("shipments.undo"),
      run: () =>
        void backend()
          .undoRecognizeShipment(prefill.accountId, prefill.messageId, true)
          .then(() => toast(translate("shipments.recognize.forgotten"), "info"))
          .catch((error: unknown) => toast(shipmentErrorText(error), "error")),
    },
  });
}

/** The question before it runs, and the form when no number was found. Mounted once per window. */
export function RecognizeParcelDialogs() {
  const { t } = useT();
  const client = useQueryClient();
  const { asking, adding, close, learn, setLearn } = useRecognize();
  const [busy, setBusy] = useState(false);

  const run = async (message: Message) => {
    setBusy(true);
    try {
      await recognizeParcel(message, learn);
      void client.invalidateQueries({ queryKey: queryKeys.shipments });
    } catch (error) {
      toast(shipmentErrorText(error), "error");
    } finally {
      setBusy(false);
    }
  };

  return (
    <>
      <Dialog
        open={asking !== null}
        onClose={close}
        title={t("shipments.recognize.title")}
        width="sm"
        footer={
          <>
            <Button variant="ghost" onClick={close}>
              {t("common.cancel")}
            </Button>
            <Button variant="primary" busy={busy} onClick={() => asking && void run(asking)}>
              {t("shipments.recognize.button")}
            </Button>
          </>
        }
      >
        {asking && (
          <div className="flex flex-col gap-4 px-6 pt-1 pb-5">
            <p className="text-[13.5px] text-muted">{t("shipments.recognize.body")}</p>
            <Toggle
              checked={learn}
              onChange={setLearn}
              label={t("shipments.recognize.learn")}
              description={t("shipments.recognize.learnHint", { sender: asking.from.email })}
            />
          </div>
        )}
      </Dialog>
      {adding && (
        <AddShipment
          key={adding.messageId}
          open
          onClose={close}
          onCancel={() => offerForget(adding)}
          prefill={adding}
        />
      )}
    </>
  );
}
