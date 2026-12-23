import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect } from "react";
import { create } from "zustand";
import { backend } from "@/backend/backend";
import { mobile, nativeMobile } from "@/backend/mobile";
import type {
  JournalEntry,
  SpaceBucket,
  SpaceLink,
  SpaceNote,
  SpaceReminder,
  SpaceReview,
  SpaceTask,
  SpaceYearReviewOffer,
} from "@/backend/types";
import { i18n, translate } from "@/i18n";
import { todayKey } from "@/lib/calendarDates";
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
  tasksOf,
  createdId,
  flushCaptures,
  keepCapture,
  pendingCaptures,
  queryAll,
  spaceCall,
  spaceErrorType,
  spaceOne,
  withKnownSpace,
  writeJournal,
  type SpaceArea,
  type SpaceList,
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
  /** Phones: the task list pushed over "Aufgaben" (desktop shows `area` directly). */
  tasksList: SpaceList | null;
  /** Where the pushed list was opened (Heute or Aufgaben): back returns there. */
  listFrom: SpaceArea | null;
  /** The note open in the notes area, "new" for a new one. */
  noteId: string | null;
  /** The task whose dialog is open. */
  taskId: string | null;
  /** The journal day open (`YYYY-MM-DD`); null is today. */
  journalDate: string | null;
  /** Notes the AI is sorting, by id. */
  sorting: Record<string, Sorting>;
  /** The evening review is open (`ReviewDialog`), with what the push said, if it came by push. */
  review: { pushed?: SpaceReview } | null;
  setReview: (review: { pushed?: SpaceReview } | null) => void;
  /** The year review area: the review open (a journal entry's id), else the start with these years chosen. */
  yearReview: { id: string | null; years?: number[] };
  openYearReview: (yearReview: { id: string | null; years?: number[] }) => void;
  setAccount: (accountId: string) => void;
  setArea: (area: SpaceArea) => void;
  /** Opens a task list: the area on the desktop, pushed over "Aufgaben" on a phone. */
  openList: (list: SpaceList | null) => void;
  openNote: (noteId: string | null) => void;
  openTask: (taskId: string | null) => void;
  openJournal: (date: string | null) => void;
  watchSort: (accountId: string, ids: string[], announce: boolean) => void;
  unwatchSort: (ids: string[]) => void;
}>()((set) => ({
  accountId: null,
  area: "home",
  tasksList: null,
  listFrom: null,
  noteId: null,
  taskId: null,
  journalDate: null,
  sorting: {},
  review: null,
  setReview: (review) => set({ review }),
  yearReview: { id: null },
  openYearReview: (yearReview) => set({ yearReview, area: "review", noteId: null }),
  setAccount: (accountId) => set({ accountId, noteId: null, yearReview: { id: null } }),
  setArea: (area) => set({ area, noteId: null, tasksList: null, listFrom: null }),
  openList: (tasksList) =>
    set((state) =>
      tasksList
        ? { tasksList, area: tasksList, listFrom: state.tasksList ? state.listFrom : state.area, noteId: null }
        : { tasksList, area: state.listFrom ?? state.area, listFrom: null, noteId: null },
    ),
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

/** Opens Space at the evening review, e.g. from its notification. */
export function openSpaceReview(accountId: string, pushed?: SpaceReview) {
  const ui = useUi.getState();
  ui.closeSettings();
  ui.setSection("space");
  useSpaceUi.setState({ accountId, review: { pushed } });
}

/** Opens Space's year review with `year` chosen, e.g. from December's offer. */
export function openSpaceYearReview(accountId: string, year: number) {
  const ui = useUi.getState();
  ui.closeSettings();
  ui.setSection("space");
  useSpaceUi.setState({ accountId });
  useSpaceUi.getState().openYearReview({ id: null, years: [year] });
}

/**
 * Lets the AI write a year review (`Space/review`) and opens its entry, which shows "being
 * written" until the answer comes; null when the server said no (the toast says why).
 */
export async function startYearReview(accountId: string, years: number[]): Promise<string | null> {
  try {
    const { jobId } = await spaceOne(accountId, "Space/review", { years, language: i18n.language });
    useSpaceUi.getState().openYearReview({ id: String(jobId) });
    return String(jobId);
  } catch (error) {
    const type = spaceErrorType(error);
    toast(
      translate(
        // unknownMethod: a server from before year reviews.
        ["assistUnavailable", "nothingFound", "providerFailed", "invalidArguments", "unknownMethod"].includes(type)
          ? `space.yearReview.start.${type}`
          : "space.error.generic",
      ),
      "error",
    );
    return null;
  }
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
  const queryClient = useQueryClient();
  const journal = useQuery({
    queryKey: keys.journal(accountId ?? ""),
    enabled: !!accountId,
    queryFn: () => queryAll<JournalEntry>(accountId!, "Journal", { limit: PAGE }),
  });
  const pending = (journal.data ?? []).filter((entry) => entry.review?.pending).map((entry) => entry.id);
  // A fallback for a missed push while the AI writes a year review: asks only for the pending
  // reviews and reloads the journal once one of them is done (or gone).
  useQuery({
    queryKey: [...queryKeys.space, accountId ?? "", "pendingReviews", pending],
    enabled: !!accountId && pending.length > 0,
    refetchInterval: 20_000,
    queryFn: async () => {
      const list = (await spaceOne(accountId!, "Journal/get", { ids: pending })).list as JournalEntry[];
      if (list.length < pending.length || list.some((entry) => !entry.review?.pending)) {
        await queryClient.invalidateQueries({ queryKey: keys.journal(accountId!) });
      }
      return list.length;
    },
  });
  return journal;
}

/** How a failed Space action reads. */
export function spaceErrorText(error: unknown): string {
  const type = spaceErrorType(error);
  if (type === "assistUnavailable") return translate("space.sort.error.unavailable");
  const known = ["overQuota", "invalidProperties", "alreadyExists", "connection_failed", "notFound", "forbidden"];
  return translate(known.includes(type) ? `space.error.${type}` : "space.error.generic");
}

/** The account's user settings (Space reads `space.*` from them). */
export function useSpaceSettings(accountId: string | null) {
  return useQuery({
    queryKey: [...queryKeys.space, accountId ?? "", "settings"],
    enabled: !!accountId,
    queryFn: async () => (await backend().loadUserSettings(accountId!)).values,
  });
}

/** Whether the AI sorts new captures by itself (`space.ai`, on unless switched off). */
export function useSpaceAi(accountId: string | null) {
  const { data } = useSpaceSettings(accountId);
  return { data: data ? data["space.ai"] !== false : undefined };
}

/** Writes Space settings; a failure toasts. */
export function useSaveSpaceSettings(accountId: string | null) {
  const client = useQueryClient();
  return async (values: Record<string, unknown>) => {
    if (!accountId) return;
    try {
      const saved = await backend().saveUserSettings(accountId, values);
      if (!saved.ok) throw new Error(saved.type);
    } catch {
      toast(translate("space.error.generic"), "error");
    }
    await client.invalidateQueries({ queryKey: queryKeys.space });
  };
}

/** The writing prompt of a day (`Space/prompt`), in the app's language; null when prompts are off. */
export function useSpacePrompt(accountId: string | null, date: string, enabled: boolean) {
  const language = i18n.language;
  return useQuery({
    queryKey: [...queryKeys.space, accountId ?? "", "prompt", date, language],
    enabled: !!accountId && enabled,
    staleTime: Infinity,
    queryFn: async () =>
      ((await spaceOne(accountId!, "Space/prompt", { date, language })).prompt as string | null) ?? null,
  });
}

/**
 * A journal photo as a data: URL; photos never change. Whole photos are big, so they leave memory
 * a minute after no thumbnail shows them.
 * shortcut: thumbnails load the full photo, upgrade to a scaled copy (Rust or an asset URL) if journals get heavy.
 */
export function useSpacePhoto(accountId: string, blobId: string) {
  return useQuery({
    queryKey: ["spacePhoto", accountId, blobId],
    staleTime: Infinity,
    gcTime: 60_000,
    queryFn: () => backend().spacePhoto(accountId, blobId),
  });
}

/** Tasks done lately (for the evening review), newest first. */
export function useDoneTasks(accountId: string | null, enabled: boolean) {
  return useQuery({
    queryKey: [...queryKeys.space, accountId ?? "", "done"],
    enabled: !!accountId && enabled,
    queryFn: () =>
      queryAll<SpaceTask>(accountId!, "SpaceTask", {
        filter: { done: true },
        sort: [{ property: "updatedAt", isAscending: false }],
        limit: 200,
      }),
  });
}

/** A Space item linked to something, with a line to show it by. */
export interface LinkedItem {
  type: "SpaceNote" | "Journal" | "SpaceTask";
  id: string;
  label: string;
  /** A journal entry's day. */
  date?: string;
  /** A journal entry that is a year review. */
  review?: boolean;
}

/**
 * What in Space is linked to a contact, mail, event or document (`Space/linksFor`, server ids);
 * items `/get` no longer finds are left out. Private journal entries show only their day.
 */
export function useLinkedItems(accountId: string | null, link: SpaceLink | null) {
  return useQuery({
    queryKey: [...queryKeys.space, accountId ?? "", "linksFor", link?.type, link?.id],
    enabled: !!accountId && !!link,
    // A Space change refetches it (space:changed); opening a mail again needn't.
    staleTime: 5 * 60_000,
    queryFn: async (): Promise<LinkedItem[]> => {
      const key = { contact: "contactId", email: "emailId", event: "eventId", document: "documentId" }[link!.type];
      const found = (await spaceOne(accountId!, "Space/linksFor", { [key]: link!.id })).items as {
        type: LinkedItem["type"];
        id: string;
      }[];
      if (found.length === 0) return [];
      const types = ["SpaceNote", "Journal", "SpaceTask"] as const;
      const answers = await spaceCall(
        accountId!,
        types.map((type) => [`${type}/get`, { ids: found.filter((i) => i.type === type).map((i) => i.id) }]),
      );
      const items: LinkedItem[] = [];
      answers.forEach((answer, index) => {
        for (const item of answer.list as Record<string, unknown>[]) {
          const type = types[index]!;
          const label =
            type === "SpaceTask"
              ? String(item.title || translate("space.task.untitled"))
              : type === "SpaceNote"
                ? String(item.text ?? "")
                    .split("\n")[0]!
                    .slice(0, 120)
                : item.private
                  ? translate("space.journal.private")
                  : String(item.text ?? "")
                      .split("\n")[0]!
                      .slice(0, 120);
          items.push({
            type,
            id: String(item.id),
            label,
            date: type === "Journal" ? String(item.date) : undefined,
            review: type === "Journal" && !!item.review,
          });
        }
      });
      return items;
    },
  });
}

/** Opens a linked item in Space. */
export function openLinkedItem(accountId: string, item: Pick<LinkedItem, "type" | "id" | "date" | "review">) {
  const ui = useUi.getState();
  ui.closeSettings();
  ui.setSection("space");
  const space = useSpaceUi.getState();
  space.setAccount(accountId);
  if (item.type === "SpaceTask") space.openTask(item.id);
  else if (item.review) space.openYearReview({ id: item.id });
  else if (item.type === "Journal") space.openJournal(item.date ?? null);
  else {
    space.setArea("notes");
    space.openNote(item.id);
  }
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
    updateNote: (id: string, patch: Partial<Pick<SpaceNote, "text" | "tags" | "pinned" | "state" | "links">>) =>
      set("SpaceNote", { update: { [id]: patch } }),
    /** Replaces the links of a note, entry or task. */
    setLinks: (type: "SpaceNote" | "Journal" | "SpaceTask", id: string, links: SpaceLink[]) =>
      set(type, { update: { [id]: { links } } }),
    /** Moves open tasks to tomorrow (all of today without `ids`); how many moved, null when it failed. */
    moveToTomorrow: (ids?: string[]) =>
      run(async (account) => {
        const response = await spaceOne(account, "SpaceTask/moveToTomorrow", { ids: ids ?? null });
        const count = (key: string) => Object.keys((response[key] as Record<string, unknown> | undefined) ?? {}).length;
        // Repeating tasks stay (`notMoved`): the page can't tell them apart.
        return { moved: count("moved"), notMoved: count("notMoved") };
      }),
    deleteNote: (id: string) => set("SpaceNote", { destroy: [id] }),
    deleteJournal: (id: string) => set("Journal", { destroy: [id] }),
    createTask: (fields: Partial<Pick<SpaceTask, "title" | "notes" | "due" | "bucket">>) => create("SpaceTask", fields),
    updateTask: (
      id: string,
      patch: Partial<Pick<SpaceTask, "title" | "notes" | "due" | "bucket" | "done" | "alert" | "links">>,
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

/** "What did you get done today?" with "Open", for 15 seconds. */
function reviewToast(review: SpaceReview) {
  toast(translate("space.review.title"), "info", undefined, {
    duration: 15_000,
    action: { label: translate("space.reminder.open"), run: () => openSpaceReview(review.accountId, review) },
  });
}

/** "Your year in review?" with "Open", for 15 seconds. */
function yearReviewToast(offer: SpaceYearReviewOffer) {
  toast(translate("space.yearReview.offer"), "info", undefined, {
    duration: 15_000,
    action: { label: translate("space.reminder.open"), run: () => openSpaceYearReview(offer.accountId, offer.year) },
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
 * Mount once: a reminder or the evening review that comes while UwUMail is in front shows a toast
 * that opens the task or the review; nothing takes over what is open.
 * On the desktop the system notification has no click handler and the window may come to the
 * front for any reason, so reminders that rang in the background show their toasts then instead
 * of opening anything; phones open the task from the tap (launch action `space`).
 */
function useSpaceReminders() {
  useEffect(() => {
    let pending: SpaceReminder[] = [];
    let review: SpaceReview | null = null;
    let yearReview: SpaceYearReviewOffer | null = null;
    const stop = backend().subscribe((event) => {
      if (event.type !== "space:changed") return;
      const away = !nativeMobile && !document.hasFocus();
      for (const reminder of event.reminders ?? []) {
        if (away) pending.push(reminder);
        else reminderToast(reminder);
      }
      if (event.review && away) review = event.review;
      else if (event.review) reviewToast(event.review);
      if (event.yearReview && away) yearReview = event.yearReview;
      else if (event.yearReview) yearReviewToast(event.yearReview);
    });
    const focused = () => {
      pending.forEach(reminderToast);
      pending = [];
      if (review) reviewToast(review);
      review = null;
      if (yearReview) yearReviewToast(yearReview);
      yearReview = null;
    };
    window.addEventListener("focus", focused);
    return () => {
      stop();
      window.removeEventListener("focus", focused);
    };
  }, []);
}

let taking: Promise<void> | null = null;

/**
 * Keeps what the iPhone's share sheet or shortcut saved, and only then lets the phone forget it,
 * so a page that goes away (or a full storage) in between loses nothing. One at a time, so a
 * capture isn't taken twice.
 */
function takeFromPhone(accountId: string): Promise<void> {
  taking ??= (async () => {
    try {
      const shared = await mobile.space.take();
      const kept: string[] = [];
      for (const item of shared) {
        try {
          keepCapture(accountId, item.text, `phone:${item.id}`);
          kept.push(item.id);
        } catch (error) {
          console.warn("Space left a capture on the phone for later", error);
          break;
        }
      }
      if (kept.length > 0) {
        await mobile.space.ack(kept);
        toast(translate("space.capture.fromPhone", { count: kept.length }), "success");
      }
    } catch (error) {
      console.warn("Space couldn't take the phone's captures", error);
    } finally {
      taking = null;
    }
  })();
  return taking;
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
  const accountId = useSpaceAccount();
  useEffect(() => {
    if (!available) return;
    const flush = async () => {
      // What the phone's share sheet, widget or shortcut saved joins the captures waiting here
      // first, so it isn't lost when sending fails; it goes to the mailbox Space shows.
      if (nativeMobile && accountId) await takeFromPhone(accountId);
      if (pendingCaptures().length === 0) return;
      const sent = await flushCaptures();
      if (sent > 0) void client.invalidateQueries({ queryKey: queryKeys.space });
    };
    const run = () => void flush();
    run();
    const timer = window.setInterval(run, 60_000);
    window.addEventListener("online", run);
    // Phones: back from the share sheet, widget or shortcut.
    document.addEventListener("visibilitychange", run);
    const stop = mobile.onLaunchAction(run);
    return () => {
      window.clearInterval(timer);
      window.removeEventListener("online", run);
      document.removeEventListener("visibilitychange", run);
      stop();
    };
  }, [available, accountId, client]);
  useTodayWidget(nativeMobile ? accountId : null, available);
}

/**
 * Phones: hands today's open tasks to the Space widget whenever they change. Cleared only once
 * it's known there is no Space, not while loading or offline.
 */
function useTodayWidget(accountId: string | null, available: boolean | undefined) {
  const { data: tasks } = useSpaceTasks(accountId);
  useEffect(() => {
    if (!nativeMobile || available === undefined) return;
    if (!available) {
      void mobile.space.sync(null).catch(() => undefined);
      return;
    }
    if (!accountId || !tasks) return;
    const today = tasksOf(tasks, "today")
      .slice(0, 8)
      .map((task) => task.title);
    void mobile.space.sync({ date: todayKey(), tasks: today }).catch(() => undefined);
  }, [accountId, available, tasks]);
}
