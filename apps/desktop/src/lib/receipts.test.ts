import { describe, expect, it } from "vitest";
import type { Receipt } from "@/backend/types";
import { canRemember, groupByMonth, localDay, receiptData, spanBetween, spanOf } from "./receipts";

const receipt = (id: string, date: string, amount: number, patch: Partial<Receipt> = {}): Receipt => ({
  accountId: "acc",
  id,
  kind: amount < 0 ? "refund" : "payment",
  amount,
  currency: "EUR",
  payee: "Beispielhandel",
  payeeAddress: null,
  provider: null,
  method: null,
  transactionId: null,
  orderRef: null,
  invoiceRef: null,
  date,
  business: false,
  merchantRemembered: false,
  shipmentId: null,
  emailIds: [],
  documents: [],
  trashedAt: null,
  purgeAfter: null,
  created: `${date}T10:00:00Z`,
  updated: `${date}T10:00:00Z`,
  ...patch,
});

describe("receipts by month", () => {
  it("groups newest first and sums per currency, refunds counted off", () => {
    const months = groupByMonth([
      receipt("a", "2026-11-03", 1000),
      receipt("b", "2026-12-12", 2600),
      receipt("c", "2026-12-01", -1299),
      receipt("d", "2026-12-05", 4900, { currency: "USD" }),
      receipt("e", "2026-12-20", 500),
    ]);
    expect(months.map((m) => m.month)).toEqual(["2026-12", "2026-11"]);
    expect(months[0]!.receipts.map((r) => r.id)).toEqual(["e", "b", "d", "c"]);
    // EUR has the most receipts, so it comes first.
    expect(months[0]!.totals).toEqual([
      { currency: "EUR", total: 2600 + 500 - 1299 },
      { currency: "USD", total: 4900 },
    ]);
    expect(months[1]!.totals).toEqual([{ currency: "EUR", total: 1000 }]);
  });

  it("is empty without receipts", () => {
    expect(groupByMonth([])).toEqual([]);
  });

  it("gives the design components what they show", () => {
    const pdf = { emailId: "e1", blobId: "B1", name: "R.pdf", type: "application/pdf", size: 1 };
    expect(receiptData(receipt("a", "2026-12-12", 2600, { business: true, documents: [pdf] }))).toMatchObject({
      business: true,
      invoice: true,
      date: "2026-12-12",
    });
    expect(
      receiptData({ id: "r1", kind: "payment", amount: 100, currency: "EUR", method: "PayPal", invoice: false }),
    ).toMatchObject({ invoice: false, business: false, method: "PayPal" });
  });
});

describe("spans", () => {
  it("covers a year, a month and December into the next year", () => {
    expect(spanOf(2026)).toEqual({ after: "2026-01-01", before: "2027-01-01" });
    expect(spanOf(2026, 2)).toEqual({ after: "2026-02-01", before: "2026-03-01" });
    expect(spanOf(2026, 12)).toEqual({ after: "2026-12-01", before: "2027-01-01" });
  });

  it("includes the last day of a free span and refuses one backwards", () => {
    expect(spanBetween("2026-02-01", "2026-02-28")).toEqual({ after: "2026-02-01", before: "2026-03-01" });
    expect(spanBetween("2026-12-31", "2026-12-31")).toEqual({ after: "2026-12-31", before: "2027-01-01" });
    expect(spanBetween("2026-03-01", "2026-02-01")).toBeNull();
    expect(spanBetween("", "2026-02-01")).toBeNull();
  });
});

describe("localDay and canRemember", () => {
  it("takes the local calendar day, not UTC's", () => {
    expect(localDay(new Date(2026, 11, 31, 23, 30))).toBe("2026-12-31");
    expect(localDay(new Date(2027, 0, 1, 0, 30))).toBe("2027-01-01");
  });

  it("remembers a merchant only when the receipt names one", () => {
    expect(canRemember(receipt("a", "2026-12-01", 100, { payee: "" }))).toBe(false);
    expect(canRemember(receipt("a", "2026-12-01", 100, { payee: "", payeeAddress: "shop@example.com" }))).toBe(true);
    expect(canRemember(receipt("a", "2026-12-01", 100))).toBe(true);
  });
});
