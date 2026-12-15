// The demo's UwUDocs: invented documents, two of them filed from the demo's receipts (same blob
// ids), so the Dokumente view shows one row with both marks. They start over with every reload.

import { BackendError } from "./backend";
import { demoPdf } from "./demo-receipts";
import type { UwuDocsArea, UwuDocsDocument, UwuDocsLibrary, UwuDocsMailPart } from "./types";

type Lang = "de" | "en";
const DAY = 24 * 60 * 60 * 1000;

const day = (now: number, days: number) => new Date(now + days * DAY).toISOString().slice(0, 10);

export function sampleDocuments(lang: Lang, now: number): UwuDocsDocument[] {
  const de = lang === "de";
  const doc = (
    id: string,
    filename: string,
    days: number,
    fields: UwuDocsDocument["fields"],
    areas: string[],
    source: UwuDocsMailPart | null = null,
  ): UwuDocsDocument => ({
    id: id.padEnd(64, "0"),
    filename,
    contentType: filename.endsWith(".pdf") ? "application/pdf" : "message/rfc822",
    createdAt: Math.floor((now + days * DAY) / 1000),
    status: "done",
    fields: fields && { ...fields, date: day(now, days) },
    areas,
    areaByHand: false,
    source,
  });
  return [
    doc(
      "a1",
      "Rechnung_RE-2026-0412.pdf",
      -2,
      {
        kind: "invoice",
        title: de ? "Rechnung Pixel Parts" : "Pixel Parts invoice",
        sender: "Pixel Parts Shop",
        total_cents: 4990,
      },
      ["work"],
      { emailId: null, blobId: "demo-Rechnung_RE-2026-0412.pdf" },
    ),
    doc(
      "a2",
      "HH-2026-1201.pdf",
      -9,
      {
        kind: "invoice",
        title: de ? "Rechnung Hosting-Hafen" : "Hosting-Hafen invoice",
        sender: "Hosting-Hafen",
        total_cents: 1190,
      },
      ["work"],
      { emailId: null, blobId: "demo-HH-2026-1201.pdf" },
    ),
    doc(
      "b1",
      de ? "Lohnabrechnung.pdf" : "Payslip.pdf",
      -5,
      { kind: "payslip", title: de ? "Lohnabrechnung" : "Payslip", sender: "Lohnbüro Taler" },
      ["work"],
    ),
    doc(
      "b2",
      de ? "Arztbericht.pdf" : "Medical report.pdf",
      -12,
      { kind: "medical", title: de ? "Arztbericht Orthopädie" : "Orthopaedic report", sender: "Praxis am Park" },
      ["health"],
    ),
    doc(
      "b3",
      de ? "Steuerbescheid.pdf" : "Tax assessment.pdf",
      -40,
      {
        kind: "tax",
        title: de ? "Steuerbescheid" : "Tax assessment",
        sender: de ? "Finanzamt Musterstadt" : "Tax office",
      },
      ["home"],
    ),
    doc("b4", "scan-0042.pdf", -1, null, []),
  ];
}

export class DemoUwudocs {
  private documents: UwuDocsDocument[];
  private loggedIn = false;
  private urls = new Map<string, string>();
  /** The receipts' PDFs the server filed, like its `UwUDocs/filed`. */
  private filed: UwuDocsMailPart[] = [
    { emailId: null, blobId: "demo-Rechnung_RE-2026-0412.pdf" },
    { emailId: null, blobId: "demo-HH-2026-1201.pdf" },
  ];

  constructor(private readonly lang: Lang) {
    this.documents = sampleDocuments(lang, Date.now());
  }

  private areas(): UwuDocsArea[] {
    const de = this.lang === "de";
    return [
      { id: "work", name: de ? "Arbeit" : "Work" },
      { id: "home", name: de ? "Wohnung" : "Home" },
      { id: "health", name: de ? "Gesundheit" : "Health" },
    ];
  }

  library(accountId: string, url: string): UwuDocsLibrary {
    const base = { accountId, url, error: null, filed: this.filed.map((part) => ({ ...part })) };
    if (!this.loggedIn) return { ...base, state: "loggedOut", documents: [], areas: [] };
    return {
      ...base,
      state: "ok",
      documents: this.documents.map((d) => ({ ...d, areas: [...d.areas] })),
      areas: this.areas(),
    };
  }

  login(name: string, password: string) {
    if (!name.trim() || !password) throw new BackendError("auth_failed", "Name oder Passwort stimmt nicht.");
    this.loggedIn = true;
  }

  logout() {
    this.loggedIn = false;
  }

  private find(id: string) {
    if (!this.loggedIn) throw new BackendError("sign_in_again", "Bei UwUDocs anmelden.");
    const document = this.documents.find((d) => d.id === id);
    if (!document) throw new BackendError("not_found", "Nicht gefunden.");
    return document;
  }

  fileUrl(id: string): string {
    const document = this.find(id);
    let url = this.urls.get(id);
    if (!url) {
      url = URL.createObjectURL(new Blob([demoPdf(`UwUDocs: ${document.filename}`)], { type: "application/pdf" }));
      this.urls.set(id, url);
    }
    return url;
  }

  delete(id: string) {
    this.find(id);
    this.documents = this.documents.filter((d) => d.id !== id);
  }

  setArea(id: string, areas: string[] | null) {
    const document = this.find(id);
    document.areaByHand = areas !== null;
    // Back to automatic: the demo sorts nothing, so it keeps what it had.
    if (areas) document.areas = areas.filter((area) => this.areas().some((a) => a.id === area));
  }

  /** Like the server: refuses a second time unless `again`, then notes it as filed. */
  send(part: UwuDocsMailPart, again: boolean) {
    const same = (p: UwuDocsMailPart) =>
      p.blobId === part.blobId && (part.blobId !== null || p.emailId === part.emailId);
    if (!again && this.filed.some(same)) throw new BackendError("already_filed", "Das liegt schon in UwUDocs.");
    if (!this.filed.some(same)) this.filed.push(part);
  }
}
