import { backend, BackendError } from "@/backend/backend";
import type { JournalEntry, NewsInvocation, SpaceBucket, SpaceLink, SpaceResult, SpaceTask } from "@/backend/types";
import { addDays, todayKey, type DateKey } from "@/lib/calendarDates";

/** What the Space view shows: the Heute overview, the inbox, a task bucket, the planner, the journal, the year review or the notes. */
export type SpaceArea =
  | "home"
  | "inbox"
  | "today"
  | "soon"
  | "planned"
  | "someday"
  | "planner"
  | "journal"
  | "review"
  | "notes"
  | "processed";
export const TASK_BUCKETS: SpaceBucket[] = ["today", "soon", "planned", "someday"];
/** The four areas the phone's segments and the sidebar's top rows switch between. */
export const TOP_AREAS = ["home", "tasks", "notes", "journal"] as const;
export type SpaceTop = (typeof TOP_AREAS)[number];
/** The lists under "Aufgaben": the inbox first, then the buckets. */
export const TASK_AREAS = ["inbox", ...TASK_BUCKETS] as const satisfies readonly SpaceArea[];
export type SpaceList = (typeof TASK_AREAS)[number];
/** Pages under "Mehr": pushed over Heute on a phone. */
export const MORE_AREAS = ["planner", "review", "processed"] as const satisfies readonly SpaceArea[];

/** The top area an area belongs to; null for the "Mehr" pages. */
export const topOf = (area: SpaceArea): SpaceTop | null =>
  area === "home" || area === "notes" || area === "journal"
    ? area
    : (TASK_AREAS as readonly string[]).includes(area)
      ? "tasks"
      : null;

/** The server's limits (`urn:uwumail:jmap:space`); it checks them too. */
export const MAX_TEXT = 100_000;
export const MAX_TITLE = 1000;
/** Ids one `/get` asks for at most (the server's `maxObjectsInGet` is 500). */
const GET_CHUNK = 500;
/** Calls in one request at most (the app sends 16). */
const MAX_CALLS = 16;

/** A JMAP error a Space method answered with (`type`, e.g. `invalidProperties`), or a refused set. */
export class SpaceError extends Error {
  constructor(
    readonly type: string,
    readonly details: Record<string, unknown> = {},
  ) {
    super(typeof details.description === "string" ? details.description : type);
  }
}

/** Runs Space methods in one request; an `error` answer throws. */
export async function spaceCall(accountId: string, calls: NewsInvocation[]): Promise<Record<string, unknown>[]> {
  const responses = await backend().spaceCall(accountId, calls);
  return responses.map(([name, args]) => {
    if (name === "error") throw new SpaceError(String(args.type ?? "serverFail"), args);
    return args;
  });
}

export async function spaceOne(accountId: string, name: string, args: Record<string, unknown> = {}) {
  const [response] = await spaceCall(accountId, [[name, args]]);
  if (!response) throw new SpaceError("serverFail");
  return response;
}

/** The objects of a `/query`, in its order, fetched 500 at a time. */
export async function queryAll<T extends { id: string }>(
  accountId: string,
  type: "SpaceNote" | "Journal" | "SpaceTask",
  query: Record<string, unknown>,
): Promise<T[]> {
  const ids = (await spaceOne(accountId, `${type}/query`, query)).ids as string[];
  const calls: NewsInvocation[] = [];
  for (let at = 0; at < ids.length; at += GET_CHUNK)
    calls.push([`${type}/get`, { ids: ids.slice(at, at + GET_CHUNK) }]);
  const byId = new Map<string, T>();
  for (let at = 0; at < calls.length; at += MAX_CALLS) {
    for (const response of await spaceCall(accountId, calls.slice(at, at + MAX_CALLS))) {
      for (const item of response.list as T[]) byId.set(item.id, item);
    }
  }
  return ids.map((id) => byId.get(id)).filter((item): item is T => !!item);
}

/** The id the server gave a create, or its refusal as an error. */
export function createdId(response: Record<string, unknown>, key: string): string {
  const refused = (response.notCreated as Record<string, Record<string, unknown>> | undefined)?.[key];
  if (refused) throw new SpaceError(String(refused.type ?? "invalidProperties"), refused);
  const created = (response.created as Record<string, { id: string }> | undefined)?.[key];
  if (!created) throw new SpaceError("serverFail");
  return created.id;
}

/** The first `notUpdated` or `notDestroyed` of a `/set` answer as an error. */
export function checkSet(response: Record<string, unknown>) {
  for (const key of ["notUpdated", "notDestroyed"]) {
    const refused = Object.values((response[key] ?? {}) as Record<string, Record<string, unknown>>)[0];
    if (refused) throw new SpaceError(String(refused.type ?? "invalidProperties"), refused);
  }
}

/**
 * Writes a day's journal entry: a change, or a new one. When another device made the day first
 * (`alreadyExists`), this text goes below its text (`before` is that text plus the blank line), and
 * photos and links join its own: a list sent alone would delete the other device's photos.
 * `photos` is the server's list after the write (it answers uploads with its own blob ids).
 */
export async function writeJournal(
  accountId: string,
  date: string,
  entryId: string | undefined,
  patch: Partial<JournalEntry>,
): Promise<{ id: string; before?: string; photos?: string[] }> {
  const photosOf = (response: Record<string, unknown>, key: string) =>
    (response[key] as Record<string, Partial<JournalEntry> | null> | undefined)?.[key === "created" ? "c" : id]?.photos;
  let id = entryId ?? "";
  const update = async (fields: Partial<JournalEntry>) => {
    const response = await spaceOne(accountId, "Journal/set", { update: { [id]: fields } });
    checkSet(response);
    return photosOf(response, "updated");
  };
  if (entryId) return { id, photos: await update(patch) };
  try {
    const fields = { date, text: "", private: false, ...patch };
    const response = await spaceOne(accountId, "Journal/set", { create: { c: fields } });
    id = createdId(response, "c");
    return { id, photos: photosOf(response, "created") };
  } catch (error) {
    const existing = error instanceof SpaceError && error.type === "alreadyExists" ? error.details.existingId : null;
    if (typeof existing !== "string") throw error;
    id = existing;
    const have = ((await spaceOne(accountId, "Journal/get", { ids: [existing] })).list as JournalEntry[])[0];
    const before = have?.text ? `${have.text}\n\n` : "";
    const merged: Partial<JournalEntry> = { ...patch };
    if (patch.text !== undefined) merged.text = before + patch.text;
    if (patch.photos) merged.photos = [...new Set([...(have?.photos ?? []), ...patch.photos])];
    if (patch.links) merged.links = patch.links.reduce(withLink, have?.links ?? []);
    if (have?.mood != null && patch.mood == null) delete merged.mood;
    if (have?.prompt) delete merged.prompt;
    return { id, before, photos: await update(merged) };
  }
}

/** Whether the failure means the server wasn't reached (then a capture waits on this device). */
export const unreachable = (error: unknown) => error instanceof BackendError && error.code === "connection_failed";

/** The day of a task's due (`YYYY-MM-DD`), or null. */
export const dueDay = (task: Pick<SpaceTask, "due">): DateKey | null => task.due?.slice(0, 10) ?? null;

/** Open tasks of a bucket in the server's order (`order`, then title); the planner sorts by due itself. */
export function tasksOf(tasks: SpaceTask[], bucket: SpaceBucket): SpaceTask[] {
  return tasks
    .filter((task) => !task.done && task.bucket === bucket)
    .sort(
      (a, b) =>
        (a.order ?? Number.MAX_SAFE_INTEGER) - (b.order ?? Number.MAX_SAFE_INTEGER) ||
        (dueDay(a) ?? "").localeCompare(dueDay(b) ?? "") ||
        a.title.localeCompare(b.title),
    );
}

const dueRank = (task: SpaceTask) => dueDay(task) ?? task.alert?.slice(0, 10) ?? "9999";

/**
 * "Heute fällig": open tasks for today, due today or before, or with a reminder today; overdue first,
 * then by day, then by the time of the reminder or due.
 */
export function dueToday(tasks: SpaceTask[], today: DateKey = todayKey()): SpaceTask[] {
  return tasks
    .filter((task) => {
      if (task.done) return false;
      const day = dueDay(task);
      return task.bucket === "today" || (day !== null && day <= today) || task.alert?.slice(0, 10) === today;
    })
    .sort(
      (a, b) =>
        dueRank(a).localeCompare(dueRank(b)) ||
        (a.alert ?? a.due ?? "").localeCompare(b.alert ?? b.due ?? "") ||
        (a.order ?? Number.MAX_SAFE_INTEGER) - (b.order ?? Number.MAX_SAFE_INTEGER) ||
        a.title.localeCompare(b.title),
    );
}

/** Open tasks due in the `days` days after today (tomorrow on), by due. */
export function upcoming(tasks: SpaceTask[], today: DateKey = todayKey(), days = 7): SpaceTask[] {
  const last = addDays(today, days);
  return tasks
    .filter((task) => {
      const day = dueDay(task);
      return !task.done && day !== null && day > today && day <= last;
    })
    .sort((a, b) => (a.due ?? "").localeCompare(b.due ?? "") || a.title.localeCompare(b.title));
}

/** The seven days of the week `offset` weeks from this one, starting Monday. */
export function weekDays(offset: number, today: DateKey = todayKey()): DateKey[] {
  const weekday = (new Date(`${today}T12:00:00`).getDay() + 6) % 7;
  const monday = addDays(today, offset * 7 - weekday);
  return Array.from({ length: 7 }, (_, i) => addDays(monday, i));
}

/** Tags typed with commas or spaces, as the server keeps them (trimmed, no doubles, no `#`). */
export function splitTags(text: string): string[] {
  return [
    ...new Set(
      text
        .split(/[,\s]+/)
        .map((tag) => tag.replace(/^#/, "").trim())
        .filter(Boolean),
    ),
  ];
}

// ------------------------------------------------------------------ captures waiting offline

const PENDING_KEY = "uwumail.space.pending";

export interface PendingCapture {
  accountId: string;
  text: string;
  at: string;
  /** Tells apart two same texts kept at once; missing in captures kept before it was added. */
  id?: string;
}

export function pendingCaptures(): PendingCapture[] {
  try {
    const stored = JSON.parse(localStorage.getItem(PENDING_KEY) ?? "[]") as unknown;
    return Array.isArray(stored)
      ? stored.filter(
          (p): p is PendingCapture =>
            !!p && typeof p.accountId === "string" && typeof p.text === "string" && typeof p.at === "string",
        )
      : [];
  } catch {
    return [];
  }
}

function savePending(list: PendingCapture[]) {
  if (list.length > 0) localStorage.setItem(PENDING_KEY, JSON.stringify(list));
  else localStorage.removeItem(PENDING_KEY);
}

/**
 * Stores the text as a note in the Space inbox. When the server can't be reached it waits on this
 * device and goes out with the next `flushCaptures`; returns the note's id when it reached the server.
 */
export async function capture(accountId: string, text: string): Promise<string | null> {
  try {
    return String((await spaceOne(accountId, "Space/capture", { text })).id ?? "") || null;
  } catch (error) {
    if (!unreachable(error)) throw error;
    keepCapture(accountId, text);
    return null;
  }
}

/**
 * Keeps a capture on this device; it goes out with the next `flushCaptures`. Keeping the same `id`
 * again changes nothing. Throws when the device's storage is full.
 */
export function keepCapture(accountId: string, text: string, id: string = crypto.randomUUID()) {
  const pending = pendingCaptures();
  if (pending.some((p) => p.id === id)) return;
  savePending([...pending, { accountId, text, at: new Date().toISOString(), id }]);
}

const sameCapture = (a: PendingCapture, b: PendingCapture) =>
  a.id || b.id ? a.id === b.id : a.at === b.at && a.text === b.text;

let flushing: Promise<number> | null = null;

/**
 * Whether the server turned down this one capture for good (or its mailbox is gone): only then is
 * a waiting capture dropped. Sign-in trouble, Space switched off or a full quota keep it.
 */
const refusedForGood = (error: unknown) =>
  (error instanceof SpaceError && (error.type === "invalidArguments" || error.type === "invalidProperties")) ||
  (error instanceof BackendError && error.code === "not_found");

/**
 * Sends the captures waiting on this device, oldest first; returns how many went out. Stops at the
 * first that can't reach its server; one the server refuses for good is dropped, others stay.
 */
export function flushCaptures(): Promise<number> {
  flushing ??= (async () => {
    let sent = 0;
    try {
      for (const item of pendingCaptures()) {
        try {
          await spaceOne(item.accountId, "Space/capture", { text: item.text });
          sent++;
        } catch (error) {
          if (unreachable(error)) break;
          if (!refusedForGood(error)) {
            console.warn("Space keeps a waiting capture for later", error);
            continue;
          }
          console.warn("Space dropped a waiting capture the server refused", error);
        }
        savePending(pendingCaptures().filter((p) => !sameCapture(p, item)));
      }
    } finally {
      flushing = null;
    }
    return sent;
  })();
  return flushing;
}

// ------------------------------------------------------------------ drafts not written yet

const DRAFTS_KEY = "uwumail.space.drafts";

function drafts(): Record<string, string> {
  try {
    const stored = JSON.parse(localStorage.getItem(DRAFTS_KEY) ?? "{}") as unknown;
    return stored && typeof stored === "object" && !Array.isArray(stored) ? (stored as Record<string, string>) : {};
  } catch {
    return {};
  }
}

/** Text an editor couldn't write (offline, full quota), by `account:kind:id`; it comes back when the editor opens. */
export const draftOf = (key: string): string | undefined => drafts()[key];

export function setDraft(key: string, text: string | null) {
  const all = drafts();
  if (text === null) delete all[key];
  else all[key] = text;
  if (Object.keys(all).length > 0) localStorage.setItem(DRAFTS_KEY, JSON.stringify(all));
  else localStorage.removeItem(DRAFTS_KEY);
}

/** A removed mailbox takes its waiting captures, drafts and remembered Space with it. */
export function forgetSpace(accountIds: string[]) {
  const gone = new Set(accountIds);
  savePending(pendingCaptures().filter((p) => !gone.has(p.accountId)));
  for (const key of Object.keys(drafts())) if (gone.has(key.split(":")[0]!)) setDraft(key, null);
  rememberSpaceAccounts(knownSpaceAccounts().filter((id) => !gone.has(id)));
}

// ------------------------------------------------------------------ mailboxes with Space

const ACCOUNTS_KEY = "uwumail.space.accounts";

export function knownSpaceAccounts(): string[] {
  try {
    const stored = JSON.parse(localStorage.getItem(ACCOUNTS_KEY) ?? "[]") as unknown;
    return Array.isArray(stored) ? stored.filter((id): id is string => typeof id === "string") : [];
  } catch {
    return [];
  }
}

function rememberSpaceAccounts(ids: string[]) {
  localStorage.setItem(ACCOUNTS_KEY, JSON.stringify(ids));
}

/**
 * The mailboxes with Space: the ones the servers say have it, plus the ones that had it last time
 * while their server can't be reached (so capture works when the app starts offline).
 */
export function withKnownSpace<T extends { accountId: string; offline?: boolean }>(accounts: T[]): T[] {
  const known = new Set(knownSpaceAccounts());
  const list = accounts.filter((a) => !a.offline || known.has(a.accountId));
  rememberSpaceAccounts(list.map((a) => a.accountId));
  return list;
}

// ------------------------------------------------------------------ tasks

/**
 * The bucket a task edit sends, or undefined to leave it to the server. A due day by today reads
 * as today whatever is sent; inbox and planned follow from the due day, so they are only sent to
 * take away a kept bucket (soon, someday, or today without a due by today). Leaving it out avoids
 * a refusal when this device's day and the account's time zone disagree around midnight.
 */
export function bucketToSend(
  task: Pick<SpaceTask, "due" | "bucket">,
  due: string | null,
  chosen: SpaceBucket,
  today: DateKey = todayKey(),
): SpaceBucket | undefined {
  const day = due?.slice(0, 10);
  if (day && day <= today) return undefined;
  if (chosen === "today" || chosen === "soon" || chosen === "someday")
    return chosen === task.bucket ? undefined : chosen;
  const was = dueDay(task);
  const kept =
    task.bucket === "soon" || task.bucket === "someday" || (task.bucket === "today" && !(was && was <= today));
  return kept ? (due ? "planned" : "inbox") : undefined;
}

/** How a Space error reads, by its type; `null` for the generic one. */
export const spaceErrorType = (error: unknown) =>
  error instanceof SpaceError ? error.type : error instanceof BackendError ? error.code : "internal";

/** Today plus `days`, for "move to tomorrow" and the like. */
export const dayFromToday = (days: number) => addDays(todayKey(), days);

// ------------------------------------------------------------------ what the AI made

/**
 * What the AI made of a note, one short line each ("Task “…”", "Event"); null for a kind this app
 * doesn't know yet. Tasks are named by their title where `tasks` has them.
 */
export function resultLabels(
  results: SpaceResult[],
  tasks: Pick<SpaceTask, "id" | "title">[],
  t: (key: string, options?: Record<string, unknown>) => string,
): (string | null)[] {
  return results.map((result) => {
    switch (result.type) {
      case "SpaceTask": {
        const title = tasks.find((task) => task.id === result.id)?.title;
        return title ? t("space.result.task", { title }) : t("space.result.taskUntitled");
      }
      case "CalendarEvent":
        return t("space.result.event");
      case "EventSuggestion":
        return t("space.result.suggestion", { title: result.title });
      case "SpaceNote":
        return t("space.result.note");
      case "Journal":
        return t("space.result.journal");
      default:
        return null;
    }
  });
}

// ------------------------------------------------------------------ settings and presets

export type SpaceSettingKey =
  | "space.ai"
  | "space.journal.mood"
  | "space.journal.photos"
  | "space.journal.prompts"
  | "space.journal.review"
  | "space.review.december";
export const REVIEW_TIME = "space.journal.reviewTime";

/**
 * Space's area presets `off`, `balanced`, `on`, as the server's table has them (UwUMail-Server
 * docs/jmap-settings.md); unset keys read as `balanced`. The review time is in no preset.
 */
export const SPACE_PRESETS: readonly (readonly [SpaceSettingKey, readonly [unknown, unknown, unknown]])[] = [
  ["space.ai", [false, true, true]],
  ["space.journal.mood", [false, true, true]],
  ["space.journal.photos", [false, true, true]],
  ["space.journal.prompts", ["off", "list", "ai"]],
  ["space.journal.review", [false, false, true]],
  ["space.review.december", [false, true, true]],
];
const PRESETS = ["off", "balanced", "on"] as const;
export type SpacePreset = (typeof PRESETS)[number];

/** A Space setting's value, its balanced default when unset. */
export function spaceSetting(values: Record<string, unknown>, key: SpaceSettingKey): unknown {
  const row = SPACE_PRESETS.find(([name]) => name === key)!;
  return key in values && values[key] !== null ? values[key] : row[1][1];
}

/** The preset these settings match, or `custom`. */
export function spacePreset(values: Record<string, unknown>): SpacePreset | "custom" {
  const index = PRESETS.findIndex((_, i) => SPACE_PRESETS.every(([key, row]) => spaceSetting(values, key) === row[i]));
  return index < 0 ? "custom" : PRESETS[index]!;
}

/** What choosing a preset writes, in one call. */
export function spacePresetWrites(preset: SpacePreset): Record<string, unknown> {
  const index = PRESETS.indexOf(preset);
  return Object.fromEntries(SPACE_PRESETS.map(([key, row]) => [key, row[index]]));
}

// ------------------------------------------------------------------ links

/** The moods of the journal, 1 (bad) to 5 (great). */
export const MOODS = ["😞", "🙁", "😐", "🙂", "😄"] as const;

/** A UwUDocs document as Space links it (`document` links name `source/docId`). */
export const documentLinkId = (docId: string) => `uwudocs/${docId}`;

/** The server's id of an app id `<prefix><server id>` (contacts, events), or null for another mailbox's. */
export const serverIdOf = (appId: string, prefix: string) =>
  appId.startsWith(prefix) && appId.length > prefix.length ? appId.slice(prefix.length) : null;

/** `links` with one more (a doubled one stays once, as the server keeps them). */
export const withLink = (links: SpaceLink[] | undefined, link: SpaceLink): SpaceLink[] => [
  ...(links ?? []).filter((l) => l.type !== link.type || l.id !== link.id),
  link,
];

export const withoutLink = (links: SpaceLink[] | undefined, link: SpaceLink): SpaceLink[] =>
  (links ?? []).filter((l) => l.type !== link.type || l.id !== link.id);

/** The years a year review may look back on: this one and the four before (the server takes 1 to 5). */
export const reviewYears = (now = new Date()) => Array.from({ length: 5 }, (_, i) => now.getFullYear() - i);

/** The years of a year review in order, for "Rückblick 2025, 2026". */
export const yearsLabel = (years: number[]) => [...years].sort((a, b) => a - b).join(", ");

/** The journal's own entries, without year reviews (which may share a day with one). */
export const daysOnly = (journal: JournalEntry[]) => journal.filter((entry) => !entry.review);

/** The tasks of a review: done on `date` (by `completedAt` in this device's day) and still open in today. */
export function reviewOf(done: SpaceTask[], open: SpaceTask[], date: DateKey) {
  return {
    done: done.filter((task) => task.done && task.completedAt && todayKey(new Date(task.completedAt)) === date),
    left: tasksOf(open, "today"),
  };
}
