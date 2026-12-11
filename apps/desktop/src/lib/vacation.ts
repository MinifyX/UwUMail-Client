import type { AccountVacation, Vacation } from "@/backend/types";

/**
 * Out-of-office replies as the page edits them: whole days in local time. A reply runs from the
 * start of its first day to the start of the day after its last one, so "until 6 January" still
 * answers all of the 6th.
 */

const pad = (n: number) => String(n).padStart(2, "0");
const dayOf = (date: Date) => `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`;

function localMidnight(day: string): Date | null {
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(day);
  if (!match) return null;
  const date = new Date(Number(match[1]), Number(match[2]) - 1, Number(match[3]));
  return Number.isNaN(date.getTime()) ? null : date;
}

/** A start date for a date field (`YYYY-MM-DD`), or "". */
export function fromDay(iso: string | null): string {
  return iso ? dayOf(new Date(iso)) : "";
}

/** The last day an end date still answers, for a date field. */
export function untilDay(iso: string | null): string {
  return iso ? dayOf(new Date(new Date(iso).getTime() - 1)) : "";
}

/** The start of a date field's day, as the server takes it. */
export function dayStart(day: string): string | null {
  return localMidnight(day)?.toISOString() ?? null;
}

/** The start of the day after a date field's day: the reply answers that whole day. */
export function dayAfter(day: string): string | null {
  const date = localMidnight(day);
  if (!date) return null;
  date.setDate(date.getDate() + 1);
  return date.toISOString();
}

export type VacationState = "off" | "on" | "planned" | "over";

/** Whether a reply answers now, will later, did, or is switched off. */
export function vacationState(vacation: Vacation | null, now = Date.now()): VacationState {
  if (!vacation?.enabled) return "off";
  if (vacation.to && Date.parse(vacation.to) <= now) return "over";
  if (vacation.from && Date.parse(vacation.from) > now) return "planned";
  return "on";
}

/** The mailboxes whose reply answers right now. */
export function activeVacations(all: AccountVacation[] | undefined, now = Date.now()): AccountVacation[] {
  return (all ?? []).filter((entry) => vacationState(entry.vacation, now) === "on");
}

/** The two replies mean the same, as far as the page can change them. */
export function sameVacation(a: Vacation, b: Vacation): boolean {
  const ext = (v: Vacation) => (v.external ? `${v.external.audience}|${v.external.text.trim()}` : "");
  return (
    a.enabled === b.enabled &&
    a.from === b.from &&
    a.to === b.to &&
    (a.subject?.trim() || "") === (b.subject?.trim() || "") &&
    a.text.trim() === b.text.trim() &&
    ext(a) === ext(b)
  );
}

/** Where the person sets the reply themselves, when UwUMail can't. */
export const PROVIDER_SETTINGS: Partial<Record<AccountVacation["support"], string>> = {
  google: "https://mail.google.com/mail/u/0/#settings/general",
  microsoftPersonal: "https://outlook.live.com/mail/0/options/mail/automaticReplies",
};
