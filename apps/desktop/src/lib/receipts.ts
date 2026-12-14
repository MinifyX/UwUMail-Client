import type { ReceiptData } from "@uwusuite/design";
import type { Receipt, ShipmentReceipt } from "@/backend/types";

/** What the design components show of a receipt; `invoice` when it has a PDF. */
export function receiptData(receipt: Receipt | (ShipmentReceipt & { payee?: string; date?: string })): ReceiptData {
  const full = "documents" in receipt;
  return {
    kind: receipt.kind,
    amount: receipt.amount,
    currency: receipt.currency,
    payee: receipt.payee ?? "",
    method: receipt.method,
    transactionId: full ? receipt.transactionId : null,
    date: receipt.date ?? "",
    business: full ? receipt.business : false,
    invoice: full ? receipt.documents.some((d) => d.type === "application/pdf") : receipt.invoice,
  };
}

/** The server refuses to remember a merchant when the receipt names neither payee nor address. */
export const canRemember = (receipt: Receipt) => receipt.payee !== "" || receipt.payeeAddress !== null;

/** `YYYY-MM-DD` of the reader's own calendar day, not UTC's. */
export const localDay = (date: Date) =>
  `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, "0")}-${String(date.getDate()).padStart(2, "0")}`;

/** The PDF "Rechnung (PDF)" opens: the first one. */
export const invoiceOf = (receipt: Receipt) => receipt.documents.find((d) => d.type === "application/pdf") ?? null;

export interface MonthTotal {
  currency: string;
  /** Minor units, refunds already subtracted. */
  total: number;
}

export interface ReceiptMonth {
  /** `YYYY-MM`. */
  month: string;
  /** One sum per currency; the one with the most receipts first. */
  totals: MonthTotal[];
  receipts: Receipt[];
}

/** The receipts by month, newest first, each with its sums (refunds are negative, so they count off). */
export function groupByMonth(receipts: Receipt[]): ReceiptMonth[] {
  const months = new Map<string, Receipt[]>();
  for (const receipt of [...receipts].sort((a, b) => b.date.localeCompare(a.date))) {
    const month = receipt.date.slice(0, 7);
    months.set(month, [...(months.get(month) ?? []), receipt]);
  }
  return [...months].map(([month, items]) => {
    const sums = new Map<string, { total: number; count: number }>();
    for (const { currency, amount } of items) {
      const sum = sums.get(currency) ?? { total: 0, count: 0 };
      sums.set(currency, { total: sum.total + amount, count: sum.count + 1 });
    }
    const totals = [...sums]
      .sort(([a, x], [b, y]) => y.count - x.count || a.localeCompare(b))
      .map(([currency, { total }]) => ({ currency, total }));
    return { month, totals, receipts: items };
  });
}

/** A span of days: `after` inclusive, `before` exclusive, both `YYYY-MM-DD`. */
export interface Span {
  after: string;
  before: string;
}

const pad = (n: number) => String(n).padStart(2, "0");

/** A whole year, or one month of it (`month` 1–12). */
export function spanOf(year: number, month?: number): Span {
  if (!month) return { after: `${year}-01-01`, before: `${year + 1}-01-01` };
  const next = month === 12 ? `${year + 1}-01-01` : `${year}-${pad(month + 1)}-01`;
  return { after: `${year}-${pad(month)}-01`, before: next };
}

/** From one day to another, both included, as a span; null when `to` comes before `from`. */
export function spanBetween(from: string, to: string): Span | null {
  if (!from || !to || to < from) return null;
  const [y, m, d] = to.split("-").map(Number) as [number, number, number];
  const next = new Date(Date.UTC(y, m - 1, d + 1));
  return { after: from, before: next.toISOString().slice(0, 10) };
}
