// Who has a mail and whether it is done, kept as own keywords so everyone with a shared mailbox
// sees them (engine/assign_ops.rs): `erledigt`, and `zugewiesen:<name>` with the name lower case,
// spaces as `_` and anything else an IMAP keyword can't hold as `+hh` (its UTF-8 bytes).

export const DONE_KEYWORD = "erledigt";
export const ASSIGNED_PREFIX = "zugewiesen:";
/** IMAP keywords the engine takes are at most this long. */
const MAX_KEYWORD = 64;

const PLAIN = /[a-z0-9.\-@]/;

/** The keyword that assigns mail to `name`; null when the name is empty or too long for one. */
export function assigneeKeyword(name: string): string | null {
  const words = name.trim().replace(/\s+/g, " ").toLowerCase();
  if (!words) return null;
  let out = ASSIGNED_PREFIX;
  for (const char of words) {
    if (char === " ") out += "_";
    else if (PLAIN.test(char)) out += char;
    else for (const byte of new TextEncoder().encode(char)) out += `+${byte.toString(16).padStart(2, "0")}`;
  }
  return out.length <= MAX_KEYWORD ? out : null;
}

/** The name an assignment keyword names, each word capitalised (keywords are lower case); null for other keywords. */
export function assigneeName(keyword: string): string | null {
  if (!keyword.startsWith(ASSIGNED_PREFIX) || keyword.length === ASSIGNED_PREFIX.length) return null;
  const bytes: number[] = [];
  const raw = keyword.slice(ASSIGNED_PREFIX.length);
  for (let i = 0; i < raw.length; i++) {
    const hex = raw[i] === "+" ? raw.slice(i + 1, i + 3) : "";
    if (/^[0-9a-f]{2}$/.test(hex)) {
      bytes.push(parseInt(hex, 16));
      i += 2;
    } else bytes.push(...new TextEncoder().encode(raw[i] === "_" ? " " : raw[i]!));
  }
  const name = new TextDecoder().decode(new Uint8Array(bytes));
  return name.replace(/(^|\s)(\p{L})/gu, (_, space: string, letter: string) => space + letter.toUpperCase());
}

/** Who mail with these keywords is assigned to, if anyone. */
export function assigneeOf(keywords: readonly string[] | undefined): string | null {
  const keyword = keywords?.find((k) => k.startsWith(ASSIGNED_PREFIX));
  return keyword ? assigneeName(keyword) : null;
}

export function isDone(keywords: readonly string[] | undefined): boolean {
  return keywords?.includes(DONE_KEYWORD) ?? false;
}

/** The people mail of a list is assigned to, once each, by name. */
export function assigneesIn(lists: readonly (readonly string[] | undefined)[]): string[] {
  const names = new Set<string>();
  for (const keywords of lists)
    for (const keyword of keywords ?? []) {
      const name = assigneeName(keyword);
      if (name) names.add(name);
    }
  return [...names].sort((a, b) => a.localeCompare(b));
}
