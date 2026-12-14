import "@/test/dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { BackendError } from "@/backend/backend";
import type { Receipt } from "@/backend/types";
import { i18n } from "@/i18n";
import { useSettings } from "@/state/settings";
import { useToasts } from "@/state/toasts";
import { DeleteReceipt } from "./DeleteReceipt";

const fake = {
  kind: "tauri",
  receiptAccounts: vi.fn(async () => [{ accountId: "acc", graceDays: 30, retentionYears: 10, exportFormats: ["csv"] }]),
  deleteReceipt: vi.fn(async (): Promise<string | null> => null),
  updateReceipt: vi.fn(async () => {}),
};

vi.mock("@/backend/backend", async (original) => ({
  ...(await original<typeof import("@/backend/backend")>()),
  backend: () => fake,
}));

const receipt = (business: boolean): Receipt => ({
  accountId: "acc",
  id: "r1",
  kind: "payment",
  amount: 2600,
  currency: "EUR",
  payee: "Beispielhandel-Nord",
  payeeAddress: null,
  provider: null,
  method: "PayPal",
  transactionId: null,
  orderRef: null,
  invoiceRef: null,
  date: "2026-12-12",
  business,
  merchantRemembered: false,
  shipmentId: null,
  emailIds: [],
  documents: [],
  trashedAt: null,
  purgeAfter: null,
  created: "2026-12-12T10:00:00Z",
  updated: "2026-12-12T10:00:00Z",
});

function renderDelete(business: boolean) {
  const onClose = vi.fn();
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={client}>
      <DeleteReceipt receipt={receipt(business)} onClose={onClose} />
    </QueryClientProvider>,
  );
  return onClose;
}

const lastToast = () => useToasts.getState().toasts.at(-1);

describe("deleting a receipt", () => {
  beforeAll(async () => {
    await i18n.changeLanguage("en");
    useSettings.getState().update({ tone: "neutral" });
  });
  beforeEach(() => {
    vi.clearAllMocks();
    useToasts.setState({ toasts: [] });
  });
  afterEach(cleanup);

  it("asks once for a private receipt, then it is gone", async () => {
    const onClose = renderDelete(false);
    expect(screen.getByText("Delete receipt?")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Delete" }));
    await waitFor(() => expect(fake.deleteReceipt).toHaveBeenCalledWith("acc", "r1"));
    await waitFor(() => expect(onClose).toHaveBeenCalled());
    expect(lastToast()).toMatchObject({ message: "Receipt deleted", tone: "success" });
  });

  it("asks twice for a business receipt and says until when it waits in the trash", async () => {
    fake.deleteReceipt.mockResolvedValueOnce("2027-01-11");
    renderDelete(true);
    expect(screen.getByText(/German law \(GoBD\)/)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Delete anyway" }));
    const final = await screen.findByRole("button", { name: "Move to trash (30 days)" });
    // Locked until the box says there is a copy elsewhere.
    expect((final as HTMLButtonElement).disabled).toBe(true);
    fireEvent.click(final);
    expect(fake.deleteReceipt).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("checkbox", { name: /kept a copy/ }));
    fireEvent.click(final);
    await waitFor(() => expect(fake.deleteReceipt).toHaveBeenCalledWith("acc", "r1"));
    await waitFor(() => expect(lastToast()?.message).toMatch(/^In the trash until .*2027/));
  });

  it("explains a refused delete of a receipt already in the trash", async () => {
    fake.deleteReceipt.mockRejectedValueOnce(new BackendError("forbidden", "In the trash until 2027-01-11."));
    renderDelete(false);
    fireEvent.click(screen.getByRole("button", { name: "Delete" }));
    await waitFor(() => expect(lastToast()?.tone).toBe("error"));
    expect(lastToast()?.message).toMatch(/already in the trash/);
  });
});
