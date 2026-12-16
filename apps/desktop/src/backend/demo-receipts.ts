// Made-up receipts for the demo: invented payees on reserved domains, invented numbers and
// amounts. They start over with every reload.

import { BackendError } from "./backend";
import type {
  Receipt,
  ReceiptDocument,
  ReceiptExportInput,
  ReceiptFilter,
  ReceiptPatch,
  ShipmentReceipt,
} from "./types";

type Lang = "de" | "en";

const DAY = 24 * 60 * 60 * 1000;
export const DEMO_GRACE_DAYS = 30;

function dayKey(now: number, days: number): string {
  const date = new Date(now + days * DAY);
  return `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, "0")}-${String(date.getDate()).padStart(2, "0")}`;
}

export function sampleReceipts(lang: Lang, accountId: string, now: number, pixelPartsMail: string | null): Receipt[] {
  const de = lang === "de";
  const at = (days: number) => new Date(now + days * DAY).toISOString();
  const pdf = (name: string): ReceiptDocument => ({
    emailId: null,
    blobId: `demo-${name}`,
    name,
    type: "application/pdf",
    size: 48211,
  });
  const item = (patch: Partial<Receipt> & Pick<Receipt, "id" | "payee" | "amount">, days: number): Receipt => ({
    accountId,
    kind: "payment",
    currency: "EUR",
    payeeAddress: null,
    provider: null,
    method: null,
    transactionId: null,
    orderRef: null,
    invoiceRef: null,
    date: dayKey(now, days),
    business: false,
    merchantRemembered: false,
    shipmentId: null,
    emailIds: [],
    documents: [],
    trashedAt: null,
    purgeAfter: null,
    created: at(days),
    updated: at(days),
    ...patch,
  });
  return [
    item(
      {
        id: "r1",
        payee: "Pixel Parts Shop",
        payeeAddress: "orders@pixelparts.example",
        amount: 4990,
        provider: "paypal",
        method: de ? "PayPal-Guthaben" : "PayPal balance",
        transactionId: "7XK20419DM3381234",
        orderRef: "UWU-2048",
        invoiceRef: "RE-2026-0412",
        business: true,
        emailIds: pixelPartsMail ? [pixelPartsMail] : [],
        documents: [pdf("Rechnung_RE-2026-0412.pdf")],
      },
      -2,
    ),
    item(
      {
        id: "r2",
        payee: "Bücherwurm",
        payeeAddress: "shop@buecherwurm.example",
        amount: 2600,
        provider: "klarna",
        method: de ? "Klarna Rechnung" : "Klarna invoice",
        orderRef: "BW-20419",
        shipmentId: "demo-today",
      },
      -1,
    ),
    item(
      {
        id: "r3",
        payee: "Fahrradladen Speiche",
        amount: 3499,
        provider: "stripe",
        method: "Visa ••4242",
        transactionId: "PI3QX7Y2EXAMPLE0042",
        documents: [pdf("Rechnung_Speiche_1180.pdf")],
      },
      -3,
    ),
    item(
      {
        id: "r4",
        payee: "Hosting-Hafen",
        payeeAddress: "rechnung@hosting-hafen.example",
        kind: "invoice",
        amount: 1190,
        method: de ? "Lastschrift" : "Direct debit",
        invoiceRef: "HH-2026-1201",
        business: true,
        merchantRemembered: true,
        documents: [pdf("HH-2026-1201.pdf")],
      },
      -9,
    ),
    item(
      {
        id: "r5",
        payee: "Kabelkiste",
        kind: "refund",
        amount: -1299,
        provider: "paypal",
        method: "PayPal",
        transactionId: "9RF55120AB7716001",
        orderRef: "KK-40411",
        shipmentId: "demo-pickup",
      },
      -12,
    ),
    item(
      {
        id: "r6",
        payee: "Schriftwerk Type Foundry",
        payeeAddress: "billing@schriftwerk.example",
        amount: 4900,
        currency: "USD",
        provider: "stripe",
        method: "Mastercard ••1234",
        transactionId: "CH3PX0000EXAMPLE77",
        business: true,
        documents: [pdf("schriftwerk-invoice-1077.pdf")],
      },
      -20,
    ),
    item(
      {
        id: "r7",
        payee: "Teeladen Blattwerk",
        amount: 1850,
        provider: "paypal",
        method: "PayPal",
        transactionId: "4HL19077TT2210450",
        orderRef: "TL-7719",
        shipmentId: "demo-way",
      },
      -34,
    ),
    item(
      {
        id: "r8",
        payee: "Hosting-Hafen",
        payeeAddress: "rechnung@hosting-hafen.example",
        kind: "invoice",
        amount: 1190,
        method: de ? "Lastschrift" : "Direct debit",
        invoiceRef: "HH-2026-1101",
        business: true,
        merchantRemembered: true,
        documents: [pdf("HH-2026-1101.pdf")],
      },
      -39,
    ),
    item(
      {
        id: "r9",
        payee: "Kaffee & Kuchen",
        amount: 1240,
        method: "Apple Pay",
      },
      -45,
    ),
    item(
      {
        id: "r10",
        payee: "Büro-Bedarf Klammer",
        payeeAddress: "bestellung@klammer.example",
        amount: 8725,
        provider: "paypal",
        method: "PayPal",
        transactionId: "2BB80122KL5530119",
        orderRef: "BK-120034",
        business: true,
        documents: [pdf("Rechnung_BK-120034.pdf")],
      },
      -70,
    ),
    item(
      {
        id: "r11",
        payee: "Gartenglück",
        amount: 6450,
        provider: "klarna",
        method: de ? "Klarna Ratenkauf" : "Klarna instalments",
        orderRef: "GG-5521",
        shipmentId: "demo-done",
      },
      -130,
    ),
    item(
      {
        id: "r12",
        payee: "Hosting-Hafen",
        payeeAddress: "rechnung@hosting-hafen.example",
        kind: "invoice",
        amount: 1190,
        invoiceRef: "HH-2025-1201",
        business: true,
        merchantRemembered: true,
        documents: [pdf("HH-2025-1201.pdf")],
      },
      -372,
    ),
    // Deleted on purpose a few days ago: waits in the trash.
    item(
      {
        id: "r13",
        payee: "Druckerei Tintenfass",
        payeeAddress: "auftrag@tintenfass.example",
        amount: 3570,
        method: de ? "Überweisung" : "Bank transfer",
        invoiceRef: "TF-3391",
        business: true,
        documents: [pdf("TF-3391.pdf")],
        trashedAt: at(-4),
        purgeAfter: at(DEMO_GRACE_DAYS - 4),
      },
      -60,
    ),
  ];
}

const matches = (receipt: Receipt, text: string) => {
  const needle = text.toLowerCase();
  return [
    receipt.payee,
    receipt.payeeAddress,
    receipt.method,
    receipt.transactionId,
    receipt.orderRef,
    receipt.invoiceRef,
  ].some((field) => field?.toLowerCase().includes(needle));
};

/** The receipts of the demo, kept like the server keeps them. */
export class DemoReceipts {
  private items: Receipt[];
  private urls = new Map<string, string>();

  constructor(
    private readonly lang: Lang,
    accountId: string,
    pixelPartsMail: string | null,
    private readonly changed: () => void,
    now = Date.now(),
  ) {
    this.items = sampleReceipts(lang, accountId, now, pixelPartsMail);
  }

  /** Like `Receipt/query` + `/get`: what the filter names, newest first. */
  list(filter: ReceiptFilter): Receipt[] {
    const text = filter.text?.trim();
    return this.items
      .filter(
        (r) =>
          (r.trashedAt !== null) === (filter.trashed ?? false) &&
          (!filter.after || r.date >= filter.after) &&
          (!filter.before || r.date < filter.before) &&
          (filter.business === undefined || r.business === filter.business) &&
          (!filter.kind || r.kind === filter.kind) &&
          (!filter.emailId || r.emailIds.includes(filter.emailId)) &&
          (!filter.shipmentId || r.shipmentId === filter.shipmentId) &&
          (!text || matches(r, text)),
      )
      .sort((a, b) => b.date.localeCompare(a.date))
      .map((r) => structuredClone(r));
  }

  /** `Shipment.receipts`: the short form for the parcel's card. */
  forShipment(id: string): ShipmentReceipt[] {
    return this.items
      .filter((r) => r.shipmentId === id && !r.trashedAt)
      .map((r) => ({
        id: r.id,
        kind: r.kind,
        amount: r.amount,
        currency: r.currency,
        method: r.method,
        invoice: r.documents.length > 0,
      }));
  }

  private find(id: string): Receipt {
    const found = this.items.find((r) => r.id === id);
    if (!found) throw new BackendError("not_found", "notFound");
    return found;
  }

  update(id: string, patch: ReceiptPatch) {
    const receipt = this.find(id);
    if (patch.business !== undefined) receipt.business = patch.business;
    if (patch.merchantRemembered !== undefined) {
      // Remembering is about the payee: every receipt of it says so, this one becomes business.
      for (const other of this.items) {
        if (other.payee === receipt.payee) other.merchantRemembered = patch.merchantRemembered;
      }
      if (patch.merchantRemembered) receipt.business = true;
    }
    if (patch.restore) {
      receipt.trashedAt = null;
      receipt.purgeAfter = null;
    }
    receipt.updated = new Date().toISOString();
    this.changed();
  }

  /** Gone at once, or a business receipt into the trash: returns until when it waits there. */
  destroy(id: string): string | null {
    const receipt = this.find(id);
    if (receipt.purgeAfter) {
      throw new BackendError("forbidden", `In the trash until ${receipt.purgeAfter}.`);
    }
    if (!receipt.business) {
      this.items = this.items.filter((r) => r !== receipt);
      this.changed();
      return null;
    }
    const now = Date.now();
    receipt.trashedAt = new Date(now).toISOString();
    receipt.purgeAfter = new Date(now + DEMO_GRACE_DAYS * DAY).toISOString();
    this.changed();
    return receipt.purgeAfter;
  }

  /** Where the demo's "Rechnung (PDF)" downloads from: a one-page PDF made here. */
  documentUrl(document: ReceiptDocument): string {
    let url = this.urls.get(document.blobId);
    if (!url) {
      const title = this.lang === "de" ? "Demo-Rechnung" : "Demo invoice";
      url = URL.createObjectURL(new Blob([demoPdf(`${title}: ${document.name}`)], { type: "application/pdf" }));
      this.urls.set(document.blobId, url);
    }
    return url;
  }

  /** The CSV as the server writes it. shortcut: the demo gives the CSV for ZIP too; it keeps no PDFs. */
  export(input: ReceiptExportInput): { url: string; name: string } {
    // Oldest first, like the server's file.
    const rows = this.list({ after: input.after, before: input.before, ...(input.business && { business: true }) });
    rows.reverse();
    const cell = (value: string | null) => {
      // A leading = + - @ would be a formula in a spreadsheet.
      const text = (value ?? "").replace(/^[=+\-@\t\r]/, "'$&");
      return /[;"\n]/.test(text) ? `"${text.replaceAll('"', '""')}"` : text;
    };
    const kinds = { payment: "Zahlung", invoice: "Rechnung", refund: "Erstattung" };
    const lines = [
      "Datum;Art;Empfänger;Betrag;Währung;Zahlungsart;Transaktions-ID;Bestellnummer;Rechnungsnummer;Geschäftlich;Dateien;Betreff",
      ...rows.map((r) =>
        [
          r.date.split("-").reverse().join("."),
          kinds[r.kind],
          cell(r.payee),
          (r.amount / 100).toFixed(2).replace(".", ","),
          r.currency,
          cell(r.method),
          cell(r.transactionId),
          cell(r.orderRef),
          cell(r.invoiceRef),
          r.business ? "ja" : "nein",
          cell(r.documents.map((d) => d.name).join(", ")),
          "",
        ].join(";"),
      ),
    ];
    const name = `${exportName(input.after, input.before)}.csv`;
    const blob = new Blob([`\uFEFF${lines.join("\r\n")}\r\n`], { type: "text/csv" });
    return { url: URL.createObjectURL(blob), name };
  }
}

/** `belege-2026` for a calendar year, `belege-2026-12` for a month, else the first and last day. */
export function exportName(after: string, before: string): string {
  const [y, m] = after.split("-").map(Number) as [number, number];
  if (after.endsWith("-01-01") && before === `${y + 1}-01-01`) return `belege-${y}`;
  const next = m === 12 ? `${y + 1}-01-01` : `${y}-${String(m + 1).padStart(2, "0")}-01`;
  if (after.endsWith("-01") && before === next) return `belege-${after.slice(0, 7)}`;
  const [by, bm, bd] = before.split("-").map(Number) as [number, number, number];
  const last = new Date(Date.UTC(by, bm - 1, bd - 1)).toISOString().slice(0, 10);
  return `belege-${after}_${last}`;
}

/** A one-page PDF with one line of text, so the demo's "Rechnung (PDF)" opens something real. */
export function demoPdf(line: string): string {
  const safe = line.replace(/[^\x20-\x7E]/g, "?").replace(/[()\\]/g, "\\$&");
  const stream = `BT /F1 18 Tf 72 760 Td (${safe}) Tj ET`;
  const objects = [
    "<< /Type /Catalog /Pages 2 0 R >>",
    "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
    "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>",
    `<< /Length ${stream.length} >>\nstream\n${stream}\nendstream`,
    "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
  ];
  let out = "%PDF-1.4\n";
  const offsets = objects.map((body, index) => {
    const offset = out.length;
    out += `${index + 1} 0 obj\n${body}\nendobj\n`;
    return offset;
  });
  const xref = out.length;
  out += `xref\n0 ${objects.length + 1}\n0000000000 65535 f \n`;
  out += offsets.map((offset) => `${String(offset).padStart(10, "0")} 00000 n \n`).join("");
  out += `trailer\n<< /Size ${objects.length + 1} /Root 1 0 R >>\nstartxref\n${xref}\n%%EOF\n`;
  return out;
}
