import type { SavedDraft } from "@/state/ui";

// The composer keeps a copy of each open draft on this device, next to the server draft: the
// server copy can fail (offline) and Android may end UwUMail while a draft waits as a bar.
// Attachments are left out: they can be too big for local storage.

const KEY = "uwumail.phoneDraft";

/** A kept draft and the composer it belongs to: each one only touches its own copy. */
export type LocalDraft = SavedDraft & { localId: string };

/** Every kept copy, the last written one at the end. */
function read(): LocalDraft[] {
  try {
    const kept = JSON.parse(localStorage.getItem(KEY) ?? "[]") as LocalDraft[] | SavedDraft;
    // Up to 0.13.0-beta.22 there was one draft for all composers.
    return Array.isArray(kept) ? kept : [{ ...kept, localId: "single" }];
  } catch {
    return [];
  }
}

function write(drafts: LocalDraft[]) {
  try {
    if (drafts.length) localStorage.setItem(KEY, JSON.stringify(drafts));
    else localStorage.removeItem(KEY);
  } catch {
    // Storage full or unavailable: the draft just isn't kept.
  }
}

/** Keeps `draft` as the newest one. Older ones that are safely in the Drafts folder needn't come back anymore. */
export function saveLocalDraft(draft: LocalDraft) {
  write([...read().filter((kept) => kept.localId !== draft.localId && kept.savedToServer !== true), draft]);
}

export function clearLocalDraft(localId: string) {
  write(read().filter((kept) => kept.localId !== localId));
}

/**
 * Marks the kept copy as safely in the Drafts folder, so it isn't brought back on its own. With the
 * draft's message id, only that id stays on this device: addresses, subject and text (and the
 * quoted mail in them) are in the Drafts folder already and needn't wait in local storage. Without
 * one (the server didn't say where the draft went) the whole copy stays.
 */
export function markLocalDraftSaved(localId: string, draftKey: string, messageId?: string) {
  const drafts = read();
  const draft = drafts.find((kept) => kept.localId === localId);
  if (!draft) return;
  // Somebody writes another draft by now: that one comes back, this one waits in the Drafts folder.
  if (draft !== drafts.at(-1)) return clearLocalDraft(localId);
  const saved: LocalDraft = messageId
    ? {
        localId,
        mode: draft.mode,
        accountId: draft.accountId,
        to: [],
        cc: [],
        bcc: [],
        subject: "",
        html: "",
        draftKey,
        messageId,
        savedToServer: true,
      }
    : { ...draft, draftKey, savedToServer: true };
  write(drafts.map((kept) => (kept === draft ? saved : kept)));
}

function worthKeeping(draft: LocalDraft): boolean {
  try {
    if (typeof draft.messageId === "string" && draft.messageId && draft.savedToServer === true) return true;
    const text = draft.html.replace(/<[^>]*>/g, "").trim();
    return draft.to.length + draft.cc.length + draft.bcc.length > 0 || Boolean(draft.subject || text);
  } catch {
    return false;
  }
}

/** The kept drafts that have anything worth bringing back, the newest at the end. */
export function loadLocalDrafts(): LocalDraft[] {
  return read().filter(worthKeeping);
}
