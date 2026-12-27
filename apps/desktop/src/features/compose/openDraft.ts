import { BackendError, backend } from "@/backend/backend";
import type { DraftContent } from "@/backend/types";
import { translate } from "@/i18n";
import { toast } from "@/state/toasts";
import { htmlToPlainText, quotableHtml } from "@/lib/safeHtml";
import { useUi } from "@/state/ui";
import { clearLocalDraft, loadLocalDrafts, type LocalDraft } from "./localDraft";

/** Opens a draft from the Drafts folder in the composer, to keep writing it. */
export async function openDraftMessage(messageId: string) {
  try {
    openDraftContent(await backend().openDraft(messageId));
  } catch (reason) {
    const message = reason instanceof Error ? reason.message : String(reason);
    toast(translate("toast.draftOpenFailed", { reason: message }), "error");
  }
}

/**
 * Brings back, as the bar above the write button, a draft whose copy on this device was reduced to
 * its id once it reached the Drafts folder (see localDraft). A draft that is gone meanwhile (sent or
 * deleted elsewhere) is forgotten; when the account can't be reached the id stays for next time.
 */
export async function reopenSavedDraft(messageId: string, localId: string) {
  let draft: DraftContent;
  try {
    draft = await backend().openDraft(messageId);
  } catch (reason) {
    const gone = reason instanceof BackendError && (reason.code === "not_found" || reason.code === "invalid_input");
    if (gone) clearLocalDraft(localId);
    return;
  }
  if (useUi.getState().compose) return;
  openDraftContent(draft, localId);
  useUi.getState().setComposeMinimized(true);
}

/** Copies on their way into the Drafts folder. */
const filing = new Set<string>();

/** Files a copy that only exists on this device in the Drafts folder; without a connection it waits for the next start. */
async function fileLocalDraft(draft: LocalDraft) {
  if (filing.has(draft.localId)) return;
  filing.add(draft.localId);
  try {
    const html = quotableHtml(draft.html);
    // Without its draftKey: this copy has no attachments, so an older one there must not be replaced by it.
    await backend().saveDraft({
      accountId: draft.accountId,
      fromEmail: draft.fromEmail,
      to: draft.to,
      cc: draft.cc,
      bcc: draft.bcc,
      subject: draft.subject,
      html,
      text: htmlToPlainText(html),
      inReplyTo: draft.inReplyTo,
      attachments: [],
    });
    clearLocalDraft(draft.localId);
  } catch {
    // Still on this device.
  } finally {
    filing.delete(draft.localId);
  }
}

/**
 * Brings back the drafts kept on this device: the newest as a bar, the others go to the Drafts
 * folder. On the computer (`savedToo` false) only those that never got there come back.
 */
export function restoreLocalDrafts(savedToo: boolean) {
  const ui = useUi.getState();
  if (ui.compose) return;
  const drafts = loadLocalDrafts().filter((draft) => savedToo || draft.savedToServer !== true);
  const newest = drafts.pop();
  if (!newest) return;
  for (const draft of drafts) if (draft.savedToServer !== true) void fileLocalDraft(draft);
  if (newest.messageId) {
    // Only its id was kept: the draft itself comes back from the Drafts folder.
    void reopenSavedDraft(newest.messageId, newest.localId);
    return;
  }
  ui.openCompose({ mode: newest.mode, restore: newest });
  ui.setComposeMinimized(true);
}

/** Puts a draft read back from the account into the composer. */
export function openDraftContent(draft: DraftContent, localId?: string) {
  const mode = draft.inReplyTo ? "reply" : "new";
  useUi.getState().openCompose({
    mode,
    restore: {
      mode,
      accountId: draft.accountId,
      to: draft.to,
      cc: draft.cc,
      bcc: draft.bcc,
      subject: draft.subject,
      html: draft.html,
      inReplyTo: draft.inReplyTo ?? undefined,
      draftKey: draft.draftKey ?? undefined,
      fromEmail: draft.fromEmail ?? undefined,
      savedToServer: true,
      aiDraft: draft.aiDraft ?? undefined,
      localId,
    },
    attachments: draft.attachments,
  });
}

/**
 * The draft of a conversation in the Drafts folder, opened in the composer.
 *
 * Only a message that really is a draft: whatever else sits in that conversation is somebody
 * else's mail, and a draft is opened into the composer itself, where the reader's frame and its
 * rules are not around it. The whole conversation is asked for, so the draft is in the list even
 * when a newer message arrived after it.
 */
export async function openDraftThread(threadId: string) {
  try {
    const detail = await backend().getThread(threadId, true);
    const draft = [...detail.messages].reverse().find((message) => message.flags.draft);
    if (draft) await openDraftMessage(draft.id);
    else toast(translate("toast.draftGone"), "error");
  } catch (reason) {
    const message = reason instanceof Error ? reason.message : String(reason);
    toast(translate("toast.draftOpenFailed", { reason: message }), "error");
  }
}
