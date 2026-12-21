import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect } from "react";
import { create } from "zustand";
import { backend } from "@/backend/backend";
import { nativeMobile } from "@/backend/mobile";
import type { JournalEntry, SpaceBucket, SpaceNote, SpaceReminder, SpaceTask } from "@/backend/types";
import { translate } from "@/i18n";
import { desktopPlatform } from "@/lib/platform";
import { queryKeys } from "@/lib/queries";
import { useSettings } from "@/state/settings";
import { toast } from "@/state/toasts";
import { useUi } from "@/state/ui";
import {
  capture,
  resultLabels,
  dayFromToday,
  checkSet,
  createdId,
  flushCaptures,
  pendingCaptures,
  queryAll,
  spaceErrorType,
  spaceOne,
  withKnownSpace,
  writeJournal,
  type SpaceArea,
} from "./space";

// shortcut: the newest 500 notes and journal entries per list; page with `position` once someone keeps thousands.
const PAGE = 500;

const keys = {
  // Outside `queryKeys.space`: every Space write refreshes that, and this asks every server.
  accounts: ["spaceAccounts"] as const,
  tasks: (accountId: string) => [...queryKeys.space, accountId, "tasks"] as const,
  notes: (accountId: string, state: SpaceNote["state"], text: string) =>
    [...queryKeys.space, accountId, "notes", state, text] as const,
  journal: (accountId: string) => [...queryKeys.space, accountId, "journal"] as const,
};

/** A note the AI sorts in the background; `announce` toasts what came of it. */
interface Sorting {
  accountId: string;
  since: number;
  announce: boolean;
}

/** How long a note shows "sorting" at most, when no answer comes (no provider, AI off on the server). */
const SORT_WAIT = 3 * 60_000;

/** Where Space is: the mailbox, the area, the open note, task or journal day, and the notes being sorted. */
export const useSpaceUi = create<{
  accountId: string | null;
  area: SpaceArea;
  /** The note open in the notes area, "new" for a new one. */
  noteId: string | null;
  /** The task whose dialog is open. */
  taskId: string | null;
  /** The journal day open (`YYYY-MM-DD`); null is today. */
  journalDate: string | null;
  /** Notes the AI is sorting, by id. */
  sorting: Record<string, Sorting>;
  setAccount: (accountId: string) => void;
  setArea: (area: SpaceArea) => void;
  openNote: (noteId: string | null) => void;
  openTask: (taskId: string | null) => void;
  openJournal: (date: string | null) => void;
  watchSort: (accountId: string, ids: string[], announce: boolean) => void;
  unwatchSort: (ids: string[]) => void;
}>()((set) => ({
  accountId: null,
  area: "inbox",
  noteId: null,
  taskId: null,
  journalDate: null,
  sorting: {},
  setAccount: (accountId) => set({ accountId, noteId: null }),
  setArea: (area) => set({ area, noteId: null }),
  openNote: (noteId) => set({ noteId }),
  openTask: (taskId) => set({ taskId }),
  openJournal: (journalDate) => set({ journalDate, area: "journal" }),
  watchSort: (accountId, ids, announce) =>
    set((state) => ({
      sorting: {
        ...state.sorting,
        ...Object.fromEntries(ids.map((id) => [id, { accountId, since: Date.now(), announce }])),
      },
    })),
  unwatchSort: (ids) =>
    set((state) => ({
      sorting: Object.fromEntries(Object.entries(state.sorting).filter(([id]) => !ids.includes(id))),
    })),
}));

/** Opens Space at a task, e.g. from a reminder. */
export function openSpaceTask(accountId: string, taskId: string) {
  const ui = useUi.getState();
  ui.closeSettings();
  ui.setSection("space");
  useSpaceUi.setState({ accountId, taskId, noteId: null });
}

export function useSpaceAccounts() {
  return useQuery({ queryKey: keys.accounts, queryFn: async () => withKnownSpace(await backend().spaceAccounts()) });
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
  if (type === "assistUnavailable") return translate("space.sort.error.unavailable");
  const known = ["overQuota", "invalidProperties", "alreadyExists", "connection_failed", "notFound", "forbidden"];
  return translate(known.includes(type) ? `space.error.${type}` : "space.error.generic");
}

/** Whether the AI sorts new captures by itself (`space.ai`, on unless switched off). */
export function useSpaceAi(accountId: string | null) {
  return useQuery({
    queryKey: [...queryKeys.space, accountId ?? "", "ai"],
    enabled: !!accountId,
    queryFn: async () => (await backend().loadUserSettings(accountId!)).values["space.ai"] !== false,
  });
}

/** Creating, changing and deleting notes, journal entries and tasks; a write refreshes Space by `space:changed`. */
export function useSpaceActions(accountId: string | null) {
  const run = async <T>(work: (account: string) => Promise<T>): Promise<T | null> => {
    if (!accountId) return null;
    try {
      return await work(accountId);
    } catch (error) {
      toast(spaceErrorText(error), "error");
      return null;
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
    updateTask: (
      id: string,
      patch: Partial<Pick<SpaceTask, "title" | "notes" | "due" | "bucket" | "done" | "alert">>,
    ) => set("SpaceTask", { update: { [id]: patch } }),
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
    /** Lets the AI sort these inbox notes (again); they show "sorting" until the answer comes. */
    process: (ids: string[]) =>
      run(async (account) => {
        const response = await spaceOne(account, "SpaceNote/process", { ids });
        const processing = (response.processing as string[] | undefined) ?? [];
        const refused = Object.keys((response.notProcessing as Record<string, unknown> | undefined) ?? {}).length;
        useSpaceUi.getState().watchSort(account, processing, true);
        if (processing.length > 1) toast(translate("space.sort.started", { count: processing.length }), "info");
        // Gone or no longer in the inbox (sorted elsewhere meanwhile).
        if (refused > 0) toast(translate("space.sort.refused", { count: refused }), "info");
        return processing;
      }),
    /** Takes back what the AI made of a note; the note goes back into the inbox. */
    undo: (id: string) =>
      run(async (account) => {
        await spaceOne(account, "SpaceNote/undo", { id });
        toast(translate("space.sort.undone"), "success");
        return true;
      }),
    /** Writes the day's entry, a new one or a change (`writeJournal`); null when it failed. */
    saveJournal: (date: string, entryId: string | undefined, patch: Partial<JournalEntry>) =>
      run((account) => writeJournal(account, date, entryId, patch)),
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
        const done = await run((account) => writeJournal(account, journal.date, journal.entry?.id, { text }));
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
    const id = await capture(accountId, text);
    toast(translate(id ? "space.capture.saved" : "space.capture.waiting"), "success");
    // With the AI on, the note shows "sorting" and a toast says what came of it.
    if (id)
      void Promise.resolve()
        .then(() => backend().loadUserSettings(accountId))
        .then(({ values }) => values["space.ai"] !== false && useSpaceUi.getState().watchSort(accountId, [id], true))
        .catch(() => undefined);
    return true;
  } catch (error) {
    toast(spaceErrorText(error), "error");
    return false;
  }
}

/**
 * Mount once: follows the notes the AI sorts (refreshed by `space:changed`) and says what came of
 * each, with "Undo"; a note that left the inbox or got a `sortError` is done.
 */
function useSortWatch() {
  const sorting = useSpaceUi((s) => s.sorting);
  const ids = Object.keys(sorting).sort();
  const { data } = useQuery({
    queryKey: [...queryKeys.space, "sorting", ids.join(",")],
    enabled: ids.length > 0,
    // A fallback for a missed push; the answer usually comes with `space:changed`.
    refetchInterval: 20_000,
    queryFn: async () => {
      const byAccount = new Map<string, string[]>();
      for (const id of ids)
        byAccount.set(sorting[id]!.accountId, [...(byAccount.get(sorting[id]!.accountId) ?? []), id]);
      const found: { accountId: string; notes: SpaceNote[]; tasks: SpaceTask[]; gone: string[] }[] = [];
      for (const [accountId, noteIds] of byAccount) {
        const got = await spaceOne(accountId, "SpaceNote/get", { ids: noteIds });
        const notes = got.list as SpaceNote[];
        const taskIds = notes.flatMap((n) => (n.results ?? []).flatMap((r) => (r.type === "SpaceTask" ? [r.id] : [])));
        const tasks = taskIds.length
          ? ((await spaceOne(accountId, "SpaceTask/get", { ids: taskIds })).list as SpaceTask[])
          : [];
        found.push({ accountId, notes, tasks, gone: (got.notFound as string[] | undefined) ?? [] });
      }
      return found;
    },
  });
  useEffect(() => {
    if (!data) return;
    const ui = useSpaceUi.getState();
    const done: string[] = [];
    for (const { accountId, notes, tasks, gone } of data) {
      done.push(...gone);
      for (const note of notes) {
        const watched = ui.sorting[note.id];
        if (!watched) continue;
        if (note.state === "processed") {
          done.push(note.id);
          if (watched.announce) announceSorted(accountId, note, tasks);
        } else if (note.sortError || note.state !== "inbox") {
          done.push(note.id);
          if (watched.announce && note.sortError) toast(sortErrorText(note.sortError), "info");
        }
      }
    }
    if (done.length > 0) ui.unwatchSort(done);
  }, [data]);
  // On a timer of its own: an unchanged answer (no provider leaves the note as it was) or a failing
  // query never runs the effect above again.
  const watching = ids.length > 0;
  useEffect(() => {
    if (!watching) return;
    const timer = setInterval(() => {
      const ui = useSpaceUi.getState();
      const now = Date.now();
      const old = Object.entries(ui.sorting).flatMap(([id, w]) => (now - w.since > SORT_WAIT ? [id] : []));
      if (old.length > 0) ui.unwatchSort(old);
    }, 15_000);
    return () => clearInterval(timer);
  }, [watching]);
}

/** Why the AI made nothing of a note. */
export const sortErrorText = (error: string) =>
  translate(
    ["nothingFound", "overQuota", "unavailable"].includes(error)
      ? `space.sort.error.${error}`
      : "space.sort.error.failed",
  );

/** "Made from it: task …, event" with "Undo". */
function announceSorted(accountId: string, note: SpaceNote, tasks: SpaceTask[]) {
  const labels = resultLabels(note.results ?? [], tasks, translate).filter((label) => label !== null);
  if (labels.length === 0) return;
  toast(translate("space.sort.made", { list: labels.join(", ") }), "success", undefined, {
    duration: 10_000,
    action: {
      label: translate("space.undo"),
      run: () =>
        void spaceOne(accountId, "SpaceNote/undo", { id: note.id })
          .then(() => toast(translate("space.sort.undone"), "success"))
          .catch((error) => toast(spaceErrorText(error), "error")),
    },
  });
}

/** "Reminder: …" with "Open", for 15 seconds. */
function reminderToast(reminder: SpaceReminder) {
  const message = reminder.title
    ? translate("space.reminder.toast", { title: reminder.title })
    : translate("space.reminder.title");
  toast(message, "info", undefined, {
    duration: 15_000,
    action: { label: translate("space.reminder.open"), run: () => openSpaceTask(reminder.accountId, reminder.taskId) },
  });
}

/**
 * Mount once: a reminder that rings while UwUMail is in front shows a toast that opens the task.
 * On the desktop the system notification has no click handler and the window may come to the
 * front for any reason, so reminders that rang in the background show their toasts then instead
 * of opening anything; phones open the task from the tap (launch action `space`).
 */
function useSpaceReminders() {
  useEffect(() => {
    let pending: SpaceReminder[] = [];
    const stop = backend().subscribe((event) => {
      if (event.type !== "space:changed") return;
      for (const reminder of event.reminders ?? []) {
        if (!nativeMobile && !document.hasFocus()) pending.push(reminder);
        else reminderToast(reminder);
      }
    });
    const focused = () => {
      pending.forEach(reminderToast);
      pending = [];
    };
    window.addEventListener("focus", focused);
    return () => {
      stop();
      window.removeEventListener("focus", focused);
    };
  }, []);
}

/**
 * Mount once: hands the quick capture shortcut to the shell while a mailbox has Space, sends
 * captures that waited on this device when Space is there and again every minute, follows what
 * the AI sorts and shows reminders.
 */
export function useSpaceCaptureBridge() {
  useSortWatch();
  useSpaceReminders();
  const available = useSpaceAvailable();
  const client = useQueryClient();
  useEffect(() => {
    if (!desktopPlatform || available === undefined) return;
    // A changed shortcut is set by the settings (ShortcutSetting), which say when it is taken.
    backend()
      .setCaptureShortcut(available ? useSettings.getState().captureShortcut : null)
      // Not every desktop gives global shortcuts (Wayland): no toast on every start, the settings say it.
      .catch((error) => console.warn("No quick capture shortcut", error));
  }, [available]);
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
