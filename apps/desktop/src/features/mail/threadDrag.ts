/**
 * Dragging mail list rows onto a folder or a label. The drag runs through @uwusuite/design
 * (`startDrag`, `useDropTarget`), which keeps what it carries to itself: a drop takes the rows
 * from there, never from the drag's data, so another app (or a web page) offering a drag of the
 * same type with thread ids of its choosing moves nothing.
 */
import type { Account, Folder } from "@/backend/types";

/** Drag data type of mail list rows, for the looks of the drag only. */
export const THREAD_DRAG_TYPE = "application/x-uwumail-threads";

/** What a drag of mail list rows carries. */
export interface ThreadDrag {
  threads: { id: string; accountId: string }[];
  /** Where the rows are: a folder, or the role of a unified view (all inboxes). */
  from: { folderId?: string; role?: string };
}

/**
 * Whether a folder takes a mail drag: one that holds mail, not where the mail already is, of an
 * account the mail belongs to and that may be written (not a read-only shared mailbox).
 */
export function takesThreadDrag(drag: ThreadDrag, folder: Folder, account: Pick<Account, "id" | "readOnly">): boolean {
  if (!folder.selectable || account.readOnly === true) return false;
  if (drag.from.folderId === folder.id || (drag.from.role && drag.from.role === folder.role)) return false;
  return drag.threads.some((thread) => thread.accountId === account.id);
}
