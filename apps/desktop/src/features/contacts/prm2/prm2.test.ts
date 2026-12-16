import { describe, expect, it } from "vitest";
import { channelLink, currentPreset, entryInput, presetWrites, prmEnabled } from "@/backend/prmChannels";
import type { CalendarOccurrence, ContactEntry, ContactRecord } from "@/backend/types";
import { channelDays, groupSignals } from "./ChatsTab";
import { matchingCalls, nativeContacts, phoneKey, upcomingMeetings, validQueued } from "./native";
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

describe("PRM 2 on the phone", () => {
  const contact = (id: string, name: string, extra: Partial<ContactRecord> = {}) =>
    ({
      id,
      accountId: "a1",
      displayName: name,
      isGroup: false,
      emails: [],
      phones: [],
      prm: { favorite: false, archived: false, stayInTouchDays: null, lastContact: null },
      ...extra,
    }) as unknown as ContactRecord;
  const prm = (favorite: boolean, last: string | null, archived = false) =>
    ({ favorite, archived, stayInTouchDays: null, lastContact: last ? { date: last, source: "mail" } : null }) as never;

  it("offers favorites and recent contacts first, never archived ones or other accounts", () => {
    const list = [
      contact("1", "Ada", { prm: prm(false, "2026-12-01") }),
      contact("2", "Bo", { prm: prm(true, "2026-01-01") }),
      contact("3", "Cy", { prm: prm(false, "2026-12-10") }),
      contact("4", "Di", { prm: prm(false, null, true) }),
      contact("5", "Ed", { accountId: "a2" }),
    ];
    const { contacts, top } = nativeContacts(list, "a1");
    expect(contacts.map((c) => c.name)).toEqual(["Ada", "Bo", "Cy"]);
    expect(top.map((c) => c.id)).toEqual(["2", "3", "1"]);
  });

  it("finds meetings with a contact and asks 15 minutes after they end", () => {
    const now = new Date("2026-12-16T10:00:00");
    const occurrence = (id: string, end: string, extra: Partial<CalendarOccurrence>) =>
      ({
        id,
        accountId: "a1",
        title: " Kaffee ",
        start: end.slice(0, 10) + "T09:00:00",
        end,
        allDay: false,
        ...extra,
      }) as CalendarOccurrence;
    const list = [
      contact("1", "Ada", { emails: [{ id: "e", address: "Ada@Mail.example", kind: "home" }] }),
      contact("2", "Bo"),
    ];
    const meetings = upcomingMeetings(
      [
        occurrence("o1", "2026-12-16T12:00:00", {
          participants: [{ name: "", email: "ada@mail.example", status: "accepted", organizer: false }],
        }),
        occurrence("o2", "2026-12-17T12:00:00", { prm: { kind: "activity", contactId: "2" } }),
        occurrence("o3", "2026-12-16T09:00:00", { prm: { kind: "activity", contactId: "2" } }),
        occurrence("o4", "2026-12-30T12:00:00", { prm: { kind: "activity", contactId: "2" } }),
        occurrence("o5", "2026-12-16T12:00:00", {
          participants: [{ name: "", email: "x@mail.example", status: "accepted", organizer: false }],
        }),
      ],
      list,
      "a1",
      now,
      (name, title) => ({ heading: `Wie war ${title} mit ${name}?`, body: "" }),
    );
    expect(meetings.map((m) => [m.key, m.contactId, m.fromEntry, m.title])).toEqual([
      ["a1:o1", "1", false, "Kaffee"],
      ["a1:o2", "2", true, "Kaffee"],
    ]);
    expect(meetings[0]!.at).toBe(new Date("2026-12-16T12:15:00").toISOString());
    expect(meetings[0]!.heading).toBe("Wie war Kaffee mit Ada?");
  });

  it("lets only calls with a known number leave the phone", () => {
    const call = (number: string) => ({
      number,
      direction: "in" as const,
      startedAt: "2026-12-16T09:00:00Z",
      durationSeconds: 60,
    });
    const calls = [call("+49 151 2345 6789"), call("015123456789"), call("+49 30 999999"), call("**21#")];
    expect(matchingCalls(calls, ["0151 23456789"]).map((c) => c.number)).toEqual(["+49 151 2345 6789", "015123456789"]);
    expect(phoneKey("12")).toBeNull();
  });

  it("takes only well-formed items from the phone's queue", () => {
    expect(validQueued({ kind: "checkIn", accountId: "a1", contactId: "c", date: "2026-12-16" })).toBe(true);
    expect(validQueued({ kind: "checkIn", accountId: "a1", contactId: "c", date: "morgen" })).toBe(false);
    expect(validQueued({ kind: "meeting", accountId: "a1", contactId: "c", date: "2026-12-16", result: "maybe" })).toBe(
      false,
    );
    expect(validQueued({ kind: "import", filename: "chat.txt", data: "" })).toBe(true);
    expect(validQueued(null)).toBe(false);
  });
});
