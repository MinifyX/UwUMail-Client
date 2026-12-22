import "@/test/dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import type { Receipt, ReceiptList, UwuDocsDocument, UwuDocsLibrary } from "@/backend/types";
import { i18n } from "@/i18n";
import { useSettings } from "@/state/settings";
import { ReceiptMailCard } from "./ReceiptMailCard";
import { ReceiptsView } from "./ReceiptsView";

const fake = {
  kind: "tauri",
  receiptAccounts: vi.fn(async () => [{ accountId: "acc", graceDays: 30, retentionYears: 10, exportFormats: ["csv"] }]),
  receipts: vi.fn(async (): Promise<ReceiptList> => ({ receipts: [], complete: true })),
  saveReceiptDocument: vi.fn(async () => true),
  uwudocsLibraries: vi.fn(async (): Promise<UwuDocsLibrary[]> => []),
  uwudocsLogin: vi.fn(async () => {}),
  receiptDocument: vi.fn(() => new Promise(() => {})),
  uwudocsDocument: vi.fn(() => new Promise(() => {})),
};

const library = (patch: Partial<UwuDocsLibrary> = {}): UwuDocsLibrary => ({
  accountId: "acc",
  url: "https://docs.example.com",
  state: "ok",
  error: null,
  documents: [],
  areas: [{ id: "work", name: "Work" }],
  filed: [],
  ...patch,
});

const doc = (id: string, title: string, source: UwuDocsDocument["source"] = null): UwuDocsDocument => ({
  id,
  filename: `${id}.pdf`,
  contentType: "application/pdf",
  createdAt: Math.floor(Date.now() / 1000),
  status: "done",
  fields: { title },
  areas: ["work"],
  areaByHand: false,
  source,
});

vi.mock("@/backend/backend", async (original) => ({
  ...(await original<typeof import("@/backend/backend")>()),
  backend: () => fake,
}));

const receipt = (patch: Partial<Receipt> = {}): Receipt => ({
  accountId: "acc",
  id: "r1",
  kind: "payment",
  amount: 2600,
  currency: "EUR",
  payee: "Beispielhandel-Nord",
  payeeAddress: null,
  provider: null,
  method: null,
  transactionId: null,
  orderRef: null,
  invoiceRef: null,
  date: new Date().toISOString().slice(0, 10),
  business: false,
  merchantRemembered: false,
  shipmentId: null,
  emailIds: ["e1"],
  documents: [],
  trashedAt: null,
  purgeAfter: null,
  created: "2026-12-12T10:00:00Z",
  updated: "2026-12-12T10:00:00Z",
  ...patch,
});

const wrap = (node: React.ReactNode) =>
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      {node}
    </QueryClientProvider>,
  );

describe("receipts view", () => {
  beforeAll(async () => {
    await i18n.changeLanguage("en");
    useSettings.getState().update({ tone: "neutral" });
  });
  beforeEach(() => {
    vi.clearAllMocks();
    fake.receipts.mockReset();
    fake.receipts.mockResolvedValue({ receipts: [], complete: true });
    fake.uwudocsLibraries.mockResolvedValue([]);
  });
  afterEach(cleanup);

  it("shows a failed load with a retry, not an empty list", async () => {
    fake.receipts.mockRejectedValueOnce(new Error("down"));
    wrap(<ReceiptsView />);
    expect(await screen.findByText("The receipts couldn't be loaded.")).toBeTruthy();
    expect(screen.queryByText("No receipts yet")).toBeNull();
    fake.receipts.mockResolvedValueOnce({ receipts: [receipt()], complete: true });
    fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    expect((await screen.findAllByText("Beispielhandel-Nord")).length).toBeGreaterThan(0);
  });

  it("shows a failed load when the mailboxes with receipts couldn't be asked, then loads on retry", async () => {
    fake.receiptAccounts.mockRejectedValueOnce(new Error("offline"));
    wrap(<ReceiptsView />);
    expect(await screen.findByText("The receipts couldn't be loaded.")).toBeTruthy();
    expect(screen.queryByText("No receipts yet")).toBeNull();
    fake.receipts.mockResolvedValueOnce({ receipts: [receipt()], complete: true });
    fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    expect((await screen.findAllByText("Beispielhandel-Nord")).length).toBeGreaterThan(0);
  });

  it("shows a failed load of the trash, too", async () => {
    wrap(<ReceiptsView />);
    const trash = await screen.findByRole("button", { name: "Trash" });
    await screen.findByText("No receipts yet");
    fake.receipts.mockRejectedValueOnce(new Error("down"));
    fireEvent.click(trash);
    expect(await screen.findByText("The receipts couldn't be loaded.")).toBeTruthy();
    expect(screen.queryByText("The trash is empty.")).toBeNull();
  });

  it("warns when not all receipts are loaded", async () => {
    fake.receipts.mockResolvedValue({ receipts: [receipt()], complete: false });
    wrap(<ReceiptsView />);
    expect(await screen.findByText(/Not all receipts are loaded/)).toBeTruthy();
  });

  it("offers no remembering for a receipt without payee and address", async () => {
    const nameless = receipt({ payee: "" });
    fake.receipts.mockResolvedValue({ receipts: [nameless], complete: true });
    wrap(<ReceiptMailCard emailId="e1" />);
    await waitFor(() => expect(fake.receipts).toHaveBeenCalled());
    // The card itself is there (its business pill), only the checkbox is not.
    await screen.findByRole("button", { name: "Business" });
    expect(screen.queryByRole("checkbox", { name: /remember/i })).toBeNull();
  });

  it("offers it with a payee, and no PDF button without documents", async () => {
    fake.receipts.mockResolvedValue({ receipts: [receipt()], complete: true });
    wrap(<ReceiptMailCard emailId="e1" />);
    expect(await screen.findByRole("checkbox", { name: /remember/i })).toBeTruthy();
    expect(screen.queryByText("Invoice (PDF)")).toBeNull();
  });

  it("saves the invoice of its own mailbox through the save dialog", async () => {
    const pdf = { emailId: "e1", blobId: "B1", name: "R.pdf", type: "application/pdf", size: 1 };
    fake.receipts.mockResolvedValue({ receipts: [receipt({ documents: [pdf] })], complete: true });
    wrap(<ReceiptMailCard emailId="e1" />);
    fireEvent.click(await screen.findByRole("button", { name: "Invoice (PDF)" }));
    await waitFor(() => expect(fake.saveReceiptDocument).toHaveBeenCalledWith("acc", pdf));
  });

  it("logs in to UwUDocs from the Dokumente view, with name and password", async () => {
    fake.receipts.mockResolvedValue({ receipts: [receipt()], complete: true });
    fake.uwudocsLibraries.mockResolvedValue([library({ state: "loggedOut", areas: [] })]);
    wrap(<ReceiptsView />);
    expect(await screen.findByText("Not logged in here")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Log in" }));
    fireEvent.change(await screen.findByLabelText("Name"), { target: { value: "mini" } });
    fireEvent.change(screen.getByLabelText("Password"), { target: { value: "geheim" } });
    fireEvent.click(screen.getAllByRole("button", { name: "Log in to UwUDocs" }).at(-1)!);
    await waitFor(() => expect(fake.uwudocsLogin).toHaveBeenCalledWith("acc", "mini", "geheim"));
  });

  it("lists UwUDocs documents with the receipts, one row for a filed receipt", async () => {
    const pdf = { emailId: "e1", blobId: "B1", name: "R.pdf", type: "application/pdf", size: 1 };
    const other = receipt({ id: "r2", payee: "Beispielladen-Süd", emailIds: ["e2"] });
    fake.receipts.mockResolvedValue({ receipts: [receipt({ documents: [pdf] }), other], complete: true });
    fake.uwudocsLibraries.mockResolvedValue([
      library({
        documents: [doc("d1", "Invoice Nord", { emailId: null, blobId: "B1" }), doc("d2", "Payslip")],
        filed: [{ emailId: null, blobId: "B1" }],
      }),
    ]);
    wrap(<ReceiptsView />);
    expect(await screen.findByText("Payslip")).toBeTruthy();
    // The filed receipt and its document are one row, marked; its document's title is no row of its own.
    expect(screen.queryByText("Invoice Nord")).toBeNull();
    expect(screen.getAllByText("UwUDocs").length).toBeGreaterThan(0);
    fireEvent.click(screen.getByRole("button", { name: /Not in UwUDocs/ }));
    await waitFor(() => expect(screen.queryByText("Payslip")).toBeNull());
    expect(screen.getAllByText("Beispielladen-Süd").length).toBeGreaterThan(0);
    expect(screen.getByRole("checkbox", { name: "Select Beispielladen-Süd" })).toBeTruthy();
  });
});
