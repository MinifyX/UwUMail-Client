import { describe, expect, it, vi } from "vitest";
import { DemoReceipts, exportName } from "./demo-receipts";

describe("demo receipts", () => {
  it("deletes like the server: private at once, business into the trash, not twice", () => {
    const changed = vi.fn();
    const store = new DemoReceipts("de", "acc-private", "m1", changed, Date.UTC(2026, 11, 12));
    expect(store.list({ emailId: "m1" }).map((r) => r.id)).toEqual(["r1"]);
    expect(store.destroy("r2")).toBeNull();
    expect(store.list({}).some((r) => r.id === "r2")).toBe(false);

    const until = store.destroy("r1");
    expect(until).toBeTruthy();
    expect(store.list({}).some((r) => r.id === "r1")).toBe(false);
    expect(store.list({ trashed: true }).map((r) => r.id)).toContain("r1");
    expect(() => store.destroy("r1")).toThrow(expect.objectContaining({ code: "forbidden" }));

    store.update("r1", { restore: true });
    expect(store.list({ trashed: true }).map((r) => r.id)).not.toContain("r1");
    expect(changed).toHaveBeenCalledTimes(3);
  });

  it("lists a parcel's receipts in short", () => {
    const store = new DemoReceipts("en", "acc-private", null, () => {}, Date.UTC(2026, 11, 12));
    expect(store.forShipment("demo-today")).toEqual([
      { id: "r2", kind: "payment", amount: 2600, currency: "EUR", method: "Klarna invoice", invoice: false },
    ]);
    expect(store.list({}).every((r) => r.accountId === "acc-private")).toBe(true);
  });

  it("names the file like the server", () => {
    expect(exportName("2026-01-01", "2027-01-01")).toBe("belege-2026");
    expect(exportName("2026-12-01", "2027-01-01")).toBe("belege-2026-12");
    expect(exportName("2026-02-03", "2026-03-01")).toBe("belege-2026-02-03_2026-02-28");
  });
});
