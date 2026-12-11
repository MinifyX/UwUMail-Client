import { describe, expect, it } from "vitest";
import type { Vacation } from "@/backend/types";
import { activeVacations, dayAfter, dayStart, fromDay, sameVacation, untilDay, vacationState } from "./vacation";

const reply = (over: Partial<Vacation> = {}): Vacation => ({
  enabled: true,
  from: null,
  to: null,
  subject: null,
  text: "Bin weg.",
  external: null,
  ...over,
});

describe("out-of-office days", () => {
  it("round-trips whole local days, the last one included", () => {
    const from = dayStart("2026-12-20")!;
    const to = dayAfter("2027-01-06")!;
    expect(fromDay(from)).toBe("2026-12-20");
    expect(untilDay(to)).toBe("2027-01-06");
    expect(Date.parse(to) - Date.parse(dayStart("2027-01-06")!)).toBeGreaterThanOrEqual(23 * 3600_000);
    expect(dayStart("")).toBeNull();
    expect(dayAfter("morgen")).toBeNull();
    expect(fromDay(null)).toBe("");
  });

  it("tells off, on, planned and over apart", () => {
    const now = Date.parse("2026-12-24T12:00:00Z");
    expect(vacationState(null, now)).toBe("off");
    expect(vacationState(reply({ enabled: false }), now)).toBe("off");
    expect(vacationState(reply(), now)).toBe("on");
    expect(vacationState(reply({ from: "2026-12-27T00:00:00Z" }), now)).toBe("planned");
    expect(vacationState(reply({ to: "2026-12-24T00:00:00Z" }), now)).toBe("over");
    const all = [
      { accountId: "a", support: "jmap" as const, vacation: reply(), error: null },
      { accountId: "b", support: "imap" as const, vacation: null, error: null },
    ];
    expect(activeVacations(all, now).map((entry) => entry.accountId)).toEqual(["a"]);
  });

  it("compares what the page can change", () => {
    expect(sameVacation(reply({ text: "Bin weg. " }), reply())).toBe(true);
    expect(sameVacation(reply({ subject: " " }), reply())).toBe(true);
    expect(sameVacation(reply({ external: { audience: "all", text: "" } }), reply())).toBe(false);
  });
});
