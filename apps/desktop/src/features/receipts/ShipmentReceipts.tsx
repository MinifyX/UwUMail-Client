import { ReceiptRow } from "@uwusuite/design";
import { useId } from "react";
import type { ShipmentReceipt } from "@/backend/types";
import { useT } from "@/i18n";
import { receiptData } from "@/lib/receipts";
import { useReceiptLabels } from "./useReceipts";

/** A parcel's payments, invoices and refunds, one line each. */
export function ShipmentReceipts({ receipts = [] }: { receipts?: ShipmentReceipt[] }) {
  const { t, i18n } = useT();
  const labels = useReceiptLabels();
  const id = useId();
  if (receipts.length === 0) return null;
  return (
    <div className="flex flex-col gap-0.5 text-meta">
      <p id={id} className="font-semibold text-muted">
        {t("receipts.shipmentList")}
      </p>
      <ul aria-labelledby={id} className="flex flex-col">
        {receipts.map((receipt) => (
          <li key={receipt.id}>
            <ReceiptRow receipt={receiptData(receipt)} locale={i18n.language} labels={labels} />
          </li>
        ))}
      </ul>
    </div>
  );
}
