import "@/test/dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeAll, expect, it, vi } from "vitest";
import { i18n } from "@/i18n";
import { NewsReader } from "./NewsReader";

const newsEmail = vi.fn();
vi.mock("@/backend/backend", async (original) => ({
  ...(await original<typeof import("@/backend/backend")>()),
  backend: () => new Proxy({}, { get: (_, key) => (key === "newsEmail" ? newsEmail : async () => []) }),
}));
vi.mock("./useNews", async (original) => ({
  ...(await original<typeof import("./useNews")>()),
  useNewsItem: () => ({
    data: { id: "n1", sourceId: "s1", emailId: "e1", title: "Newsletter", publishedAt: "2026-09-18T12:00:00Z" },
  }),
}));

beforeAll(() => i18n.changeLanguage("en"));
afterEach(cleanup);

it("offers another try when a newsletter's mail can't be loaded, instead of calling it missing", async () => {
  newsEmail.mockRejectedValueOnce(new Error("no connection")).mockResolvedValue(null);
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={client}>
      <NewsReader accountId="a1" itemId="n1" />
    </QueryClientProvider>,
  );
  fireEvent.click(await screen.findByRole("button", { name: i18n.t("common.retry") }));
  expect(await screen.findByText(i18n.t("news.newsletterMissing"))).toBeTruthy();
});
