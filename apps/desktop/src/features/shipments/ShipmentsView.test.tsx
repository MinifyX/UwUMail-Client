import "@/test/dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { i18n } from "@/i18n";
import { useSettings } from "@/state/settings";
import { ShipmentsView } from "./ShipmentsView";

const shipments = vi.fn(async (hidden?: boolean): Promise<unknown[]> => (hidden ? [] : []));
// Anything else the view asks for: nothing.
const fake = new Proxy({ kind: "tauri", shipments } as Record<string, unknown>, {
  get: (target, key: string) => target[key] ?? (async () => []),
});

vi.mock("@/backend/backend", async (original) => ({
  ...(await original<typeof import("@/backend/backend")>()),
  backend: () => fake,
}));

describe("parcels view", () => {
  beforeAll(async () => {
    await i18n.changeLanguage("en");
    useSettings.getState().update({ tone: "neutral" });
  });
  afterEach(cleanup);

  // iPhone, first open: the server couldn't be asked yet. That is no "no parcels".
  it("shows a failed load with a retry, not 'no parcels'", async () => {
    shipments.mockImplementation(async (hidden) => {
      if (hidden) return [];
      throw new Error("offline");
    });
    render(
      <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
        <ShipmentsView />
      </QueryClientProvider>,
    );
    expect(await screen.findByText("The parcels couldn't be loaded.")).toBeTruthy();
    expect(screen.queryByText(i18n.t("shipments.empty.title"))).toBeNull();
    shipments.mockImplementation(async () => []);
    fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    expect(await screen.findByText(i18n.t("shipments.empty.title"))).toBeTruthy();
  });
});
