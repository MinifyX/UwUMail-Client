import { useQuery, useQueryClient } from "@tanstack/react-query";
import { formatDay, RECEIPT_LABELS_DE, type ReceiptLabels } from "@uwusuite/design";
import { backend, BackendError } from "@/backend/backend";
import type { Receipt, ReceiptAccount, ReceiptDocument, ReceiptFilter } from "@/backend/types";
import { i18n, translate, useT } from "@/i18n";
import { queryKeys } from "@/lib/queries";
import { toast } from "@/state/toasts";

/** The mailboxes whose UwUMail server keeps receipts; they come and go with the parcel switch. */
export function useReceiptAccounts() {
  return useQuery({ queryKey: queryKeys.receiptAccounts, queryFn: () => backend().receiptAccounts() });
}

/** Whether any mailbox has receipts; undefined until known. While false, nothing about them shows. */
export function useReceiptsAvailable(): boolean | undefined {
  const { data } = useReceiptAccounts();
  return data && data.length > 0;
}

/** How the server of `accountId` keeps them (trash days, years, formats). */
export function useReceiptAccount(accountId: string | undefined): ReceiptAccount | undefined {
  const { data } = useReceiptAccounts();
  return data?.find((account) => account.accountId === accountId) ?? data?.[0];
}

export function useReceipts(filter: ReceiptFilter) {
  const accounts = useReceiptAccounts();
  const query = useQuery({
    queryKey: [...queryKeys.receipts, filter],
    queryFn: () => backend().receipts(filter),
    enabled: !!accounts.data?.length,
  });
  // Until the mailboxes are known the list is loading, and when asking them failed it failed: never "no receipts".
  return {
    ...query,
    isLoading: query.isLoading || accounts.isPending,
    isError: query.isError || accounts.isError,
    refetch: () => (accounts.isError ? accounts.refetch() : query.refetch()),
  };
}

/** The receipt of one mail (this device's message id), for the card above it; null when it makes none. */
export function useMailReceipt(emailId: string) {
  const { data, ...rest } = useReceipts({ emailId });
  return { ...rest, data: data?.receipts[0] ?? null };
}

/** What went wrong, in the reader's language. */
export function receiptErrorText(error: unknown): string {
  const code = error instanceof BackendError ? error.code : "internal";
  if (code === "forbidden") return translate("receipts.error.forbidden");
  if (code === "not_found") return translate("receipts.error.notFound");
  if (code === "connection_failed") return translate("shipments.error.connection");
  return translate("shipments.error.generic");
}

/** How deleting asks: a business receipt with the two-step GoBD dialog, any other with one question. */
export const deleteKind = (receipt: Receipt): "business" | "plain" => (receipt.business ? "business" : "plain");

/** Saves a receipt's PDF where the person picks (the native dialog). */
export async function saveDocument(receipt: Receipt, document: ReceiptDocument) {
  try {
    await backend().saveReceiptDocument(receipt.accountId, document);
  } catch (error) {
    toast(receiptErrorText(error), "error");
  }
}

/** Marking, remembering, restoring and deleting, with the toasts and the refresh after each. */
export function useReceiptActions() {
  const client = useQueryClient();
  const refresh = async () => {
    await client.invalidateQueries({ queryKey: queryKeys.receipts });
    // The parcels show their receipts in short.
    await client.invalidateQueries({ queryKey: queryKeys.shipments });
  };
  const run = async (work: () => Promise<unknown>): Promise<boolean> => {
    try {
      await work();
      await refresh();
      return true;
    } catch (error) {
      toast(receiptErrorText(error), "error");
      return false;
    }
  };
  const restoreQuietly = (receipt: Receipt) =>
    run(() => backend().updateReceipt(receipt.accountId, receipt.id, { restore: true }));
  return {
    setBusiness: (receipt: Receipt, business: boolean) =>
      run(() => backend().updateReceipt(receipt.accountId, receipt.id, { business })),
    remember: async (receipt: Receipt, on: boolean) => {
      if (!(await run(() => backend().updateReceipt(receipt.accountId, receipt.id, { merchantRemembered: on }))))
        return;
      toast(
        translate(on ? "receipts.toast.remembered" : "receipts.toast.forgotten", { payee: receipt.payee }),
        "success",
      );
    },
    restore: async (receipt: Receipt) => {
      if (await restoreQuietly(receipt)) toast(translate("receipts.toast.restored"), "success");
    },
    /** Deletes it; a business receipt goes to the trash and the toast says until when. */
    remove: async (receipt: Receipt): Promise<boolean> => {
      let until: string | null = null;
      const done = await run(async () => {
        until = await backend().deleteReceipt(receipt.accountId, receipt.id);
      });
      if (!done) return false;
      toast(
        until
          ? translate("receipts.toast.trashed", { date: formatDay(until, i18n.language) })
          : translate("receipts.toast.deleted"),
        "success",
        undefined,
        until ? { action: { label: translate("shipments.undo"), run: () => void restoreQuietly(receipt) } } : undefined,
      );
      return true;
    },
  };
}

/** The design components' words in the reader's language. */
export function useReceiptLabels(): ReceiptLabels {
  const { t } = useT();
  return Object.fromEntries(
    Object.keys(RECEIPT_LABELS_DE).map((key) => [key, t(`receipts.labels.${key}`)]),
  ) as unknown as ReceiptLabels;
}
