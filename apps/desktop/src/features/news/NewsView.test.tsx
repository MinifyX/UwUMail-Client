import "@/test/dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { i18n } from "@/i18n";
import { openNewsTarget, useNewsUi } from "./useNews";
import { NewsView } from "./NewsView";

const source = { id: "s1", kind: "feed", title: "Beispiel-Blog", url: "https://example.com/feed", position: 0 };

// One News mailbox with one source; every list answers empty.
vi.mock("@/backend/backend", async (original) => ({
  ...(await original<typeof import("@/backend/backend")>()),
  backend: () =>
    new Proxy(
      {},
      {
        get: (_, key) =>
          key === "newsAccounts"
            ? async () => [{ accountId: "a1" }]
            : key === "newsCall"
              ? async (_account: string, calls: [string][]) =>
                  calls.map(([name]) => [name, { list: name === "NewsSource/get" ? [source] : [], ids: [] }])
              : async () => [],
      },
    ),
}));

vi.mock("@/lib/device", async (original) => ({
  ...(await original<typeof import("@/lib/device")>()),
  useIsPhone: () => true,
}));

describe("News on the phone", () => {
  beforeAll(() => i18n.changeLanguage("en"));
  afterEach(() => {
    cleanup();
    useNewsUi.getState().setView({ kind: "unread" });
  });

  it("opens a source from a notification as its own page with a way back", async () => {
    const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    render(
      <QueryClientProvider client={client}>
        <NewsView />
      </QueryClientProvider>,
    );
    openNewsTarget({ accountId: "a1", sourceId: "s1" });
    expect(
      await screen.findAllByRole("heading", { level: 1, name: "Beispiel-Blog" }, { timeout: 4000 }),
    ).not.toHaveLength(0);
    expect(screen.getByRole("button", { name: /back|zurück/i })).toBeTruthy();
  });
});
