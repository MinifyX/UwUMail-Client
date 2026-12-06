/** What the PRM parts of the contacts compute on the client: due days, next reminders, debt sums. */

import type { ContactEntry, ContactRecord, Money } from "@/backend/types";
import { addDays, addMonths, diffDays } from "@/lib/calendarDates";

type Reminder = Extract<ContactEntry, { kind: "reminder" }>;
type Debt = Extract<ContactEntry, { kind: "debt" }>;

/** The stay-in-touch choices of the select, in days; anything else is "custom". */
export const STAY_IN_TOUCH = [7, 14, 30, 91, 182, 365] as const;

/** Days a due date lies behind `today`: 0 when it is due today, negative while it's ahead. */
export function daysOverdue(due: string, today: string): number {
  return diffDays(due.slice(0, 10), today);
}

/** The cards that are due for a contact, not archived, the most overdue first. */
export function overdueContacts(contacts: ContactRecord[], today: string): ContactRecord[] {
  return contacts
    .filter((contact) => contact.prm?.stayInTouchDue && !contact.prm.archived && contact.prm.stayInTouchDue <= today)
    .sort((a, b) => a.prm!.stayInTouchDue!.localeCompare(b.prm!.stayInTouchDue!));
}

/**
 * The next day a reminder is due on or after `today`; a one-off one keeps its date even when it
 * has passed (the list shows it as past).
 */
export function nextOccurrence(reminder: Pick<Reminder, "date" | "repeat">, today: string): string | null {
  const { date, repeat } = reminder;
  if (!date) return null;
  if (!repeat || date >= today) return date;
  const step = Math.max(1, repeat.interval);
  if (repeat.frequency === "week") {
    const weeks = Math.ceil(diffDays(date, today) / (7 * step)) * step;
    return addDays(date, weeks * 7);
  }
  const months = repeat.frequency === "year" ? 12 * step : step;
  // Counted from the first date each time, so a 31st stays the 31st where the month has one.
  let count = Math.max(0, Math.floor(diffDays(date, today) / (31 * months)));
  let next = addMonths(date, count * months);
  while (next < today) next = addMonths(date, ++count * months);
  return next;
}

/** A sum of open debts in one currency and direction. */
export interface DebtSum {
  direction: Debt["direction"];
  currency: string;
  amount: number;
}

/** Amounts as ten-thousandths, so sums don't pick up float errors ("0.1" + "0.2"). */
const units = (amount: string): number => {
  const [whole = "0", fraction = ""] = amount.split(".");
  return Number(whole) * 10_000 + Number(fraction.padEnd(4, "0").slice(0, 4));
};

/** The open debts summed per direction and currency: what you owe first, then what you're owed. */
export function debtSums(debts: Pick<Debt, "direction" | "amount" | "settled">[]): DebtSum[] {
  const sums = new Map<string, DebtSum & { units: number }>();
  for (const debt of debts) {
    if (debt.settled) continue;
    const key = `${debt.direction} ${debt.amount.currency}`;
    const sum = sums.get(key) ?? { direction: debt.direction, currency: debt.amount.currency, amount: 0, units: 0 };
    sum.units += units(debt.amount.amount);
    sums.set(key, sum);
  }
  return [...sums.values()]
    .sort((a, b) =>
      a.direction === b.direction ? a.currency.localeCompare(b.currency) : a.direction === "iOwe" ? -1 : 1,
    )
    .map(({ units: total, ...sum }) => ({ ...sum, amount: total / 10_000 }));
}

/** "35,00 €"; a currency the browser doesn't know shows as "35.00 XYZ". */
export function formatMoney(money: Money | { amount: number; currency: string }, locale: string): string {
  const amount = Number(money.amount);
  try {
    return new Intl.NumberFormat(locale, { style: "currency", currency: money.currency }).format(amount);
  } catch {
    return `${money.amount} ${money.currency}`;
  }
}

/** An amount as typed ("12,5") the way Money keeps it ("12.5"); null when it isn't one. */
export function parseAmount(text: string): string | null {
  const value = text.trim().replace(",", ".");
  return /^\d{1,12}(\.\d{1,4})?$/.test(value) ? value : null;
}

/** "vor 8 Tagen", "heute", "in 3 Tagen" for a day relative to `today`. */
export function relativeDay(day: string, today: string, locale: string): string {
  const days = diffDays(today, day.slice(0, 10));
  const format = new Intl.RelativeTimeFormat(locale, { numeric: "auto" });
  const ago = Math.abs(days);
  if (ago < 14) return format.format(days, "day");
  if (ago < 60) return format.format(Math.round(days / 7), "week");
  if (ago < 730) return format.format(Math.round(days / 30.44), "month");
  return format.format(Math.round(days / 365.25), "year");
}

/** "12. März 2026" for a "YYYY-MM-DD". */
export function formatDayKey(day: string, locale: string, withYear = true): string {
  const [year, month, date] = day.slice(0, 10).split("-").map(Number);
  return new Date(Date.UTC(year!, month! - 1, date!)).toLocaleDateString(locale, {
    day: "numeric",
    month: "long",
    ...(withYear ? { year: "numeric" } : {}),
    timeZone: "UTC",
  });
}

/** All tags of the loaded cards, for the filter and the editor's suggestions. */
export function allTags(contacts: ContactRecord[]): string[] {
  const tags = new Set(contacts.flatMap((contact) => contact.prm?.tags ?? []));
  return [...tags].sort((a, b) => a.localeCompare(b, undefined, { sensitivity: "base" }));
}
