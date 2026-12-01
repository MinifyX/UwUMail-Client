import { describe, expect, it } from "vitest";
import { type CreateRuleRequest } from "@/state/ui";
import { prefill } from "./CreateRuleDialog";

const request = (source: Partial<CreateRuleRequest["source"]> = {}): CreateRuleRequest => ({
  accountId: "acc",
  source: { threadId: "t1", subject: "Invoice 1234", from: "sender@example.com", keywords: [], ...source },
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
