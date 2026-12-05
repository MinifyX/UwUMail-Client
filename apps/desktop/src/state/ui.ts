import { create } from "zustand";
import type { Address, ListFilter, MailboxView, Message, OutgoingAttachment } from "@/backend/types";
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

/** One row of the current list, as far as a retroactive rule needs it. */
export interface RuleSourceMail {
  threadId: string;
  /** The account this row's mail belongs to; retroactive actions must stay on this account. */
  accountId: string;
  subject: string;
  /** The sender of the conversation, best effort: the first participant. */
  from: string;
  keywords: string[];
}

/** A right-clicked message that a new rule should be built from. */
export interface CreateRuleRequest {
  accountId: string;
  /** The right-clicked mail, to prefill the condition. */
  source: RuleSourceMail;
  /** Every loaded row of the current folder, for the optional retroactive run. */
  mails: RuleSourceMail[];
}

export type SettingsSection =
  | "appearance"
  | "mail"
  | "compose"
  | "rules"
  | "vacation"
  | "labels"
  | "assistant"
  | "security"
  | "localFolders"
  | "pgp"
  | "accounts"
  | "profile"
  | "masked"
  | "about";

/** The two halves of the app. */
export type AppSection = "mail" | "calendar" | "contacts" | "shipments";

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
  /** A form inside the settings dialog (e.g. a signature being edited) has unsaved input. */
  settingsFormDirty: boolean;
  addAccountOpen: boolean;
  paletteOpen: boolean;
  shortcutsOpen: boolean;
  /** Conversations ticked in the list (Ctrl/Shift+click or x). */
  checkedThreadIds: string[];
  /** Where a Shift range starts: the conversation last clicked or opened. */
  selectionAnchor: string | null;
  /** Where a Shift range ends: the row Shift+↑/↓ last reached. */
  selectionCursor: string | null;
  moving: MoveRequest | null;
  snoozing: SnoozeRequest | null;
  /** The label chip the list is filtered by, if any. */
  labelFilter: LabelChoice | null;
  labeling: LabelRequest | null;
  /** A right-clicked mail to build a rule from; opens the create-rule dialog. */
  creatingRule: CreateRuleRequest | null;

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
  setSettingsFormDirty: (dirty: boolean) => void;
  setAddAccountOpen: (open: boolean) => void;
  setPaletteOpen: (open: boolean) => void;
  setShortcutsOpen: (open: boolean) => void;
  setCheckedThreadIds: (ids: string[]) => void;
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
  openLabeling: (request: LabelRequest) => void;
  closeLabeling: () => void;
  openCreateRule: (request: CreateRuleRequest) => void;
  closeCreateRule: () => void;

  /** Which list of articles the feeds are showing; null while mail is shown. */
  feedView: FeedView | null;
  selectFeedView: (view: FeedView | null) => void;
  /** The feeds are open at their library screen (no list chosen yet). */
  feedBrowse: boolean;
  /** A feed article is open, so the phone's tab row gives way to back/previous/next. */
  feedReading: boolean;
  setFeedReading: (reading: boolean) => void;
  openFeeds: () => void;
  closeFeeds: () => void;
}

/** What the feeds list is looking at: the three fixed views, a category, or one feed. */
export type FeedView =
  | { kind: "unread" }
  | { kind: "starred" }
  | { kind: "all" }
  | { kind: "category"; id: number; title: string }
  | { kind: "feed"; id: number; title: string; categoryId: number | null };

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
  settingsFormDirty: false,
  addAccountOpen: false,
  paletteOpen: false,
  shortcutsOpen: false,
  checkedThreadIds: [],
  selectionAnchor: null,
  selectionCursor: null,
  moving: null,
  snoozing: null,
  labelFilter: null,
  labeling: null,
  creatingRule: null,
  feedView: null,
  feedBrowse: false,
  feedReading: false,

  setSection: (section) => set({ section, folderDrawerOpen: false, paletteOpen: false }),
  setFeedReading: (feedReading) => set({ feedReading }),
  openFeeds: () => set({ section: "mail", feedBrowse: true, feedView: null, folderDrawerOpen: false }),
  closeFeeds: () => set({ feedBrowse: false, feedView: null }),
  selectFeedView: (feedView) =>
    set({ section: "mail", feedView, selectedThreadId: null, checkedThreadIds: [], folderDrawerOpen: false }),
  setView: (view) =>
    set({
      section: "mail",
      feedView: null,
      view,
      selectedThreadId: null,
      labelFilter: null,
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
  setSettingsFormDirty: (dirty) => set({ settingsFormDirty: dirty }),
  setAddAccountOpen: (open) => set({ addAccountOpen: open }),
  setPaletteOpen: (open) => set({ paletteOpen: open }),
  setShortcutsOpen: (open) => set({ shortcutsOpen: open }),
  setCheckedThreadIds: (ids) =>
    set(ids.length > 0 ? { checkedThreadIds: ids } : { checkedThreadIds: [], selectionCursor: null }),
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
  openLabeling: (request) => set({ labeling: request.threadIds.length > 0 ? request : null }),
  closeLabeling: () => set({ labeling: null }),
  openCreateRule: (request) => set({ creatingRule: request }),
  closeCreateRule: () => set({ creatingRule: null }),
}));
