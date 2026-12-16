import { create } from "zustand";
import type { ContactEntry, ContactEntryKind, ContactRecord } from "@/backend/types";
import { useUi } from "@/state/ui";

/** What a new contact starts with, e.g. the sender of a mail or a vCard someone sent. */
export interface ContactDraft {
  given?: string;
  surname?: string;
  organization?: string;
  title?: string;
  emails?: string[];
  phones?: string[];
  note?: string;
}

/** The editor: a contact to change, or a new one with what is already known. */
export interface ContactEditorRequest {
  contact: ContactRecord | null;
  draft?: ContactDraft;
}

/** The entry sheet: a new entry of a kind on a contact, or one to change. */
export interface EntrySheetRequest {
  kind: ContactEntryKind;
  contactId: string;
  entry?: ContactEntry;
}

/** "all" is the list; "overdue" the contacts due for a hello. */
export type ContactsView = "all" | "overdue";

/** With PRM on: the page beside the sidebar (on phones the segment under the search). */
export type ContactsPage = "today" | "all" | "channels" | "settings";

/** A chat on screen, read only: one conversation, or all of a contact's in one channel. */
export interface ChatRequest {
  contactId: string;
  channelId: string;
  conversationId?: string;
}

interface ContactsUiState {
  /** The address book on screen; null shows all of them. */
  bookId: string | null;
  search: string;
  selectedId: string | null;
  editor: ContactEditorRequest | null;
  /** The contact waiting for "really delete?". */
  deleting: ContactRecord | null;
  /** The PRM filters of the list: tags (all must match), only starred, the archive. */
  tags: string[];
  onlyFavorites: boolean;
  favoritesFirst: boolean;
  archive: boolean;
  view: ContactsView;
  entrySheet: EntrySheetRequest | null;
  /** With PRM on; `null` until the start page setting (`prm.start`) is known. */
  page: ContactsPage | null;
  chat: ChatRequest | null;
  /** The capture sheet, with the contacts it is about (empty: the AI finds them). */
  capture: { contactIds: string[] } | null;
  /** What was typed into a capture field before the sheet opened. */
  captureText: string | null;
  /** A chat export shared to UwUMail, waiting for its channel (base64). */
  pendingImport: { filename: string; data: string } | null;
  setPage: (page: ContactsPage) => void;
  setBook: (bookId: string | null) => void;
  setSearch: (search: string) => void;
  select: (contactId: string | null) => void;
  openEditor: (request: ContactEditorRequest) => void;
  closeEditor: () => void;
  askDelete: (contact: ContactRecord | null) => void;
}

export const useContactsUi = create<ContactsUiState>((set) => ({
  bookId: null,
  search: "",
  selectedId: null,
  editor: null,
  deleting: null,
  tags: [],
  onlyFavorites: false,
  favoritesFirst: true,
  archive: false,
  view: "all",
  entrySheet: null,
  page: null,
  chat: null,
  capture: null,
  captureText: null,
  pendingImport: null,
  setPage: (page) => set({ page }),
  setBook: (bookId) => set({ bookId, selectedId: null, page: "all" }),
  // Typing a name shows the matching contacts at once, from every page.
  setSearch: (search) => set((s) => ({ search, page: search && s.page !== null ? "all" : s.page })),
  select: (selectedId) => set({ selectedId }),
  openEditor: (editor) => set({ editor }),
  closeEditor: () => set({ editor: null }),
  askDelete: (deleting) => set({ deleting }),
}));

/** A new contact, with what is known already. */
export function startNewContact(draft?: ContactDraft) {
  useContactsUi.getState().openEditor({ contact: null, draft });
}

/** Shows one contact in the contacts, from anywhere (a birthday in the calendar, a mail). */
export function showContact(contactId: string) {
  useUi.getState().setSection("contacts");
  useContactsUi.setState({
    bookId: null,
    search: "",
    selectedId: contactId,
    archive: false,
    view: "all",
    page: "all",
  });
}

/** Opens the sheet for a new entry, or for one to change. */
export function openEntry(request: EntrySheetRequest | null) {
  useContactsUi.setState({ entrySheet: request });
}

/** Opens the capture sheet ("Festhalten") with what was typed so far. */
export function startCapture(contactIds: string[] = [], text = "") {
  useContactsUi.setState({ capture: { contactIds }, captureText: text });
}
