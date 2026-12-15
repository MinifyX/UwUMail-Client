import { backend } from "@/backend/backend";
import type { NewsInvocation, SpamFinding, SpamRule, SpamSettingValue } from "@/backend/types";
import { translate } from "@/i18n";

/** Own senders, or (admins) the server's and the domains' rules. */
export type SpamScope = "own" | "server";

/** A JMAP error a spam filter method answered with (`type`, e.g. `senderListed`), or a refused change. */
export class SpamError extends Error {
  constructor(
    readonly type: string,
    readonly details: Record<string, unknown> = {},
  ) {
    super(typeof details.description === "string" ? details.description : type);
  }
}

/** Runs spam filter methods in one request; an `error` answer throws. */
export async function spamCall(accountId: string, calls: NewsInvocation[]): Promise<Record<string, unknown>[]> {
  const responses = await backend().spamCall(accountId, calls);
  return responses.map(([name, args]) => {
    if (name === "error") throw new SpamError(String(args.type ?? "serverFail"), args);
    return args;
  });
}

export async function spamOne(accountId: string, name: string, args: Record<string, unknown> = {}) {
  const [response] = await spamCall(accountId, [[name, args]]);
  if (!response) throw new SpamError("serverFail");
  return response;
}

/** The first refusal of a `/set` answer (`notCreated`, `notUpdated`, `notDestroyed`) as an error. */
export function checkSet(response: Record<string, unknown>) {
  for (const key of ["notCreated", "notUpdated", "notDestroyed"]) {
    const refused = Object.values((response[key] ?? {}) as Record<string, Record<string, unknown>>)[0];
    if (refused) throw new SpamError(String(refused.type ?? "invalidProperties"), refused);
  }
}

/** A refusal in words: the known ones in the app's language, others as the server said. */
export function spamErrorText(error: unknown): string {
  const type = error instanceof SpamError ? error.type : null;
  const known = ["senderInvalid", "senderListed", "senderListFull", "wordInvalid", "wordListed", "settingLocked"];
  if (type && known.includes(type)) return translate(`spam.error.${type}`);
  return translate("spam.error.other", { reason: error instanceof Error ? error.message : String(error) });
}

/** The findings about one rule. */
export const findingsOf = (rule: Pick<SpamRule, "id">, findings: SpamFinding[]) =>
  findings.filter((finding) => finding.id === rule.id);

/** Deleting these changes nothing, so the cleanup may take them. */
export const removable = (finding: SpamFinding) => finding.kind === "redundant" || finding.kind === "duplicate";

/** The rules the cleanup removes: each once. */
export function cleanupRules(rules: SpamRule[], findings: SpamFinding[]): SpamRule[] {
  const ids = new Set(findings.filter(removable).map((finding) => finding.id));
  return rules.filter((rule) => ids.has(rule.id));
}

/** `server`, `domain:<name>`, `account:<login>` or `own` in words. */
export function scopeLabel(scope: string): string {
  if (scope === "server") return translate("spam.scope.server");
  if (scope === "own" || scope.startsWith("account:")) return translate("spam.scope.own");
  return scope.replace(/^domain:/, "");
}

/** A finding in a few words; the other rule's scope is named when it isn't the rule's own. */
export function findingText(finding: SpamFinding, ownScope: string): string {
  const sameScope =
    finding.other.scope === ownScope || (ownScope === "own" && finding.other.scope.startsWith("account:"));
  const other = sameScope ? finding.other.value : `${finding.other.value} (${scopeLabel(finding.other.scope)})`;
  switch (finding.kind) {
    case "redundant":
      return translate("spam.check.redundant", { other });
    case "duplicate":
      return translate("spam.check.duplicate", { other });
    case "ineffective":
      return translate(finding.full ? "spam.check.ineffective" : "spam.check.ineffectivePartly", { other });
    case "conflict":
      return translate(finding.wins ? "spam.check.conflictWins" : "spam.check.conflictLoses", { other });
  }
}

export interface RuleFilter {
  text: string;
  list: SpamRule["list"] | "all";
  withFinding: boolean;
}

/** The rules the list shows, sorted by value. */
export function filterRules(rules: SpamRule[], findings: SpamFinding[], filter: RuleFilter): SpamRule[] {
  const text = filter.text.trim().toLowerCase();
  const flagged = new Set(findings.map((finding) => finding.id));
  return rules
    .filter(
      (rule) =>
        (filter.list === "all" || rule.list === filter.list) &&
        (!filter.withFinding || flagged.has(rule.id)) &&
        (!text || [rule.value, rule.note, rule.scope].some((field) => field.toLowerCase().includes(text))),
    )
    .sort((a, b) => a.value.localeCompare(b.value));
}

/** The domains a rule can be scoped to: the ones rules already name and the login's own. */
export function knownDomains(rules: SpamRule[], email: string | undefined): string[] {
  const domains = new Set(rules.flatMap((rule) => (rule.scope.startsWith("domain:") ? [rule.scope.slice(7)] : [])));
  const own = email?.split("@")[1]?.toLowerCase();
  if (own) domains.add(own);
  return [...domains].sort();
}

/**
 * What a rule is created or saved as: an own entry has no scope, words no list and no kind (server-set).
 * A sender's kind goes along when known, else the server guesses it from the value, which would turn
 * e.g. a host the portal listed without `*.` into a domain on every edit or undo.
 */
export function ruleObject(rule: Pick<SpamRule, "type" | "list" | "kind" | "value" | "note" | "scope" | "points">) {
  const kind = rule.kind ? { kind: rule.kind } : {};
  if (rule.scope === "own") return { list: rule.list, ...kind, value: rule.value, note: rule.note };
  if (rule.type === "word")
    return { type: "word", value: rule.value, note: rule.note, scope: rule.scope, points: rule.points ?? null };
  return { type: "sender", list: rule.list, ...kind, value: rule.value, note: rule.note, scope: rule.scope };
}

/** The keys whose values changed, for `SpamSettings/set`. */
export function changedSettings(
  before: Record<string, SpamSettingValue>,
  after: Record<string, SpamSettingValue>,
): Record<string, SpamSettingValue> {
  return Object.fromEntries(
    Object.entries(after).filter(([key, value]) => JSON.stringify(value) !== JSON.stringify(before[key])),
  );
}
