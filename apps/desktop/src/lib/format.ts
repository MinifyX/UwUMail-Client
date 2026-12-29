import type { Address } from "@/backend/types";

const DAY = 24 * 60 * 60 * 1000;

/** "vor 2 Min." and the like, from the language the app speaks. */
export function sinceText(then: number, now: number, language: string): string {
  const seconds = Math.round((then - now) / 1000);
  const format = new Intl.RelativeTimeFormat(language, { numeric: "auto", style: "short" });
  if (Math.abs(seconds) < 60) return format.format(0, "second");
  const minutes = Math.round(seconds / 60);
  if (Math.abs(minutes) < 60) return format.format(minutes, "minute");
  const hours = Math.round(minutes / 60);
  if (Math.abs(hours) < 24) return format.format(hours, "hour");
  return format.format(Math.round(hours / 24), "day");
}

function startOfDay(date: Date) {
  return new Date(date.getFullYear(), date.getMonth(), date.getDate()).getTime();
}

/** Compact date for list rows: time today, "Yesterday", weekday this week, date otherwise. */
export function formatListDate(iso: string, locale: string, yesterday: string, now = new Date()): string {
  const date = new Date(iso);
  const days = Math.round((startOfDay(now) - startOfDay(date)) / DAY);
  if (days <= 0) return date.toLocaleTimeString(locale, { hour: "2-digit", minute: "2-digit" });
  if (days === 1) return yesterday;
  if (days < 7) return date.toLocaleDateString(locale, { weekday: "short" });
  if (date.getFullYear() === now.getFullYear()) {
    return date.toLocaleDateString(locale, { day: "numeric", month: "short" });
  }
  return date.toLocaleDateString(locale, { day: "2-digit", month: "2-digit", year: "2-digit" });
}

export function formatFullDate(iso: string, locale: string): string {
  return new Date(iso).toLocaleString(locale, { dateStyle: "medium", timeStyle: "short" });
}

/** Weekday, full date and time, for the full header of a message. */
export function formatLongDate(iso: string, locale: string): string {
  return new Date(iso).toLocaleString(locale, { dateStyle: "full", timeStyle: "short" });
}

export function formatSize(bytes: number, locale: string): string {
  const units = ["B", "KB", "MB", "GB"];
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  const digits = unit === 0 || value >= 10 ? 0 : 1;
  return `${value.toLocaleString(locale, { maximumFractionDigits: digits })} ${units[unit]}`;
}

export function displayName(address: Address): string {
  return address.name?.trim() || address.email.split("@")[0] || address.email;
}

export function formatAddress(address: Address): string {
  return address.name ? `${address.name} <${address.email}>` : address.email;
}

export function initials(address: Address): string {
  const name = displayName(address);
  const parts = name.split(/[\s._-]+/).filter(Boolean);
  const letters = parts.length > 1 ? `${parts[0]![0]}${parts[parts.length - 1]![0]}` : name.slice(0, 2);
  return letters.toUpperCase();
}

/**
 * One `@` with something before it and a dot inside the part after it, and no white space: what
 * `/^[^\s@]+@[^\s@]+\.[^\s@]+$/` accepts, checked without the regex. That one tried every dot of
 * the domain again and took quadratic time on a long run of dots, as in a crafted
 * `List-Unsubscribe` header (security-audit WEBMAIL-1).
 */
export function isEmail(value: string): boolean {
  const text = value.trim();
  if (/\s/.test(text)) return false;
  const at = text.indexOf("@");
  if (at < 1 || text.includes("@", at + 1)) return false;
  // A dot neither first nor last in the domain leaves something on both sides of it.
  return text.slice(at + 2, -1).includes(".");
}

/** Parses "Name <a@b.c>" or "a@b.c". Returns null for anything else. */
export function parseAddress(value: string): Address | null {
  const trimmed = value.trim().replace(/[,;]$/, "");
  const match = /^(.*?)\s*<([^>]+)>$/.exec(trimmed);
  if (match) {
    const email = match[2]!.trim();
    if (!isEmail(email)) return null;
    const name = match[1]!.replace(/^"|"$/g, "").trim();
    return name ? { name, email } : { email };
  }
  return isEmail(trimmed) ? { email: trimmed } : null;
}

export function escapeHtml(text: string): string {
  return text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
}

export function textToHtml(text: string): string {
  return escapeHtml(text)
    .split(/\n{2,}/)
    .map((paragraph) => `<p>${paragraph.replace(/\n/g, "<br>")}</p>`)
    .join("");
}

/** Quotes with more lines than this fold away in `plainToHtml`. */
const FOLD_QUOTE_LINES = 3;
const QUOTED = /^ ?>/;
/** Quotes nest this deep at most; what is quoted deeper keeps its ">" as text. A mail can claim thousands of levels. */
const MAX_QUOTE_DEPTH = 50;

/**
 * A plain text mail as HTML: like `textToHtml`, but lines quoted with "> " become (nested)
 * <blockquote>s, and quotes longer than a few lines fold away behind `fold(lines)` as the summary.
 * Text without quotes comes out exactly as `textToHtml` makes it.
 */
export function plainToHtml(text: string, fold?: (lines: number) => string): string {
  const render = (lines: string[], depth: number): string => {
    let html = "";
    for (let start = 0; start < lines.length;) {
      const quoted = depth < MAX_QUOTE_DEPTH && QUOTED.test(lines[start]!);
      let end = start;
      while (end < lines.length && (depth < MAX_QUOTE_DEPTH && QUOTED.test(lines[end]!)) === quoted) end += 1;
      const run = lines.slice(start, end);
      start = end;
      if (!quoted) {
        const own = run.join("\n").replace(/^\n+|\n+$/g, "");
        if (own) html += textToHtml(own);
        continue;
      }
      const inner = run.map((line) => line.replace(/^ ?> ?/, ""));
      while (inner.length > 0 && !inner[0]!.trim()) inner.shift();
      while (inner.length > 0 && !inner[inner.length - 1]!.trim()) inner.pop();
      if (inner.length === 0) continue;
      const quote = `<blockquote>${render(inner, depth + 1)}</blockquote>`;
      html +=
        depth === 0 && fold && inner.length > FOLD_QUOTE_LINES
          ? `<details><summary>${escapeHtml(fold(inner.length))}</summary>${quote}</details>`
          : quote;
    }
    return html;
  };
  const lines = text.replace(/\r\n?/g, "\n").split("\n");
  return lines.some((line) => QUOTED.test(line)) ? render(lines, 0) : textToHtml(text);
}
