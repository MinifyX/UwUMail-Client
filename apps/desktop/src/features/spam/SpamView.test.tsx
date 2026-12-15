import "@/test/dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { DemoSpam } from "@/backend/demo-spam";
import type { NewsInvocation } from "@/backend/types";
import { i18n } from "@/i18n";
import { useSettings } from "@/state/settings";
import { SpamView } from "./SpamView";
import { useSpamUi } from "./useSpam";

let server = new DemoSpam();
const fake = {
  kind: "tauri",
  listAccounts: vi.fn(async () => []),
  spamAccounts: vi.fn(async () => [{ accountId: "acc", admin: true, portalUrl: "https://mail.example.com" }]),
  spamCall: vi.fn(async (_accountId: string, calls: NewsInvocation[]) => server.call(calls)),
};

vi.mock("@/backend/backend", async (original) => ({
  ...(await original<typeof import("@/backend/backend")>()),
  backend: () => fake,
}));

const wrap = () =>
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <SpamView />
    </QueryClientProvider>,
  );

describe("spam filter view", () => {
  beforeAll(async () => {
    await i18n.changeLanguage("en");
    useSettings.getState().update({ tone: "neutral" });
  });
  beforeEach(() => {
    server = new DemoSpam();
    useSpamUi.setState({ accountId: null, tab: "own" });
    fake.spamCall.mockClear();
  });
  afterEach(cleanup);

  it("shows own senders with their hints and warns before adding a redundant one", async () => {
    wrap();
    // news@example.org is inside the allowed example.org.
    expect(await screen.findByText("inside example.org")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: /With hint/ }));
    expect(screen.queryByText("deals@shop.example")).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "Add" }));
    const dialog = await screen.findByRole("dialog");
    fireEvent.click(within(dialog).getByRole("radio", { name: "Allowed" }));
    fireEvent.change(within(dialog).getByLabelText("Sender"), { target: { value: "shop@example.org" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Save" }));
    expect(await within(dialog).findByText("This rule would change little or nothing:")).toBeTruthy();
    expect(server.rules.some((r) => r.value === "shop@example.org")).toBe(false);
    fireEvent.click(within(dialog).getByRole("button", { name: "Save anyway" }));
    await waitFor(() =>
      expect(server.rules.some((r) => r.value === "shop@example.org" && r.scope === "own")).toBe(true),
    );
  });

  it("cleans up redundant and duplicate server rules", async () => {
    useSpamUi.setState({ tab: "server" });
    wrap();
    await screen.findByText("*casino*");
    fireEvent.click(screen.getByRole("button", { name: "Clean up" }));
    const dialog = await screen.findByRole("dialog");
    fireEvent.click(within(dialog).getByRole("button", { name: "Remove" }));
    // The second partner.example.org for example.com is the duplicate.
    await waitFor(() => expect(server.rules.filter((r) => r.value === "partner.example.org")).toHaveLength(1));
    expect(server.rules.some((r) => r.value === "example.net")).toBe(true);
  });

  it("saves changed settings only, and keeps locked ones closed", async () => {
    useSpamUi.setState({ tab: "settings" });
    wrap();
    const junk = await screen.findByLabelText("Spam from score");
    expect(
      (screen.getByRole("switch", { name: "Check senders (SPF, DKIM, DMARC)" }) as HTMLButtonElement).disabled,
    ).toBe(true);
    fireEvent.change(junk, { target: { value: "7.5" } });
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(server.settings["spam.junk_score"]).toBe(7.5));
    const set = fake.spamCall.mock.calls.find(([, calls]) => calls[0]![0] === "SpamSettings/set");
    expect(set![1][0]![1]).toEqual({ update: { singleton: { "spam.junk_score": 7.5 } } });
  });
});
