import "@/test/dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { i18n } from "@/i18n";
import { useUi } from "@/state/ui";
import { MobileShell } from "./MobileShell";

// No mailbox offers calendars; everything else answers empty.
vi.mock("@/backend/backend", async (original) => ({
  ...(await original<typeof import("@/backend/backend")>()),
  backend: () =>
    new Proxy(
      {},
      {
        get: (_, key) => (key === "calendarsAvailable" ? async () => false : async () => []),
      },
    ),
}));

function renderShell() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={client}>
      <MobileShell />
    </QueryClientProvider>,
  );
}

describe("MobileShell on the iPhone", () => {
  beforeAll(() => i18n.changeLanguage("en"));
  afterEach(() => {
    cleanup();
    useUi.setState({ section: "mail", settingsOpen: null, settingsListOpen: false, selectedThreadId: null });
  });

  it("keeps calendar and contacts in the tab bar, the settings behind the avatar", async () => {
    renderShell();
    const bar = await screen.findByRole("navigation", { name: i18n.t("nav.apps") });
    const names = [...bar.querySelectorAll("button")].map((button) => button.textContent);
    expect(names).toEqual(["Mail", "Calendar", "Contacts"]);
  });

  it("says what is missing when no mailbox has a calendar", async () => {
    renderShell();
    fireEvent.click(await screen.findByRole("button", { name: /Calendar/ }));
    expect(await screen.findByText("No calendar yet")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Open mailboxes" }));
    expect(useUi.getState().settingsOpen).toBe("accounts");
  });

  it("keeps the tab bar on a contact opened from a mail", async () => {
    renderShell();
    await screen.findByRole("navigation", { name: i18n.t("nav.apps") });
    act(() => {
      useUi.getState().selectThread("t1");
      useUi.getState().setSection("contacts");
    });
    expect(await screen.findByRole("navigation", { name: i18n.t("nav.apps") })).toBeTruthy();
  });
});
