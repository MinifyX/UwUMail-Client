// What the phone apps' own pieces need (plan prm-channels §7, §9.3): the contacts for the iOS
// shortcuts and widget, the "Wie war …?" notifications after a meeting, the Android call log.
// Pure functions here; the hook that sends and takes is usePrmNative.ts.

import type { PrmChannel } from "@/backend/prmChannels";
import type { CalendarOccurrence, ContactRecord } from "@/backend/types";

export interface NativeContact {
  id: string;
  name: string;
}

/** A notification "Wie war …?" the phone shows at `at` (event end + 15 minutes). */
export interface NativeMeeting {
  /** Stable per occurrence, so a resync replaces instead of doubling it. */
  key: string;
  contactId: string;
  /** "YYYY-MM-DD" of the meeting: the day the check-in is for. */
  date: string;
  /** The event's title, for the activity entry. */
  title: string;
  /** Whether the meeting is a contact's activity already (then no second activity is written). */
  fromEntry: boolean;
  at: string;
  /** The notification's text, already translated. */
  heading: string;
  body: string;
}

/** What the app hands to the phone: kept in the app group (iOS) or the app's files (Android). */
export interface NativeSnapshot {
  accountId: string;
  contacts: NativeContact[];
  /** The people the widget and "Gerade gesprochen" offer first (at most 4). */
  top: NativeContact[];
  channels: NativeContact[];
  meetings: NativeMeeting[];
  chatImport: boolean;
  labels: Record<"good" | "note" | "voice" | "missed" | "notePlaceholder" | "importTitle", string>;
}

/** What the phone collected while the page wasn't running (widget, shortcuts, notification actions). */
export type NativeQueued =
  | { kind: "checkIn"; accountId: string; contactId: string; channelId?: string | null; date: string }
  | {
      kind: "meeting";
      accountId: string;
      contactId: string;
      date: string;
      title: string;
      fromEntry: boolean;
      result: "good" | "missed";
      note?: string | null;
    }
  /** A chat export shared to UwUMail (the iOS share extension). */
  | { kind: "import"; filename: string; data: string };

/** A call from the Android call log, as `Prm/callLog` takes it. */
export interface NativeCall {
  number: string;
  direction: "in" | "out";
  startedAt: string;
  durationSeconds: number;
}

const MAX_CONTACTS = 500;
const TOP = 4;
const MEETING_DAYS = 7;
const AFTER_MEETING_MS = 15 * 60 * 1000;

const people = (contacts: ContactRecord[], accountId: string) =>
  contacts.filter((c) => c.accountId === accountId && !c.isGroup && !c.prm?.archived && c.displayName.trim());

const named = (c: ContactRecord): NativeContact => ({ id: c.id, name: c.displayName.trim() });

/**
 * The people the shortcuts may name (alphabetical, capped), and the four offered first: favorites,
 * then those with a stay-in-touch rhythm, each by the most recent contact.
 * shortcut: "most frequent" is approximated by favorite + rhythm + last contact; count signals
 * once PrmSignal/query can answer counts for many cards in one call.
 */
export function nativeContacts(contacts: ContactRecord[], accountId: string) {
  const mine = people(contacts, accountId);
  const all = [...mine].sort((a, b) => a.displayName.localeCompare(b.displayName)).slice(0, MAX_CONTACTS);
  const score = (c: ContactRecord) => (c.prm?.favorite ? 2 : 0) + (c.prm?.stayInTouchDays ? 1 : 0);
  const top = [...mine]
    .sort(
      (a, b) => score(b) - score(a) || (b.prm?.lastContact?.date ?? "").localeCompare(a.prm?.lastContact?.date ?? ""),
    )
    .slice(0, TOP);
  return { contacts: all.map(named), top: top.map(named) };
}

/** The channels a shortcut can name: the person's own ones. */
export const nativeChannels = (channels: PrmChannel[]): NativeContact[] =>
  channels.filter((c) => c.kind === "custom").map((c) => ({ id: c.id, name: c.name }));

/**
 * Meetings with a contact that end within the next days and haven't ended more than 15 minutes
 * ago: a contact's activity in the calendar, or an event a contact takes part in (by e-mail).
 */
export function upcomingMeetings(
  occurrences: CalendarOccurrence[],
  contacts: ContactRecord[],
  accountId: string,
  now: Date,
  text: (name: string, title: string) => { heading: string; body: string },
): NativeMeeting[] {
  const mine = people(contacts, accountId);
  const byEmail = new Map<string, ContactRecord>();
  for (const c of mine) for (const e of c.emails) byEmail.set(e.address.toLowerCase(), c);
  const byId = new Map(mine.map((c) => [c.id, c]));
  const until = now.getTime() + MEETING_DAYS * 86_400_000;
  const out: NativeMeeting[] = [];
  for (const o of occurrences) {
    if (o.allDay || o.birthday) continue;
    const at = new Date(o.end).getTime() + AFTER_MEETING_MS;
    if (!Number.isFinite(at) || at <= now.getTime() || at > until) continue;
    const fromEntry = o.prm?.kind === "activity";
    const contact = fromEntry
      ? byId.get(o.prm!.contactId ?? "")
      : (o.participants ?? []).map((p) => byEmail.get(p.email)).find((c) => c !== undefined);
    if (!contact) continue;
    const title = o.title.trim();
    out.push({
      key: `${o.accountId}:${o.id}`,
      contactId: contact.id,
      date: o.start.slice(0, 10),
      title,
      fromEntry,
      at: new Date(at).toISOString(),
      ...text(contact.displayName.trim(), title),
    });
  }
  return out.sort((a, b) => a.at.localeCompare(b.at));
}

/** The comparable part of a phone number: its digits, the last nine (ignores country and trunk prefixes). */
export function phoneKey(number: string): string | null {
  const digits = number.replace(/\D/g, "");
  return digits.length >= 6 ? digits.slice(-9) : null;
}

/** Only calls with a number of a card or a handle leave the phone (§7). */
export function matchingCalls(calls: NativeCall[], numbers: Iterable<string>): NativeCall[] {
  const known = new Set<string>();
  for (const n of numbers) {
    const key = phoneKey(n);
    if (key) known.add(key);
  }
  return calls.filter((call) => {
    const key = phoneKey(call.number);
    return key !== null && known.has(key);
  });
}

/** Whether a queued item is one the page can use: a check-in, a meeting answer or an import. */
export function validQueued(item: unknown): item is NativeQueued {
  if (typeof item !== "object" || item === null) return false;
  const i = item as Record<string, unknown>;
  const day = (v: unknown) => typeof v === "string" && /^\d{4}-\d{2}-\d{2}$/.test(v);
  const id = (v: unknown) => typeof v === "string" && v.length > 0 && v.length <= 255;
  if (i.kind === "checkIn") return id(i.accountId) && id(i.contactId) && day(i.date);
  if (i.kind === "meeting")
    return id(i.accountId) && id(i.contactId) && day(i.date) && (i.result === "good" || i.result === "missed");
  if (i.kind === "import") return typeof i.filename === "string" && typeof i.data === "string";
  return false;
}
