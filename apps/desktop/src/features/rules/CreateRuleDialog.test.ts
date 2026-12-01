import { describe, expect, it } from "vitest";
import { type CreateRuleRequest } from "@/state/ui";
import type { MailRule, RuleSet } from "@/lib/sieveRules";
import { appendRule, prefill, scopeToAccount } from "./CreateRuleDialog";

const request = (source: Partial<CreateRuleRequest["source"]> = {}): CreateRuleRequest => ({
  accountId: "acc",
  source: {
    threadId: "t1",
    accountId: "acc",
    subject: "Invoice 1234",
    from: "sender@example.com",
    keywords: [],
    ...source,
  },
  mails: [],
});

describe("prefill a rule from a right-clicked mail", () => {
  it("uses the sender with 'is' and the subject with 'contains'", () => {
    const rule = prefill(request());
    expect(rule.name).toBe("sender@example.com");
    expect(rule.conditions).toEqual([
      { field: "from", op: "is", value: "sender@example.com" },
      { field: "subject", op: "contains", value: "Invoice 1234" },
    ]);
    expect(rule.actions).toEqual([]);
    expect(rule.enabled).toBe(true);
  });

  it("falls back to one condition when there is no sender", () => {
    const rule = prefill(request({ from: "" }));
    expect(rule.name).toBe("Invoice 1234");
    expect(rule.conditions).toEqual([{ field: "subject", op: "contains", value: "Invoice 1234" }]);
  });

  it("keeps the editor's default condition when the mail has neither", () => {
    const rule = prefill(request({ from: "", subject: "" }));
    expect(rule.conditions).toEqual([{ field: "from", op: "contains", value: "" }]);
  });
});

describe("appendRule (never overwrite existing rules)", () => {
  const existing: MailRule = {
    id: "old",
    name: "Old rule",
    enabled: true,
    match: "all",
    conditions: [{ field: "from", op: "contains", value: "old@example.com" }],
    actions: [{ type: "flag" }],
    stop: false,
  };
  const added: MailRule = { ...existing, id: "new", name: "New rule" };

  it("keeps every existing rule and adds the new one at the end", () => {
    const set: RuleSet = { v: 1, rules: [existing] };
    expect(appendRule(set, added).rules.map((rule) => rule.id)).toEqual(["old", "new"]);
    expect(set.rules).toHaveLength(1); // original not mutated
  });

  it("starts from an empty set when the server has no script yet", () => {
    expect(appendRule({ v: 1, rules: [] }, added).rules).toEqual([added]);
  });
});

describe("scopeToAccount (retroactive run must not cross accounts)", () => {
  const rows = [
    { threadId: "a1", accountId: "accA" },
    { threadId: "b1", accountId: "accB" },
    { threadId: "a2", accountId: "accA" },
  ];

  it("keeps only the rule's own account, even from a unified inbox", () => {
    expect(scopeToAccount(rows, "accA").map((row) => row.threadId)).toEqual(["a1", "a2"]);
    expect(scopeToAccount(rows, "accB").map((row) => row.threadId)).toEqual(["b1"]);
  });

  it("returns nothing when no row belongs to the account", () => {
    expect(scopeToAccount(rows, "accC")).toEqual([]);
  });
});
