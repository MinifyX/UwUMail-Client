import { Button, ReceiptDeleteDialog, ReceiptRow } from "@uwusuite/design";
import { useState } from "react";
import type { Receipt } from "@/backend/types";
import { Dialog } from "@/components/ui/Dialog";
import { useT } from "@/i18n";
import { receiptData } from "@/lib/receipts";
import { deleteKind, useReceiptAccount, useReceiptActions, useReceiptLabels } from "./useReceipts";

/**
 * Asks before deleting: a business receipt twice (GoBD warning, then a box to tick; it goes to the
 * trash), any other once (it is gone at once).
 */
export function DeleteReceipt({ receipt, onClose }: { receipt: Receipt; onClose: () => void }) {
  const { t, i18n } = useT();
  const labels = useReceiptLabels();
  const actions = useReceiptActions();
  const support = useReceiptAccount(receipt.accountId);
  const [busy, setBusy] = useState(false);
  const confirm = async () => {
    setBusy(true);
    await actions.remove(receipt);
    setBusy(false);
    onClose();
  };
  const row = <ReceiptRow receipt={receiptData(receipt)} locale={i18n.language} labels={labels} showPayee />;

  if (deleteKind(receipt) === "business") {
    return (
      <ReceiptDeleteDialog
        open
        onClose={onClose}
        onConfirm={() => void confirm()}
        graceDays={support?.graceDays}
        receipt={row}
        busy={busy}
        labels={labels}
      />
    );
  }
  return (
    <Dialog
      open
      onClose={onClose}
      title={t("receipts.deleteTitle")}
      width="sm"
      tone="warning"
      footer={
        <>
          <Button data-autofocus onClick={onClose}>
            {t("common.cancel")}
          </Button>
          <Button variant="danger" busy={busy} onClick={() => void confirm()}>
            {t("receipts.delete")}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-3 px-6 pt-1 pb-5">
        {row}
        <p className="text-reading">{t("receipts.deleteBody", { payee: receipt.payee })}</p>
      </div>
    </Dialog>
  );
}
