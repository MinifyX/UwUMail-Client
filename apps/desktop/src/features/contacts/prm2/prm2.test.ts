import { describe, expect, it } from "vitest";
import { channelLink, currentPreset, entryInput, presetWrites, prmEnabled } from "@/backend/prmChannels";
import type { ContactEntry } from "@/backend/types";
import { channelDays, groupSignals } from "./ChatsTab";
import { matchDebt, restAfter, type PaymentPayload } from "./suggestions";

const debt = (id: string, amount: string, date: string, direction = "owesMe") =>
  ({
    id,
    kind: "debt",
    direction,
    amount: { amount, currency: "EUR" },
    settled: false,
    date,
  }) as unknown as ContactEntry;
const payment = (amount: string, debtIds: string[] = []): PaymentPayload => ({
  direction: "received",
  amount: { amount, currency: "EUR" },
  counterparty: null,
  note: null,
  debtIds,
});

describe("PRM 2 helpers", () => {
  it("builds only http(s) channel links and encodes the handle", () => {
    expect(channelLink({ linkTemplate: "https://messenger.example/chat/{handle}" }, "a b/c")).toBe(
      "https://messenger.example/chat/a%20b%2Fc",
    );
    expect(channelLink({ linkTemplate: "javascript:alert({handle})" }, "x")).toBeNull();
    expect(channelLink({ linkTemplate: null }, "x")).toBeNull();
  });

  it("recognises the presets and treats unset values as balanced", () => {
    expect(currentPreset({})).toBe("balanced");
    expect(currentPreset(presetWrites("off"))).toBe("off");
    expect(currentPreset({ ...presetWrites("on"), "prm.photos": !presetWrites("on")["prm.photos"] })).toBe("custom");
  });

  it("is off by default where the server has channels, always on for PRM 1", () => {
    expect(prmEnabled({}, true)).toBe(false);
    expect(prmEnabled({ "prm.enabled": true }, true)).toBe(true);
    expect(prmEnabled({}, false)).toBe(true);
  });

  it("strips server fields from a suggested entry", () => {
    const entry = entryInput({
      id: "x",
      createdAt: "t",
      kind: "task",
      contactIds: ["k"],
      title: "T",
      text: null,
      date: null,
      done: false,
    });
    expect(entry && "id" in entry).toBe(false);
  });

  it("matches a payment to the server's debt, then the amount, then the oldest", () => {
    const debts = [
      debt("d1", "10", "2026-01-01"),
      debt("d2", "35", "2026-02-01"),
      debt("d3", "5", "2026-03-01", "iOwe"),
    ];
    expect(matchDebt(payment("1", ["d2"]), debts)?.id).toBe("d2");
    expect(matchDebt(payment("35.00"), debts)?.id).toBe("d2");
    expect(matchDebt(payment("3"), debts)?.id).toBe("d1");
  });

  it("computes the rest after a part payment without float errors", () => {
    expect(restAfter({ amount: { amount: "0.3", currency: "EUR" } }, { amount: "0.1", currency: "EUR" })).toEqual({
      amount: "0.20",
      currency: "EUR",
    });
    expect(restAfter({ amount: { amount: "10", currency: "EUR" } }, { amount: "10.00", currency: "EUR" })).toBeNull();
  });

  it("groups signals per day and channel, newest first", () => {
    const s = (day: string, channelId: string, direction: "in" | "out", count: number) => ({
      contactId: "k",
      day,
      channelId,
      direction,
      count,
    });
    const groups = groupSignals([
      s("2026-12-01", "pc1", "in", 2),
      s("2026-12-01", "pc1", "out", 1),
      s("2026-12-02", "pc2", "in", 1),
    ]);
    expect(groups).toEqual([
      { day: "2026-12-02", channelId: "pc2", count: 1 },
      { day: "2026-12-01", channelId: "pc1", count: 3 },
    ]);
    expect(channelDays([s("2026-12-01", "pc1", "in", 9), s("2026-12-02", "pc1", "in", 1)]).get("pc1")).toBe(2);
  });
});
