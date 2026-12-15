import type { NewsInvocation, SpamFinding, SpamRule, SpamSettingValue } from "./types";

type Response = [string, Record<string, unknown>];
type Args = Record<string, unknown>;

const NOW = () => Math.floor(Date.now() / 1000);

/** Stored form of a sender, like the server's: lower case, no leading `@`. */
export const normalizeSender = (value: string) => value.trim().toLowerCase().replace(/^@/, "");

/** What the server guesses a sender to be when no kind is given. */
export function guessKind(value: string): string {
  if (value.includes("*")) return "pattern";
  if (value.includes("@")) return "address";
  if (/^[\d./]+$/.test(value) || value.includes(":")) return "ip";
  return "domain";
}

/** Whether rule `a` matches everything `b` matches (the demo's simple take on the rule check). */
function covers(a: SpamRule, b: SpamRule): boolean {
  if (a.type !== b.type) return false;
  if (a.value === b.value) return true;
  return a.kind === "domain" && (b.value.endsWith(`@${a.value}`) || b.value.endsWith(`.${a.value}`));
}

const otherOf = (rule: SpamRule, own: boolean): SpamFinding["other"] => ({
  id: own || rule.scope !== "own" ? rule.id : null,
  type: rule.type,
  list: rule.list,
  kind: rule.kind,
  value: rule.value,
  scope: rule.scope === "own" ? "account:demo" : rule.scope,
});

/**
 * The spam filter for the demo: a UwUMail server in memory answering `SenderList/*`, `SpamRule/*`
 * and `SpamSettings/*` like the real one (UwUMail-Server docs/jmap-spam-admin.md), so the view
 * can't tell the difference. The demo login is the server's admin.
 */
export class DemoSpam {
  private next = 20;
  rules: SpamRule[] = [
    this.seed("l1", "own", "allow", "domain", "example.org", "Vereinsmails"),
    this.seed("l2", "own", "allow", "address", "news@example.org", ""),
    this.seed("l3", "own", "block", "address", "deals@shop.example", ""),
    this.seed("l4", "own", "allow", "domain", "promo.example.net", ""),
    this.seed("l5", "server", "block", "domain", "example.net", "Spamwelle"),
    this.seed("l6", "server", "block", "pattern", "*casino*", ""),
    this.seed("l7", "domain:example.com", "allow", "domain", "partner.example.org", "Lieferant"),
    this.seed("l8", "domain:example.com", "allow", "domain", "partner.example.org", ""),
    { ...this.seed("o9", "server", "points", "word", "gewinnspiel", ""), type: "word", points: 3 },
  ];
  settings: Record<string, SpamSettingValue> = {
    "spam.enabled": true,
    "spam.blocklists": true,
    "spam.uri_blocklists": false,
    "spam.bayes": true,
    "spam.junk_score": 6,
    "spam.greylist_score": 4,
    "spam.greylist_delay_secs": 300,
    "spam.greylist_hold": true,
    "spam.reject_score": null,
    "spam.traps": [],
    "smtp.verify_senders": true,
    "smtp.enforce_dmarc_reject": true,
  };

  private seed(id: string, scope: string, list: SpamRule["list"], kind: string, value: string, note: string) {
    return { id, type: "sender", list, kind, value, note, scope, createdAt: NOW() - 86_400 * 30, hits: 4 } as SpamRule;
  }

  call(calls: NewsInvocation[]): Response[] {
    return calls.map(([name, args]) => {
      try {
        return [name, this.one(name, args)];
      } catch (error) {
        return ["error", { type: error instanceof Error ? error.message : "serverFail" }];
      }
    });
  }

  /** Every finding over all scopes, people's own included (`SpamRule/findings`). */
  findings(): SpamFinding[] {
    return this.rules.flatMap((rule) => this.findingsFor(rule, rule.id));
  }

  private findingsFor(rule: SpamRule, except: string | null, own = rule.scope === "own"): SpamFinding[] {
    const found: SpamFinding[] = [];
    for (const other of this.rules) {
      if (other.id === rule.id || other.id === except) continue;
      const base = { id: rule.id, other: otherOf(other, own), full: null, wins: null };
      const sameScope = other.scope === rule.scope;
      if (sameScope && other.list === rule.list && other.value === rule.value) {
        // Reported on the younger of the two, so the cleanup keeps one; a rule being checked has no id yet.
        if (!rule.id || Number(other.id.slice(1)) < Number(rule.id.slice(1)))
          found.push({ ...base, kind: "duplicate" });
      } else if (other.list === rule.list && covers(other, rule) && (sameScope || other.scope !== "own")) {
        found.push({ ...base, kind: "redundant" });
      } else if (rule.list === "allow" && other.list === "block" && other.scope !== "own" && covers(other, rule)) {
        found.push({ ...base, kind: "ineffective", full: true });
      }
    }
    return found;
  }

  private draft(rule: Args, scope: string): SpamRule {
    const type = rule.type === "word" ? "word" : "sender";
    const value = type === "word" ? String(rule.value ?? "").trim() : normalizeSender(String(rule.value ?? ""));
    if (!value) throw new Error("invalidProperties");
    return {
      id: "",
      type,
      list: type === "word" ? "points" : rule.list === "allow" ? "allow" : "block",
      kind: type === "word" ? "word" : String(rule.kind ?? guessKind(value)),
      value,
      note: String(rule.note ?? ""),
      scope,
      points: type === "word" ? ((rule.points as number | null | undefined) ?? null) : undefined,
      createdAt: NOW(),
      hits: 0,
    };
  }

  private add(draft: SpamRule): SpamRule {
    if (this.rules.some((r) => r.scope === draft.scope && r.type === draft.type && r.value === draft.value))
      throw new Error(draft.type === "word" ? "wordListed" : "senderListed");
    const rule = { ...draft, id: `${draft.type === "word" ? "o" : "l"}${this.next++}` };
    this.rules.push(rule);
    return rule;
  }

  private set(args: Args, own: boolean) {
    const created: Record<string, unknown> = {};
    const notCreated: Record<string, unknown> = {};
    const updated: Record<string, null> = {};
    const notUpdated: Record<string, unknown> = {};
    const destroyed: string[] = [];
    const notDestroyed: Record<string, unknown> = {};
    const mine = (id: string) => this.rules.find((r) => r.id === id && (r.scope === "own") === own);
    for (const [key, rule] of Object.entries((args.create ?? {}) as Record<string, Args>)) {
      try {
        const scope = own ? "own" : String(rule.scope ?? "");
        if (!own && scope !== "server" && !scope.startsWith("domain:")) throw new Error("invalidProperties");
        const made = this.add(this.draft(rule, scope));
        created[key] = { id: made.id, kind: made.kind, value: made.value, createdAt: made.createdAt };
      } catch (error) {
        notCreated[key] = { type: (error as Error).message };
      }
    }
    for (const [id, patch] of Object.entries((args.update ?? {}) as Record<string, Args>)) {
      const rule = mine(id);
      if (!rule || own) {
        notUpdated[id] = { type: "notFound" };
        continue;
      }
      const next = this.draft({ ...rule, ...patch }, String(patch.scope ?? rule.scope));
      Object.assign(rule, { ...next, id: rule.id, createdAt: rule.createdAt, hits: rule.hits });
      updated[id] = null;
    }
    for (const id of (args.destroy ?? []) as string[]) {
      if (!mine(id)) {
        notDestroyed[id] = { type: "notFound" };
        continue;
      }
      this.rules = this.rules.filter((r) => r.id !== id);
      destroyed.push(id);
    }
    return { created, notCreated, updated, notUpdated, destroyed, notDestroyed };
  }

  private check(rule: Args, scope: string, except: unknown) {
    const draft = { ...this.draft(rule, scope), id: "" };
    const findings = this.findingsFor(draft, typeof except === "string" ? except : null).map((f) => ({
      ...f,
      id: null,
    }));
    return { kind: draft.kind, value: draft.value, findings };
  }

  private one(name: string, args: Args): Record<string, unknown> {
    const own = this.rules.filter((r) => r.scope === "own");
    const admin = this.rules.filter((r) => r.scope !== "own");
    switch (name) {
      case "SenderList/get":
        return { state: String(this.next), list: own, notFound: [] };
      case "SenderList/set":
        return this.set(args, true);
      case "SenderList/findings":
        return { findings: own.flatMap((rule) => this.findingsFor(rule, rule.id, true)) };
      case "SenderList/check":
        return this.check(args, "own", args.except);
      case "SpamRule/query":
        return { ids: admin.map((r) => r.id), position: 0, total: admin.length };
      case "SpamRule/get": {
        // A back-reference to the query (`#ids`) stands for all of them.
        const ids = (args.ids ?? admin.map((r) => r.id)) as string[];
        return { state: String(this.next), list: admin.filter((r) => ids.includes(r.id)), notFound: [] };
      }
      case "SpamRule/set":
        return this.set(args, false);
      case "SpamRule/findings":
        return { findings: this.findings() };
      case "SpamRule/check": {
        const rule = (args.rule ?? {}) as Args;
        return this.check(rule, String(rule.scope ?? "server"), args.except);
      }
      case "SpamSettings/get":
        return {
          list: [{ id: "singleton", ...this.settings }],
          locked: ["smtp.verify_senders"],
          specs: {
            "spam.junk_score": { type: "decimal", min: 0, max: 100 },
            "spam.greylist_score": { type: "decimal", min: 0, max: 100 },
            "spam.greylist_delay_secs": { type: "integer", min: 0, max: 86_400 },
            "spam.reject_score": { type: "decimal", min: 0, max: 100 },
            "spam.traps": { type: "list" },
          },
        };
      case "SpamSettings/set": {
        const patch = ((args.update ?? {}) as Record<string, Args>).singleton ?? {};
        if ("smtp.verify_senders" in patch) return { notUpdated: { singleton: { type: "settingLocked" } } };
        Object.assign(this.settings, patch);
        return { updated: { singleton: null } };
      }
      default:
        throw new Error("unknownMethod");
    }
  }
}
