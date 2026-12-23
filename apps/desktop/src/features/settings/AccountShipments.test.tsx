import "@/test/dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import type { Account, IgnoredSender, ShipmentAccount } from "@/backend/types";
import { i18n } from "@/i18n";
import { useSettings } from "@/state/settings";
import { AccountShipments } from "./AccountShipments";

const account = (id: string): Account => ({
  id,
  name: id,
  email: `${id}@example.org`,
  displayName: "Mini",
  color: "pink",
  auth: "password",
  status: { state: "idle" },
  protocol: "jmap",
  protocols: ["jmap"],
});

let entries: ShipmentAccount[] = [];
let ignored: IgnoredSender[] = [];
let learned: IgnoredSender[] = [];
const fake = {
  shipmentAccounts: vi.fn(async () => entries),
  saveUserSettings: vi.fn(async (accountId: string, patch: Record<string, unknown>) => {
    entries = entries.map((e) => (e.accountId === accountId ? { ...e, on: patch.shipments === "on" } : e));
    return { ok: true as const };
  }),
  loadUserSettings: vi.fn(async () => ({ state: "1", values: {} })),
  shipmentIgnored: vi.fn(async (_accountId: string, remove: string[] = []) => {
    ignored = ignored.filter((row) => !remove.includes(row.id));
    return ignored;
  }),
  shipmentLearned: vi.fn(async (_accountId: string, remove: string[] = []) => {
    learned = learned.filter((row) => !remove.includes(row.id));
    return learned;
  }),
};

vi.mock("@/backend/backend", async (original) => ({
  ...(await original<typeof import("@/backend/backend")>()),
  backend: () => fake,
}));

const renderBlock = (id: string) =>
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <AccountShipments account={account(id)} />
    </QueryClientProvider>,
  );

describe("a mailbox's parcel detection", () => {
  beforeAll(async () => {
    await i18n.changeLanguage("en");
    useSettings.getState().update({ tone: "neutral" });
  });
  beforeEach(() => {
    vi.clearAllMocks();
    entries = [
      { accountId: "uwu", on: true, switchable: true, recognize: false },
      { accountId: "imap", on: true, switchable: false, recognize: false },
    ];
    ignored = [];
    learned = [];
  });
  afterEach(cleanup);

  it("is left out where the server can't switch parcels", async () => {
    renderBlock("imap");
    await waitFor(() => expect(fake.shipmentAccounts).toHaveBeenCalled());
    expect(screen.queryByRole("switch")).toBeNull();
  });

  it("asks before switching off, starts on Cancel and keeps them on when cancelled", async () => {
    renderBlock("uwu");
    fireEvent.click(await screen.findByRole("switch", { name: /Parcels & receipts/ }));
    expect(await screen.findByText(/uwu@example\.org/)).toBeTruthy();
    const cancel = screen.getByRole("button", { name: "Cancel" });
    await waitFor(() => expect(document.activeElement).toBe(cancel));
    fireEvent.click(cancel);
    expect(fake.saveUserSettings).not.toHaveBeenCalled();
    expect(screen.getByRole("switch", { name: /Parcels & receipts/ }).getAttribute("aria-checked")).toBe("true");
  });

  it("switches off on the server after the confirmation", async () => {
    renderBlock("uwu");
    fireEvent.click(await screen.findByRole("switch", { name: /Parcels & receipts/ }));
    fireEvent.click(await screen.findByRole("button", { name: "Turn off and delete" }));
    await waitFor(() => expect(fake.saveUserSettings).toHaveBeenCalledWith("uwu", { shipments: "off" }));
    await waitFor(() =>
      expect(screen.getByRole("switch", { name: /Parcels & receipts/ }).getAttribute("aria-checked")).toBe("false"),
    );
  });

  it("keeps tracking mail in the archive unless switched off", async () => {
    renderBlock("uwu");
    const archive = await screen.findByRole("switch", { name: /Archive shipping mail/ });
    expect(archive.getAttribute("aria-checked")).toBe("true");
    fireEvent.click(archive);
    await waitFor(() => expect(fake.saveUserSettings).toHaveBeenCalledWith("uwu", { shipmentArchive: "off" }));
  });

  it("lists the ignored senders and takes one off", async () => {
    ignored = [{ id: "i1", sender: "versand@shop.example" }];
    renderBlock("uwu");
    fireEvent.click(await screen.findByRole("button", { name: "Recognize parcels from versand@shop.example again" }));
    await waitFor(() => expect(fake.shipmentIgnored).toHaveBeenCalledWith("uwu", ["i1"]));
    await waitFor(() => expect(screen.queryByText("versand@shop.example")).toBeNull());
  });

  it("lists the learned parcel senders only where the server learns them, and takes one off", async () => {
    learned = [{ id: "l1", sender: "ankuendigung@carrier.example" }];
    renderBlock("uwu");
    await screen.findByText("Parcels & receipts");
    expect(fake.shipmentLearned).not.toHaveBeenCalled();
    cleanup();

    entries = entries.map((e) => (e.accountId === "uwu" ? { ...e, recognize: true } : e));
    renderBlock("uwu");
    fireEvent.click(await screen.findByRole("button", { name: "Stop always checking ankuendigung@carrier.example" }));
    await waitFor(() => expect(fake.shipmentLearned).toHaveBeenCalledWith("uwu", ["l1"]));
    await waitFor(() => expect(screen.queryByText("ankuendigung@carrier.example")).toBeNull());
  });
});
