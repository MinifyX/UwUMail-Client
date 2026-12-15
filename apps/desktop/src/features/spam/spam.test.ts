import { beforeAll, describe, expect, it } from "vitest";
import type { SpamFinding, SpamRule } from "@/backend/types";
import { i18n } from "@/i18n";
import { useSettings } from "@/state/settings";
import { changedSettings, cleanupRules, filterRules, findingText, knownDomains, ruleObject } from "./spam";

const rule = (id: string, patch: Partial<SpamRule> = {}): SpamRule => ({
  id,
  type: "sender",
  list: "block",
  kind: "domain",
  value: `${id}.example.com`,
  note: "",
  scope: "own",
  createdAt: 0,
  ...patch,
});
const finding = (id: string, kind: SpamFinding["kind"], scope = "server"): SpamFinding => ({
  kind,
  id,
  other: { id: null, type: null, list: null, kind: null, value: "example.com", scope },
  full: kind === "ineffective" ? true : null,
  wins: null,
});

describe("spam filter view logic", () => {
  beforeAll(async () => {
    await i18n.changeLanguage("en");
    useSettings.getState().update({ tone: "neutral" });
  });

  it("filters by text, list and hints, sorted by value", () => {
    const rules = [rule("b", { list: "allow", note: "Verein" }), rule("a"), rule("c")];
    const findings = [finding("c", "redundant")];
    const all = { text: "", list: "all", withFinding: false } as const;
    expect(filterRules(rules, findings, all).map((r) => r.id)).toEqual(["a", "b", "c"]);
    expect(filterRules(rules, findings, { ...all, list: "allow" }).map((r) => r.id)).toEqual(["b"]);
    expect(filterRules(rules, findings, { ...all, withFinding: true }).map((r) => r.id)).toEqual(["c"]);
    expect(filterRules(rules, findings, { ...all, text: "VEREIN" }).map((r) => r.id)).toEqual(["b"]);
  });

  it("cleans up only what changes nothing, each rule once", () => {
    const rules = [rule("a"), rule("b"), rule("c"), rule("d")];
    const findings = [
      finding("a", "redundant"),
      finding("a", "duplicate"),
      finding("b", "ineffective"),
      finding("c", "duplicate"),
    ];
    expect(cleanupRules(rules, findings).map((r) => r.id)).toEqual(["a", "c"]);
  });

  it("names the other rule's scope only when it differs", () => {
    expect(findingText(finding("a", "ineffective"), "own")).toBe("no effect: example.com (whole server) blocks it");
    expect(findingText(finding("a", "redundant", "account:me"), "own")).toBe("inside example.com");
    expect(findingText(finding("a", "duplicate", "domain:example.org"), "server")).toBe(
      "duplicate of example.com (example.org)",
    );
  });

  it("sends own entries without scope, words without list or kind, senders with their kind", () => {
    expect(ruleObject(rule("a", { note: "x" }))).toEqual({
      list: "block",
      kind: "domain",
      value: "a.example.com",
      note: "x",
    });
    // A new value goes without its old kind: the server guesses it again.
    expect(ruleObject(rule("a", { kind: "", scope: "server" }))).toEqual({
      type: "sender",
      list: "block",
      value: "a.example.com",
      note: "",
      scope: "server",
    });
    expect(
      ruleObject(rule("o1", { type: "word", list: "points", value: "casino", scope: "server", points: 3 })),
    ).toEqual({ type: "word", value: "casino", note: "", scope: "server", points: 3 });
  });

  it("offers the domains rules name and the own one", () => {
    expect(
      knownDomains([rule("a", { scope: "domain:example.org" }), rule("b", { scope: "server" })], "me@Example.net"),
    ).toEqual(["example.net", "example.org"]);
  });

  it("saves only changed settings", () => {
    expect(
      changedSettings(
        { "spam.junk_score": 6, "spam.traps": ["a@example.com"], "spam.bayes": true },
        { "spam.junk_score": 7.5, "spam.traps": ["a@example.com"], "spam.bayes": true },
      ),
    ).toEqual({ "spam.junk_score": 7.5 });
  });
});
