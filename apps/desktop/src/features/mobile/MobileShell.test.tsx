import "@/test/dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { i18n } from "@/i18n";
import { useUi } from "@/state/ui";
import { MobileShell } from "./MobileShell";

// No mailbox offers calendars; everything else answers empty.
const calendarsAvailable = vi.fn(async () => false);
vi.mock("@/backend/backend", async (original) => ({
  ...(await original<typeof import("@/backend/backend")>()),
  backend: () =>
    new Proxy(
      {},
      {
        get: (_, key) =>
          key === "calendarsAvailable"
            ? calendarsAvailable
            : key === "listThreads"
              ? async () => ({ threads: [], nextCursor: null })
              : async () => [],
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
    useUi.setState({
      section: "mail",
      settingsOpen: null,
      settingsListOpen: false,
      settingsFormDirty: false,
      selectedThreadId: null,
    });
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

  it("asks once more whether there is a calendar when the tab says there is none", async () => {
    calendarsAvailable.mockClear();
    renderShell();
    fireEvent.click(await screen.findByRole("button", { name: /Calendar/ }));
    await screen.findByText("No calendar yet");
    await waitFor(() => expect(calendarsAvailable).toHaveBeenCalledTimes(2));
  });

  it("reaches the settings and the app lock from the inbox it opens on", async () => {
    renderShell();
    // The app opens on the inbox: the avatar is there too, not only on the overview.
    fireEvent.click(await screen.findByRole("button", { name: i18n.t("nav.accounts") }));
    fireEvent.click(await screen.findByRole("button", { name: i18n.t("settings.security") }));
    expect(useUi.getState().settingsOpen).toBe("security");
  });

  it("asks before a tab throws away a half-filled settings form", async () => {
    renderShell();
    await screen.findByRole("navigation", { name: i18n.t("nav.apps") });
    act(() => {
      useUi.getState().openSettings("accounts");
      useUi.getState().setSettingsFormDirty(true);
    });
    const bar = await screen.findByRole("navigation", { name: i18n.t("nav.apps") });
    fireEvent.click(within(bar).getByRole("button", { name: /Contacts/ }));
    const discard = await screen.findByRole("button", { name: i18n.t("discardChanges.discard") });
    expect(useUi.getState().settingsOpen).toBe("accounts");
    fireEvent.click(discard);
    expect(useUi.getState().settingsOpen).toBeNull();
    expect(useUi.getState().section).toBe("contacts");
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
