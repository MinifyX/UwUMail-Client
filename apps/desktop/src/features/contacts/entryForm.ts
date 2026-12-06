/** The entry sheet's form: one flat set of text fields for every kind, and the checks of §5/§9. */

import {
  LIFE_CATEGORIES,
  PET_SPECIES,
  RELATIONS,
  type ContactEntry,
  type ContactEntryInput,
  type ContactEntryKind,
  type RepeatFrequency,
} from "@/backend/types";
import { parseAmount } from "./prm";

export interface EntryForm {
  title: string;
  text: string;
  date: string;
  time: string;
  duration: string;
  relation: string;
  /** A card the relationship points to; "" for a person known by name only. */
  related: string;
  name: string;
  label: string;
  species: string;
  category: string;
  /** "" for no repeat. */
  frequency: "" | RepeatFrequency;
  interval: string;
  emailAlert: boolean;
  pinned: boolean;
  done: boolean;
  direction: string;
  url: string;
  amount: string;
  currency: string;
  occasion: string;
  settled: boolean;
}

export type EntryField = keyof EntryForm;
/** The fields with a problem, each with the key of its message. */
export type EntryErrors = Partial<Record<EntryField, string>>;

export const LIMITS = { title: 200, note: 10_000, text: 2_000, label: 100, url: 2_000 } as const;

/** What the sheet starts with: the entry's values, or a new one's defaults. */
export function formFrom(
  kind: ContactEntryKind,
  entry: ContactEntry | undefined,
  today: string,
  currency: string,
): EntryForm {
  const form: EntryForm = {
    title: entry?.title ?? "",
    text: entry?.text ?? "",
    date: entry?.date ?? (kind === "activity" || kind === "reminder" ? today : ""),
    time: "",
    duration: "",
    relation: "friend",
    related: "",
    name: "",
    label: "",
    species: "dog",
    category: "other",
    frequency: "",
    interval: "1",
    emailAlert: false,
    pinned: false,
    done: false,
    direction: kind === "gift" ? "idea" : "owesMe",
    url: "",
    amount: "",
    currency,
    occasion: "",
    settled: false,
  };
  if (!entry) return form;
  switch (entry.kind) {
    case "note":
      return { ...form, pinned: entry.pinned };
    case "relationship":
      return {
        ...form,
        relation: entry.relation,
        related: entry.relatedContactId ?? "",
        name: entry.name ?? "",
        label: entry.label ?? "",
      };
    case "pet":
      return { ...form, name: entry.name, species: entry.species };
    case "lifeEvent":
      return { ...form, category: entry.category };
    case "activity":
      return { ...form, time: entry.time ?? "", duration: entry.durationMinutes?.toString() ?? "" };
    case "reminder":
      return {
        ...form,
        time: entry.time ?? "",
        frequency: entry.repeat?.frequency ?? "",
        interval: String(entry.repeat?.interval ?? 1),
        emailAlert: entry.emailAlert,
      };
    case "task":
      return { ...form, done: entry.done };
    case "gift":
      return {
        ...form,
        direction: entry.direction,
        url: entry.url ?? "",
        amount: entry.price?.amount ?? "",
        currency: entry.price?.currency ?? currency,
        occasion: entry.occasion ?? "",
      };
    case "debt":
      return {
        ...form,
        direction: entry.direction,
        amount: entry.amount.amount,
        currency: entry.amount.currency,
        settled: entry.settled,
      };
  }
}

const orNull = (value: string) => value.trim() || null;
const isWebUrl = (value: string) => {
  try {
    return ["http:", "https:"].includes(new URL(value).protocol);
  } catch {
    return false;
  }
};
const wholeIn = (value: string, min: number, max: number) =>
  /^\d+$/.test(value) && Number(value) >= min && Number(value) <= max;

/** The entry to save, or what is missing or wrong. */
export function inputFrom(
  kind: ContactEntryKind,
  form: EntryForm,
  contactIds: string[],
): { input: ContactEntryInput; errors?: undefined } | { input?: undefined; errors: EntryErrors } {
  const errors: EntryErrors = {};
  const need = (field: EntryField, ok: boolean) => {
    if (!ok) errors[field] ??= "prm.error.required";
  };
  const textLimit = kind === "note" ? LIMITS.note : LIMITS.text;
  if (form.title.trim().length > LIMITS.title) errors.title = "prm.error.tooLong";
  if (form.text.trim().length > textLimit) errors.text = "prm.error.tooLong";
  if (form.label.trim().length > LIMITS.label) errors.label = "prm.error.tooLong";
  for (const field of ["name", "occasion"] as const)
    if (form[field].trim().length > LIMITS.text) errors[field] = "prm.error.tooLong";

  if (kind === "note") need("text", form.text.trim() !== "");
  if (["lifeEvent", "activity", "reminder", "task", "gift"].includes(kind)) need("title", form.title.trim() !== "");
  if (["lifeEvent", "activity", "reminder"].includes(kind)) need("date", form.date !== "");
  if (kind === "pet") need("name", form.name.trim() !== "");
  if (kind === "relationship") need("name", form.related !== "" || form.name.trim() !== "");
  if (kind === "activity" && form.duration && !wholeIn(form.duration, 1, 1440)) errors.duration = "prm.error.duration";
  if (kind === "reminder" && form.frequency && !wholeIn(form.interval, 1, 99)) errors.interval = "prm.error.interval";
  if (kind === "gift" && form.url.trim() && (!isWebUrl(form.url.trim()) || form.url.trim().length > LIMITS.url))
    errors.url = "prm.error.url";
  const amount = parseAmount(form.amount);
  const currency = form.currency.trim().toUpperCase();
  const priced = kind === "debt" || (kind === "gift" && form.amount.trim() !== "");
  if (priced) {
    if (kind === "debt") need("amount", form.amount.trim() !== "");
    if (form.amount.trim() && !amount) errors.amount = "prm.error.amount";
    if (!/^[A-Z]{3}$/.test(currency)) errors.currency = "prm.error.currency";
  }
  if (Object.keys(errors).length > 0) return { errors };

  const common = { contactIds, title: orNull(form.title), text: orNull(form.text), date: form.date || null };
  const money = amount ? { amount, currency } : null;
  const input = ((): ContactEntryInput => {
    switch (kind) {
      case "note":
        return { ...common, kind, pinned: form.pinned };
      case "relationship":
        return {
          ...common,
          kind,
          relation: RELATIONS.find((relation) => relation === form.relation) ?? "other",
          relatedContactId: form.related || null,
          name: form.related ? null : orNull(form.name),
          label: orNull(form.label),
        };
      case "pet":
        return {
          ...common,
          kind,
          name: form.name.trim(),
          species: PET_SPECIES.find((species) => species === form.species) ?? "other",
        };
      case "lifeEvent":
        return { ...common, kind, category: LIFE_CATEGORIES.find((category) => category === form.category) ?? "other" };
      case "activity":
        return {
          ...common,
          kind,
          time: form.time || null,
          durationMinutes: form.duration ? Number(form.duration) : null,
        };
      case "reminder":
        return {
          ...common,
          kind,
          time: form.time || null,
          repeat: form.frequency ? { frequency: form.frequency, interval: Number(form.interval) } : null,
          emailAlert: form.emailAlert,
        };
      case "task":
        return { ...common, kind, done: form.done };
      case "gift":
        return {
          ...common,
          kind,
          direction: form.direction === "given" || form.direction === "received" ? form.direction : "idea",
          url: orNull(form.url),
          price: money,
          occasion: orNull(form.occasion),
        };
      case "debt":
        return {
          ...common,
          kind,
          direction: form.direction === "iOwe" ? "iOwe" : "owesMe",
          amount: money!,
          settled: form.settled,
        };
    }
  })();
  return { input };
}
