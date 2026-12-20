import { backend, BackendError } from "@/backend/backend";
import type { NewsInvocation, SpaceBucket, SpaceTask } from "@/backend/types";
import { addDays, todayKey, type DateKey } from "@/lib/calendarDates";

/** What the Space view shows: the inbox, a task bucket, the planner, the journal or the notes. */
export type SpaceArea = "inbox" | "today" | "soon" | "planned" | "someday" | "planner" | "journal" | "notes";
export const TASK_BUCKETS: SpaceBucket[] = ["today", "soon", "planned", "someday"];
export const AREAS: SpaceArea[] = ["inbox", "today", "soon", "planned", "someday", "planner", "journal", "notes"];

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
 * device and goes out with the next `flushCaptures`; returns whether it reached the server.
 */
export async function capture(accountId: string, text: string): Promise<boolean> {
  try {
    await spaceOne(accountId, "Space/capture", { text });
    return true;
  } catch (error) {
    if (!unreachable(error)) throw error;
    savePending([...pendingCaptures(), { accountId, text, at: new Date().toISOString() }]);
    return false;
  }
}

let flushing: Promise<number> | null = null;

/**
 * Sends the captures waiting on this device, oldest first; returns how many went out. Stops at the
 * first that can't reach its server; one the server refuses is dropped (it never would take it).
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
          console.warn("Space dropped a waiting capture the server refused", error);
        }
        savePending(pendingCaptures().filter((p) => p.at !== item.at || p.text !== item.text));
      }
    } finally {
      flushing = null;
    }
    return sent;
  })();
  return flushing;
}

/** How a Space error reads, by its type; `null` for the generic one. */
export const spaceErrorType = (error: unknown) =>
  error instanceof SpaceError ? error.type : error instanceof BackendError ? error.code : "internal";

/** Today plus `days`, for "move to tomorrow" and the like. */
export const dayFromToday = (days: number) => addDays(todayKey(), days);
