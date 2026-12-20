import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect } from "react";
import { create } from "zustand";
import { backend } from "@/backend/backend";
import type { JournalEntry, SpaceBucket, SpaceNote, SpaceTask } from "@/backend/types";
import { translate } from "@/i18n";
import { desktopPlatform } from "@/lib/platform";
import { queryKeys } from "@/lib/queries";
import { useSettings } from "@/state/settings";
import { toast } from "@/state/toasts";
import {
  capture,
  dayFromToday,
  checkSet,
  createdId,
  flushCaptures,
  pendingCaptures,
  queryAll,
  spaceErrorType,
  spaceOne,
  type SpaceArea,
} from "./space";

// shortcut: the newest 500 notes and journal entries per list; page with `position` once someone keeps thousands.
const PAGE = 500;

const keys = {
  accounts: [...queryKeys.space, "accounts"] as const,
  tasks: (accountId: string) => [...queryKeys.space, accountId, "tasks"] as const,
  notes: (accountId: string, state: SpaceNote["state"], text: string) =>
    [...queryKeys.space, accountId, "notes", state, text] as const,
  journal: (accountId: string) => [...queryKeys.space, accountId, "journal"] as const,
};

/** Where Space is: the mailbox, the area and the open note or journal day. */
export const useSpaceUi = create<{
  accountId: string | null;
  area: SpaceArea;
  /** The note open in the notes area, "new" for a new one. */
  noteId: string | null;
  /** The journal day open (`YYYY-MM-DD`); null is today. */
  journalDate: string | null;
  setAccount: (accountId: string) => void;
  setArea: (area: SpaceArea) => void;
  openNote: (noteId: string | null) => void;
  openJournal: (date: string | null) => void;
}>()((set) => ({
  accountId: null,
  area: "inbox",
  noteId: null,
  journalDate: null,
  setAccount: (accountId) => set({ accountId, noteId: null }),
  setArea: (area) => set({ area, noteId: null }),
  openNote: (noteId) => set({ noteId }),
  openJournal: (journalDate) => set({ journalDate, area: "journal" }),
}));

export function useSpaceAccounts() {
  return useQuery({ queryKey: keys.accounts, queryFn: () => backend().spaceAccounts() });
}

/** Whether a mailbox has Space; undefined until known. */
export function useSpaceAvailable(): boolean | undefined {
  const { data } = useSpaceAccounts();
  return data && data.length > 0;
}

/** The mailbox Space shows: the chosen one while it has Space, else the first. */
export function useSpaceAccount(): string | null {
  const { data = [] } = useSpaceAccounts();
  const chosen = useSpaceUi((s) => s.accountId);
  return data.find((a) => a.accountId === chosen)?.accountId ?? data[0]?.accountId ?? null;
}

/** Every open task (the buckets and the planner read them from here). */
export function useSpaceTasks(accountId: string | null) {
  return useQuery({
    queryKey: keys.tasks(accountId ?? ""),
    enabled: !!accountId,
    queryFn: () => queryAll<SpaceTask>(accountId!, "SpaceTask", { filter: { done: false }, limit: 5000 }),
  });
}

export function useSpaceNotes(accountId: string | null, state: SpaceNote["state"], text = "") {
  return useQuery({
    queryKey: keys.notes(accountId ?? "", state, text),
    enabled: !!accountId,
    placeholderData: (previous) => previous,
    queryFn: async () => {
      const notes = await queryAll<SpaceNote>(accountId!, "SpaceNote", {
        filter: { state, ...(text.trim() ? { text: text.trim() } : {}) },
        sort: [{ property: "updatedAt", isAscending: false }],
        limit: PAGE,
      });
      // Pinned ones first, each part newest first as the server sorted it.
      return [...notes.filter((n) => n.pinned), ...notes.filter((n) => !n.pinned)];
    },
  });
}

export function useJournal(accountId: string | null) {
  return useQuery({
    queryKey: keys.journal(accountId ?? ""),
    enabled: !!accountId,
    queryFn: () => queryAll<JournalEntry>(accountId!, "Journal", { limit: PAGE }),
  });
}

/** How a failed Space action reads. */
export function spaceErrorText(error: unknown): string {
  const type = spaceErrorType(error);
  const known = ["overQuota", "invalidProperties", "alreadyExists", "connection_failed", "notFound", "forbidden"];
  return translate(known.includes(type) ? `space.error.${type}` : "space.error.generic");
}

/** Creating, changing and deleting notes, journal entries and tasks, each refreshing Space. */
export function useSpaceActions(accountId: string | null) {
  const client = useQueryClient();
  const refresh = () => client.invalidateQueries({ queryKey: queryKeys.space });
  const run = async <T>(work: (account: string) => Promise<T>): Promise<T | null> => {
    if (!accountId) return null;
    try {
      return await work(accountId);
    } catch (error) {
      toast(spaceErrorText(error), "error");
      return null;
    } finally {
      void refresh();
    }
  };
  const set = (type: string, args: Record<string, unknown>) =>
    run(async (account) => {
      const response = await spaceOne(account, `${type}/set`, args);
      checkSet(response);
      return response;
    });
  const create = (type: string, fields: Record<string, unknown>) =>
    run(async (account) => createdId(await spaceOne(account, `${type}/set`, { create: { c: fields } }), "c"));
  return {
    createNote: (fields: Partial<Pick<SpaceNote, "text" | "tags" | "pinned" | "state">>) => create("SpaceNote", fields),
    updateNote: (id: string, patch: Partial<Pick<SpaceNote, "text" | "tags" | "pinned" | "state">>) =>
      set("SpaceNote", { update: { [id]: patch } }),
    deleteNote: (id: string) => set("SpaceNote", { destroy: [id] }),
    createTask: (fields: Partial<Pick<SpaceTask, "title" | "notes" | "due" | "bucket">>) => create("SpaceTask", fields),
    updateTask: (id: string, patch: Partial<Pick<SpaceTask, "title" | "notes" | "due" | "bucket" | "done">>) =>
      set("SpaceTask", { update: { [id]: patch } }),
    deleteTask: (id: string) => set("SpaceTask", { destroy: [id] }),
    /** Ticks a task off; the toast takes it back. */
    complete: async (task: SpaceTask) => {
      if (!(await set("SpaceTask", { update: { [task.id]: { done: true } } }))) return;
      toast(translate("space.task.doneToast", { title: task.title }), "success", undefined, {
        action: {
          label: translate("space.undo"),
          run: () => void set("SpaceTask", { update: { [task.id]: { done: false } } }),
        },
      });
    },
    /** Writes the day's entry: a new one, a change, or none while it stays empty. */
    saveJournal: async (date: string, entryId: string | undefined, patch: Partial<JournalEntry>) => {
      if (entryId) return (await set("Journal", { update: { [entryId]: patch } })) ? entryId : null;
      return create("Journal", { date, text: "", private: false, ...patch });
    },
    /**
     * Turns an inbox note into a task, a note or a journal line, then deletes or keeps it: what the
     * AI does in phase 2, by hand.
     */
    sortNote: async (
      note: SpaceNote,
      into: SpaceBucket | "note" | "journal",
      journal?: { date: string; entry?: JournalEntry },
    ) => {
      if (into === "note") return set("SpaceNote", { update: { [note.id]: { state: "note" } } });
      if (into === "journal" && journal) {
        const text = journal.entry?.text ? `${journal.entry.text}\n\n${note.text}` : note.text;
        const done = journal.entry
          ? await set("Journal", { update: { [journal.entry.id]: { text } } })
          : await create("Journal", { date: journal.date, text, private: false });
        return done ? set("SpaceNote", { destroy: [note.id] }) : null;
      }
      const [first = "", ...rest] = note.text.trim().split("\n");
      const fields: Record<string, unknown> = { title: first.slice(0, 1000), notes: rest.join("\n").trim() };
      // Planned needs a date: tomorrow, which the person moves in the task.
      if (into === "planned") fields.due = dayFromToday(1);
      else if (into !== "inbox") fields.bucket = into;
      const id = await create("SpaceTask", fields);
      return id ? set("SpaceNote", { destroy: [note.id] }) : null;
    },
  };
}

/**
 * The quick capture into Space: sends it, or keeps it on this device while the server can't be
 * reached (it goes out with the next flush). Toasts say which.
 */
export async function captureText(accountId: string, text: string): Promise<boolean> {
  try {
    const sent = await capture(accountId, text);
    toast(translate(sent ? "space.capture.saved" : "space.capture.waiting"), "success");
    return true;
  } catch (error) {
    toast(spaceErrorText(error), "error");
    return false;
  }
}

/**
 * Mount once: hands the quick capture shortcut to the shell while a mailbox has Space, and sends
 * captures that waited on this device when Space is there and again every minute.
 */
export function useSpaceCaptureBridge() {
  const available = useSpaceAvailable();
  const shortcut = useSettings((s) => s.captureShortcut);
  const client = useQueryClient();
  useEffect(() => {
    if (!desktopPlatform || available === undefined) return;
    backend()
      .setCaptureShortcut(available ? shortcut : null)
      // Not every desktop gives global shortcuts (Wayland): no toast on every start, the settings say it.
      .catch((error) => console.warn("No quick capture shortcut", error));
  }, [available, shortcut]);
  useEffect(() => {
    if (!available) return;
    const flush = () => {
      if (pendingCaptures().length === 0) return;
      void flushCaptures().then((sent) => {
        if (sent > 0) void client.invalidateQueries({ queryKey: queryKeys.space });
      });
    };
    flush();
    const timer = window.setInterval(flush, 60_000);
    window.addEventListener("online", flush);
    return () => {
      window.clearInterval(timer);
      window.removeEventListener("online", flush);
    };
  }, [available, client]);
}
