/**
 * Entries on contacts of a UwUMail server (`ContactEntry`, `urn:uwumail:jmap:prm`) as the app shows
 * and writes them; the engine turns ids and sends them. The private card properties live in
 * contacts.ts. Kept like the webmail's src/backend/jmap/prm.ts; contract: UwUMail-Server
 * docs/plans/prm.md.
 */

import {
  LIFE_CATEGORIES,
  PET_SPECIES,
  RELATIONS,
  type ContactEntry,
  type ContactEntryInput,
  type ContactEntryKind,
  type Money,
} from "./types";

type Json = Record<string, unknown>;

export const ENTRY_KINDS: readonly ContactEntryKind[] = [
  "note",
  "relationship",
  "pet",
  "lifeEvent",
  "activity",
  "reminder",
  "task",
  "gift",
  "debt",
];

const isObject = (value: unknown): value is Json =>
  typeof value === "object" && value !== null && !Array.isArray(value);
const textOrNull = (value: unknown): string | null => (typeof value === "string" && value ? value : null);
const oneOf = <T extends string>(list: readonly T[], value: unknown, fallback: T): T =>
  list.includes(value as T) ? (value as T) : fallback;

function money(value: unknown): Money | null {
  if (!isObject(value) || typeof value.amount !== "string" || typeof value.currency !== "string") return null;
  return { amount: value.amount, currency: value.currency };
}

/** An entry from the server; null for a kind this webmail doesn't know (a newer server). */
export function toContactEntry(raw: Json): ContactEntry | null {
  const kind = raw.kind as ContactEntryKind;
  if (!ENTRY_KINDS.includes(kind) || typeof raw.id !== "string") return null;
  const common = {
    id: raw.id,
    contactIds: Array.isArray(raw.contactIds)
      ? raw.contactIds.filter((id): id is string => typeof id === "string")
      : [],
    title: textOrNull(raw.title),
    text: textOrNull(raw.text),
    date: textOrNull(raw.date),
    createdAt: typeof raw.createdAt === "string" ? raw.createdAt : "",
    updatedAt: typeof raw.updatedAt === "string" ? raw.updatedAt : "",
  };
  switch (kind) {
    case "note":
      return { ...common, kind, pinned: raw.pinned === true };
    case "relationship":
      return {
        ...common,
        kind,
        relation: oneOf(RELATIONS, raw.relation, "other"),
        relatedContactId: textOrNull(raw.relatedContactId),
        name: textOrNull(raw.name),
        label: textOrNull(raw.label),
        pairId: textOrNull(raw.pairId),
      };
    case "pet":
      return {
        ...common,
        kind,
        name: typeof raw.name === "string" ? raw.name : "",
        species: oneOf(PET_SPECIES, raw.species, "other"),
      };
    case "lifeEvent":
      return { ...common, kind, category: oneOf(LIFE_CATEGORIES, raw.category, "other") };
    case "activity":
      return {
        ...common,
        kind,
        time: textOrNull(raw.time),
        durationMinutes: typeof raw.durationMinutes === "number" ? raw.durationMinutes : null,
      };
    case "reminder": {
      const repeat = isObject(raw.repeat) ? raw.repeat : null;
      return {
        ...common,
        kind,
        time: textOrNull(raw.time),
        repeat:
          repeat &&
          ["week", "month", "year"].includes(repeat.frequency as string) &&
          typeof repeat.interval === "number"
            ? { frequency: repeat.frequency as "week" | "month" | "year", interval: repeat.interval }
            : null,
        emailAlert: raw.emailAlert === true,
      };
    }
    case "task":
      return { ...common, kind, done: raw.done === true, doneAt: textOrNull(raw.doneAt) };
    case "gift":
      return {
        ...common,
        kind,
        direction: oneOf(["idea", "given", "received"] as const, raw.direction, "idea"),
        url: textOrNull(raw.url),
        price: money(raw.price),
        occasion: textOrNull(raw.occasion),
      };
    case "debt": {
      const amount = money(raw.amount);
      if (!amount) return null;
      return {
        ...common,
        kind,
        direction: oneOf(["iOwe", "owesMe"] as const, raw.direction, "owesMe"),
        amount,
        settled: raw.settled === true,
        settledAt: textOrNull(raw.settledAt),
      };
    }
  }
}

/** Set by the server, never sent. */
const SERVER_SET = new Set(["id", "createdAt", "updatedAt", "pairId", "calendarEventId", "doneAt", "settledAt"]);

const trimmed = (value: unknown): unknown => (typeof value === "string" ? value.trim() || null : value);

/** The entry as `ContactEntry/set` creates it. */
export function entryCreate(input: ContactEntryInput): Json {
  return Object.fromEntries(
    Object.entries(input)
      .filter(([key]) => !SERVER_SET.has(key))
      .map(([key, value]) => [key, key === "kind" || key === "contactIds" ? value : trimmed(value)]),
  );
}

/**
 * The patch from `before` to `input`: only what changed, without what can't change (the kind, the
 * contacts of a relationship, and who a paired relationship points to).
 */
export function entryPatch(before: ContactEntry, input: ContactEntryInput): Json {
  const fixed = new Set(["kind"]);
  if (before.kind === "relationship") {
    fixed.add("contactIds");
    if (before.pairId) {
      fixed.add("relatedContactId");
      fixed.add("name");
    }
  }
  const wanted = entryCreate(input);
  const old = before as unknown as Json;
  return Object.fromEntries(
    Object.entries(wanted).filter(
      ([key, value]) => !fixed.has(key) && JSON.stringify(value ?? null) !== JSON.stringify(old[key] ?? null),
    ),
  );
}
