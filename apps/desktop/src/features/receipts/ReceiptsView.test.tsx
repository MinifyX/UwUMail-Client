import "@/test/dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import type { Receipt, ReceiptList } from "@/backend/types";
import { i18n } from "@/i18n";
import { useSettings } from "@/state/settings";
import { ReceiptMailCard } from "./ReceiptMailCard";
import { ReceiptsView } from "./ReceiptsView";

const fake = {
  kind: "tauri",
  receiptAccounts: vi.fn(async () => [{ accountId: "acc", graceDays: 30, retentionYears: 10, exportFormats: ["csv"] }]),
  receipts: vi.fn(async (): Promise<ReceiptList> => ({ receipts: [], complete: true })),
  saveReceiptDocument: vi.fn(async () => true),
};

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
});
