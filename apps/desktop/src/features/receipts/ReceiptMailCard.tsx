import { ReceiptCard } from "@uwusuite/design";
import { useId } from "react";
import { useT } from "@/i18n";
import { canRemember, invoiceOf, receiptData } from "@/lib/receipts";
import { toast } from "@/state/toasts";
import { showShipment } from "../shipments/useShipments";
import { saveDocument, useMailReceipt, useReceiptActions, useReceiptLabels, useReceiptsAvailable } from "./useReceipts";

/** The receipt above a payment or invoice mail: amount, payee, business or not, its parcel and PDF. */
export function ReceiptMailCard({ emailId }: { emailId: string }) {
  const { t, i18n } = useT();
  const labels = useReceiptLabels();
  const available = useReceiptsAvailable() ?? false;
  const { data: receipt } = useMailReceipt(emailId);
  const actions = useReceiptActions();
  const hintId = useId();
  // A disabled query keeps its last answer: switched off elsewhere, the card goes anyway.
  if (!available || !receipt || receipt.trashedAt) return null;
  const pdf = invoiceOf(receipt);
  const shipmentId = receipt.shipmentId;
  return (
    <div className="flex flex-col gap-1.5">
      <ReceiptCard
        receipt={receiptData(receipt)}
        locale={i18n.language}
        labels={labels}
        onBusinessChange={(business) => void actions.setBusiness(receipt, business)}
        onCopy={(id) => {
          void navigator.clipboard?.writeText(id).then(() => toast(t("receipts.copied"), "success"));
        }}
        onShowShipment={shipmentId ? () => showShipment({ accountId: receipt.accountId, id: shipmentId }) : undefined}
        onOpenInvoice={pdf ? () => void saveDocument(receipt, pdf) : undefined}
      />
      {canRemember(receipt) && (
        <label className="flex items-start gap-2 px-1 text-meta">
          <input
            type="checkbox"
            className="mt-0.5 size-4 shrink-0"
            checked={receipt.merchantRemembered}
            aria-describedby={hintId}
            onChange={(event) => void actions.remember(receipt, event.target.checked)}
          />
          <span>
            {t("receipts.remember")}{" "}
            <span id={hintId} className="text-muted">
              {t("receipts.rememberHint", { payee: receipt.payee })}
            </span>
          </span>
        </label>
      )}
    </div>
  );
}
