import { create } from "zustand";
import type { AiDraft, Address, ListFilter, MailboxView, Message, OutgoingAttachment } from "@/backend/types";
import { extendSelection, stepThrough } from "@/lib/listSelection";

export type ComposeMode = "new" | "reply" | "replyAll" | "forward";

export interface ComposeRequest {
  key: number;
  mode: ComposeMode;
  source?: Message;
  to?: Address[];
  /** Prefilled from a mailto: link. */
  cc?: Address[];
  bcc?: Address[];
  subject?: string;
  body?: string;
  /** Files shared from another app. */
  attachments?: OutgoingAttachment[];
  /** A draft to keep writing: from the Drafts folder, or kept on this device. */
  restore?: SavedDraft;
}

/** A draft to continue: kept on this device, or opened from the Drafts folder. */
export interface SavedDraft {
  mode: ComposeMode;
  accountId: string;
  to: Address[];
  cc: Address[];
  bcc: Address[];
  subject: string;
  html: string;
  inReplyTo?: string;
  /** Its Message-ID in the Drafts folder, once saved there. */
  draftKey?: string;
  /** The sender address when it isn't the mailbox's own. */
  fromEmail?: string;
  /** False while the newest text only exists on this device. */
  savedToServer?: boolean;
  /**
   * Set on the copy kept on this device once the draft is in the Drafts folder: then only this id
   * is kept (no addresses, subject or text), and the draft is opened from the account again.
   */
  messageId?: string;
  /** An AI assistant wrote the draft that was opened (`$aiDraft`). */
  aiDraft?: AiDraft;
}

/** An approval an AI assistant waits for, to show in the approvals dialog. */
export interface ApprovalRef {
  accountId: string;
  approvalId: string;
}

/** Mail waiting for the label picker (L). */
export interface LabelRequest {
  threadIds: string[];
}

/** A label chip that filters the list: which label of which scope. */
export interface LabelChoice {
  scope: string;
  labelId: string;
}

/** Mail waiting for "Move to…". */
export interface MoveRequest {
  messageIds: string[];
  accountIds: string[];
  /** Runs once moved, e.g. to close the conversation. */
  onMoved?: () => void;
}

/** Mail waiting for "Snooze until…". */
export interface SnoozeRequest {
  messages: Message[];
  /** Runs once snoozed, e.g. to close the conversation. */
  onSnoozed?: () => void;
}

export type SettingsSection =
  | "appearance"
  | "mail"
  | "compose"
  | "signaturesAway"
  | "rules"
  | "labels"
  | "groups"
  | "assistant"
  | "security"
  | "accounts"
  | "profile"
  | "masked"
  | "about";

/** The two halves of the app. */
export type AssignFilter = "open" | "mine" | "done";

export type AppSection =
  "mail" | "calendar" | "contacts" | "shipments" | "receipts" | "news" | "space" | "reports" | "spam";

interface UiState {
  section: AppSection;
  view: MailboxView;
  filter: ListFilter;
  search: string;
  selectedThreadId: string | null;
  /** Thread ids in the order the list currently shows them. */
  visibleThreadIds: string[];
  folderDrawerOpen: boolean;
  compose: ComposeRequest | null;
  composeMinimized: boolean;
  settingsOpen: SettingsSection | null;
  /** Phones: the list of settings sections is on screen (a tab on Android, from the avatar on iOS). */
  settingsListOpen: boolean;
  /** A form inside the settings dialog (e.g. a signature being edited) has unsaved input. */
  settingsFormDirty: boolean;
  addAccountOpen: boolean;
  paletteOpen: boolean;
  shortcutsOpen: boolean;
  /** Conversations ticked in the list (Ctrl/Shift+click or x). */
  checkedThreadIds: string[];
  /** Conversations dropped on a folder: the list leaves them out before the server answered. */
  hiddenThreadIds: string[];
  /** Conversations on their way to the trash: left out until the server answered, whatever the lists load meanwhile. */
  leavingThreadIds: string[];
  /** Where a Shift range starts: the conversation last clicked or opened. */
  selectionAnchor: string | null;
  /** Where a Shift range ends: the row Shift+↑/↓ last reached. */
  selectionCursor: string | null;
  moving: MoveRequest | null;
  snoozing: SnoozeRequest | null;
  /** The label chip the list is filtered by, if any. */
  labelFilter: LabelChoice | null;
  /** In a shared mailbox: only open mail, mail assigned to me, or done mail. */
  assignFilter: AssignFilter | null;
  labeling: LabelRequest | null;
  /** The approvals of AI assistants are open: the list, or one of them (`approvalFocus`). */
  approvalsOpen: boolean;
  approvalFocus: ApprovalRef | null;
  /** The list also shows the DMARC/TLS reports that otherwise only the report overview shows. */
  showReports: boolean;
  /** The quick capture field into Space is open (shortcut, tray, or the Space view). */
  captureOpen: boolean;
  /** Text the capture field opens with (shared to "In Space" on Android). */
  captureText: string;

  setCaptureOpen: (open: boolean, text?: string) => void;
  setSection: (section: AppSection) => void;
  /** Also switches back to the mail. */
  setView: (view: MailboxView) => void;
  setFilter: (filter: ListFilter) => void;
  setSearch: (search: string) => void;
  selectThread: (id: string | null) => void;
  setVisibleThreadIds: (ids: string[]) => void;
  selectRelative: (offset: 1 | -1) => void;
  setFolderDrawerOpen: (open: boolean) => void;
  openCompose: (request: Omit<ComposeRequest, "key">) => void;
  closeCompose: () => void;
  setComposeMinimized: (minimized: boolean) => void;
  openSettings: (section?: SettingsSection) => void;
  closeSettings: () => void;
  setSettingsListOpen: (open: boolean) => void;
  setSettingsFormDirty: (dirty: boolean) => void;
  setAddAccountOpen: (open: boolean) => void;
  setPaletteOpen: (open: boolean) => void;
  setShortcutsOpen: (open: boolean) => void;
  setCheckedThreadIds: (ids: string[]) => void;
  hideThreads: (ids: string[]) => void;
  /** Shows hidden conversations again: the move failed or was undone, or they left the list. */
  showThreads: (ids: string[]) => void;
  holdThreads: (ids: string[]) => void;
  releaseThreads: (ids: string[]) => void;
  setSelectionAnchor: (id: string | null, cursor?: string | null) => void;
  /** Shift+↑/↓: grows or shrinks the ticked range from the anchor by one row. */
  extendSelection: (offset: 1 | -1) => void;
  /** Ticks every conversation the list has loaded so far. */
  checkAllVisible: () => void;
  openMove: (request: MoveRequest) => void;
  closeMove: () => void;
  openSnooze: (request: SnoozeRequest) => void;
  closeSnooze: () => void;
  setLabelFilter: (choice: LabelChoice | null) => void;
  setAssignFilter: (filter: AssignFilter | null) => void;
  openLabeling: (request: LabelRequest) => void;
  closeLabeling: () => void;
  /** Opens the approvals, at one of them when given. */
  openApprovals: (focus?: ApprovalRef | null) => void;
  closeApprovals: () => void;
  /** Opens a mailbox's inbox with its reports in the list ("Open as mailbox"). */
  openWithReports: (view: MailboxView) => void;
  setShowReports: (show: boolean) => void;
}

export const useUi = create<UiState>()((set, get) => ({
  section: "mail",
  view: { kind: "unified", role: "inbox" },
  filter: "all",
  search: "",
  selectedThreadId: null,
  visibleThreadIds: [],
  folderDrawerOpen: false,
  compose: null,
  composeMinimized: false,
  settingsOpen: null,
  settingsListOpen: false,
  settingsFormDirty: false,
  addAccountOpen: false,
  paletteOpen: false,
  shortcutsOpen: false,
  captureOpen: false,
  captureText: "",
  setCaptureOpen: (captureOpen, captureText = "") => set({ captureOpen, captureText }),
  checkedThreadIds: [],
  hiddenThreadIds: [],
  leavingThreadIds: [],
  selectionAnchor: null,
  selectionCursor: null,
  moving: null,
  snoozing: null,
  labelFilter: null,
  assignFilter: null,
  labeling: null,
  approvalsOpen: false,
  approvalFocus: null,
  showReports: false,

  setSection: (section) =>
    set((state) => ({
      section,
      folderDrawerOpen: false,
      paletteOpen: false,
      settingsListOpen: false,
      showReports: section === "mail" && state.showReports,
    })),
  setView: (view) =>
    set({
      section: "mail",
      settingsListOpen: false,
      view,
      showReports: false,
      selectedThreadId: null,
      labelFilter: null,
      assignFilter: null,
      folderDrawerOpen: false,
      checkedThreadIds: [],
      selectionAnchor: null,
      selectionCursor: null,
    }),
  setFilter: (filter) =>
    set({ filter, selectedThreadId: null, checkedThreadIds: [], selectionAnchor: null, selectionCursor: null }),
  setSearch: (search) => set({ search }),
  selectThread: (id) =>
    set(id ? { selectedThreadId: id, selectionAnchor: id, selectionCursor: null } : { selectedThreadId: null }),
  setVisibleThreadIds: (ids) => set({ visibleThreadIds: ids }),
  selectRelative: (offset) => {
    const { visibleThreadIds, selectedThreadId } = get();
    const next = stepThrough(visibleThreadIds, selectedThreadId, offset);
    if (next) set({ selectedThreadId: next, selectionAnchor: next, selectionCursor: null });
  },
  setFolderDrawerOpen: (open) => set({ folderDrawerOpen: open }),
  openCompose: (request) => set({ compose: { ...request, key: Date.now() }, composeMinimized: false }),
  closeCompose: () => set({ compose: null, composeMinimized: false }),
  setComposeMinimized: (minimized) => set({ composeMinimized: minimized }),
  openSettings: (section = "appearance") => set({ settingsOpen: section, paletteOpen: false }),
  closeSettings: () => set({ settingsOpen: null, settingsFormDirty: false }),
  setSettingsListOpen: (open) => set({ settingsListOpen: open }),
  setSettingsFormDirty: (dirty) => set({ settingsFormDirty: dirty }),
  setAddAccountOpen: (open) => set({ addAccountOpen: open }),
  setPaletteOpen: (open) => set({ paletteOpen: open }),
  setShortcutsOpen: (open) => set({ shortcutsOpen: open }),
  setCheckedThreadIds: (ids) =>
    set(ids.length > 0 ? { checkedThreadIds: ids } : { checkedThreadIds: [], selectionCursor: null }),
  hideThreads: (ids) => set((state) => ({ hiddenThreadIds: [...new Set([...state.hiddenThreadIds, ...ids])] })),
  showThreads: (ids) =>
    set((state) =>
      state.hiddenThreadIds.some((id) => ids.includes(id))
        ? { hiddenThreadIds: state.hiddenThreadIds.filter((id) => !ids.includes(id)) }
        : {},
    ),
  holdThreads: (ids) => set((state) => ({ leavingThreadIds: [...new Set([...state.leavingThreadIds, ...ids])] })),
  releaseThreads: (ids) =>
    set((state) => ({ leavingThreadIds: state.leavingThreadIds.filter((id) => !ids.includes(id)) })),
  setSelectionAnchor: (id, cursor = null) => set({ selectionAnchor: id, selectionCursor: cursor }),
  extendSelection: (offset) => {
    const { visibleThreadIds, checkedThreadIds, selectionAnchor, selectionCursor, selectedThreadId } = get();
    const next = extendSelection(
      visibleThreadIds,
      {
        checked: checkedThreadIds,
        anchor: selectionAnchor ?? selectedThreadId,
        // A fresh range starts at the anchor again once nothing is ticked.
        cursor: checkedThreadIds.length > 0 ? selectionCursor : null,
      },
      offset,
    );
    set({ checkedThreadIds: next.checked, selectionAnchor: next.anchor, selectionCursor: next.cursor });
  },
  checkAllVisible: () => set((state) => ({ checkedThreadIds: [...state.visibleThreadIds] })),
  openMove: (request) => set({ moving: request }),
  closeMove: () => set({ moving: null }),
  openSnooze: (request) => set({ snoozing: request.messages.length > 0 ? request : null }),
  closeSnooze: () => set({ snoozing: null }),
  setLabelFilter: (choice) =>
    set({
      labelFilter: choice,
      selectedThreadId: null,
      checkedThreadIds: [],
      selectionAnchor: null,
      selectionCursor: null,
    }),
  setAssignFilter: (filter) =>
    set({
      assignFilter: filter,
      selectedThreadId: null,
      checkedThreadIds: [],
      selectionAnchor: null,
      selectionCursor: null,
    }),
  openLabeling: (request) => set({ labeling: request.threadIds.length > 0 ? request : null }),
  closeLabeling: () => set({ labeling: null }),
  openApprovals: (focus = null) => set({ approvalsOpen: true, approvalFocus: focus, paletteOpen: false }),
  closeApprovals: () => set({ approvalsOpen: false, approvalFocus: null }),
  openWithReports: (view) => {
    get().setView(view);
    set({ showReports: true });
  },
  setShowReports: (show) =>
    set({
      showReports: show,
      selectedThreadId: null,
      checkedThreadIds: [],
      selectionAnchor: null,
      selectionCursor: null,
    }),
}));
