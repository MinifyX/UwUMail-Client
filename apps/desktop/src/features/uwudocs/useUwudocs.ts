import { useQuery, useQueryClient } from "@tanstack/react-query";
import { backend, BackendError } from "@/backend/backend";
import type { Receipt, UwuDocsDocument, UwuDocsMailPart } from "@/backend/types";
import { translate } from "@/i18n";
import { queryKeys } from "@/lib/queries";
import { toast } from "@/state/toasts";
import { useServerAccountFeatures } from "../masked/useMasked";

/** Whether the mailbox's server can file in UwUDocs at all. */
export function useUwudocsOffered(accountId: string): boolean {
  const { data = [] } = useServerAccountFeatures();
  return data.some((entry) => entry.accountId === accountId && entry.uwudocs);
}

/** The mailbox's link with UwUDocs; only asked where its server offers it. */
export function useUwudocsStatus(accountId: string) {
  const offered = useUwudocsOffered(accountId);
  return useQuery({
    queryKey: queryKeys.uwudocs(accountId),
    queryFn: () => backend().uwudocsStatus(accountId),
    enabled: offered,
    retry: false,
  });
}

/** Whether "In UwUDocs ablegen" shows for the mailbox's mail. */
export function useUwudocsConnected(accountId: string): boolean {
  return useUwudocsStatus(accountId).data?.connected === true;
}

const reason = (error: unknown) => (error instanceof Error ? error.message : String(error));

/** One thing to file: a mail, or one attachment of it (the app's id, or the server's `blobId`). */
type FilePart = { messageId: string; attachmentId?: string; blobId?: string };

const alreadyFiled = (result?: PromiseSettledResult<void>) =>
  result?.status === "rejected" && result.reason instanceof BackendError && result.reason.code === "already_filed";

/**
 * Files the parts and says how it went, in one toast. What is there already is offered once more
 * ("Trotzdem erneut ablegen"). True when anything was filed.
 */
async function fileParts(parts: FilePart[], onFiled?: () => void): Promise<boolean> {
  const send = (list: FilePart[], again: boolean) =>
    Promise.allSettled(
      list.map(async (p) => {
        await backend().sendToUwudocs(p.messageId, p.attachmentId, { blobId: p.blobId, again });
        onFiled?.();
      }),
    );
  const results = await send(parts, false);
  const failed = results.find((r): r is PromiseRejectedResult => r.status === "rejected" && !alreadyFiled(r));
  const there = parts.filter((_, i) => alreadyFiled(results[i]));
  if (failed) {
    toast(translate("uwudocs.sendFailed", { reason: reason(failed.reason) }), "error");
  } else if (there.length > 0) {
    toast(translate("uwudocs.alreadyFiled"), "info", undefined, {
      duration: 8000,
      action: {
        label: translate("uwudocs.fileAgain"),
        run: () =>
          void send(there, true).then((again) => {
            const failedAgain = again.find((r): r is PromiseRejectedResult => r.status === "rejected");
            if (failedAgain) toast(translate("uwudocs.sendFailed", { reason: reason(failedAgain.reason) }), "error");
            else toast(translate("uwudocs.sent"), "success");
          }),
      },
    });
  } else {
    toast(translate("uwudocs.sent"), "success");
  }
  return results.some((r) => r.status === "fulfilled");
}

/** Files the mail, or one attachment of it, and says how it went. True when filed. */
export function sendToUwudocs(
  messageId: string,
  attachmentId?: string,
  options: { blobId?: string; onFiled?: () => void } = {},
): Promise<boolean> {
  return fileParts([{ messageId, attachmentId, blobId: options.blobId }], options.onFiled);
}

/** Whether a mail part (one the server filed, or a document's source) belongs to the receipt. */
export const partOfReceipt = (receipt: Receipt, part: UwuDocsMailPart) =>
  (part.emailId !== null && receipt.emailIds.includes(part.emailId)) ||
  (part.blobId !== null && receipt.documents.some((d) => d.blobId === part.blobId));

/** What filing a receipt sends, like the server on its own: its PDFs, or the whole mail without. */
function receiptParts(receipt: Receipt): { messageId: string; blobId?: string }[] {
  const pdfs = receipt.documents.filter((d) => d.type === "application/pdf" && d.emailId !== null);
  if (pdfs.length > 0) return pdfs.map((d) => ({ messageId: d.emailId!, blobId: d.blobId }));
  const mail = receipt.emailIds.at(-1);
  return mail ? [{ messageId: mail }] : [];
}

/** Files one receipt, with one toast for all its parts (and "again" where it is there already). */
export async function fileReceipt(receipt: Receipt, onFiled: () => void): Promise<boolean> {
  const parts = receiptParts(receipt);
  if (parts.length === 0) {
    toast(translate("uwudocs.noMail"), "error");
    return false;
  }
  return fileParts(parts, onFiled);
}

/** Files several receipts, one after the other, skipping what is there already; one toast at the end. */
export async function fileReceipts(receipts: Receipt[]): Promise<void> {
  let filed = 0;
  let failed = 0;
  let last = "";
  for (const part of receipts.flatMap(receiptParts)) {
    try {
      await backend().sendToUwudocs(part.messageId, undefined, { blobId: part.blobId });
      filed += 1;
    } catch (error) {
      if (error instanceof BackendError && error.code === "already_filed") continue;
      failed += 1;
      last = reason(error);
    }
  }
  if (failed > 0) toast(translate("uwudocs.batchFailed", { count: failed, filed, reason: last }), "error");
  else toast(translate("uwudocs.batchFiled", { count: filed }), "success");
}

/** Every mailbox linked with UwUDocs, with its documents once this device is logged in there. */
export function useUwudocsLibraries(enabled = true) {
  return useQuery({ queryKey: queryKeys.uwudocsLibraries, queryFn: () => backend().uwudocsLibraries(), enabled });
}

/** Login, logout, deleting and sorting UwUDocs documents, with the toasts and the refresh after each. */
export function useUwudocsActions() {
  const client = useQueryClient();
  const refresh = () => client.invalidateQueries({ queryKey: queryKeys.uwudocsLibraries });
  const run = async (work: () => Promise<unknown>, done?: string): Promise<boolean> => {
    try {
      await work();
      if (done) toast(done, "success");
      return true;
    } catch (error) {
      toast(translate("uwudocs.docs.failed", { reason: reason(error) }), "error");
      return false;
    } finally {
      await refresh();
    }
  };
  return {
    refresh,
    logout: (accountId: string) => run(() => backend().uwudocsLogout(accountId), translate("uwudocs.docs.logoutDone")),
    remove: (accountId: string, document: UwuDocsDocument) =>
      run(() => backend().deleteUwudocsDocument(accountId, document.id), translate("uwudocs.docs.deleted")),
    setArea: (accountId: string, document: UwuDocsDocument, areas: string[] | null) =>
      run(() => backend().setUwudocsArea(accountId, document.id, areas)),
    save: (accountId: string, document: UwuDocsDocument) =>
      run(() => backend().saveUwudocsDocument(accountId, document)),
  };
}

/** The document's title as UwUDocs recognised it, else its file name. */
export const docTitle = (document: UwuDocsDocument) => document.fields?.title?.trim() || document.filename;

/** `YYYY-MM-DD`: the recognised date, else the day it came to UwUDocs. */
export const docDate = (document: UwuDocsDocument) =>
  /^\d{4}-\d{2}-\d{2}$/.test(document.fields?.date ?? "")
    ? document.fields!.date!
    : new Date(document.createdAt * 1000).toISOString().slice(0, 10);

/** Where UwUDocs' web interface opens the document. */
export const docLink = (url: string, document: UwuDocsDocument) =>
  `${url.replace(/\/+$/, "")}/#/d/${encodeURIComponent(document.id)}`;
