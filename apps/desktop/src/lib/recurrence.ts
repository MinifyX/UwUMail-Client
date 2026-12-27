import type { Weekday } from "@/backend/types";
import { weekday, type DateKey } from "./calendarDates";

/** In the order a week runs through them (Monday first). */
export const WEEKDAYS: readonly Weekday[] = ["mo", "tu", "we", "th", "fr", "sa", "su"];

/** "su" for Sunday … like Date.getDay. */
export function weekdayOf(date: DateKey): Weekday {
  return (["su", "mo", "tu", "we", "th", "fr", "sa"] as const)[weekday(date)]!;
}
