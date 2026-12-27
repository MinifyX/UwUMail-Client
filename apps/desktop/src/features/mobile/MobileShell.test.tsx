import "@/test/dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeAll, describe, expect, it, onTestFinished, vi } from "vitest";
import { i18n } from "@/i18n";
import { useUi } from "@/state/ui";
import { MobileShell } from "./MobileShell";

// No mailbox offers calendars; everything else answers empty.
const calendarsAvailable = vi.fn(async () => false);
const listThreads = vi.fn(async () => ({ threads: [] as object[], nextCursor: null }));
vi.mock("@/backend/backend", async (original) => ({
  ...(await original<typeof import("@/backend/backend")>()),
  backend: () =>
    new Proxy(
      {},
      {
        get: (_, key) =>
          key === "calendarsAvailable" ? calendarsAvailable : key === "listThreads" ? listThreads : async () => [],
      },
    ),
}));

// The shell only runs on phones: its tabs take their phone layout here too.
vi.mock("@/lib/device", async (original) => ({
  ...(await original<typeof import("@/lib/device")>()),
  useIsPhone: () => true,
}));

const thread = (id: string) => ({
  id,
  accountIds: ["a1"],
  subject: id,
  participants: [{ name: "Emma", email: "emma@example.com" }],
  snippet: "",
  lastDate: "2026-09-18T12:00:00Z",
  messageCount: 1,
  unreadCount: 0,
  flagged: false,
  hasAttachments: false,
  hasDraft: false,
});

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

  it("takes the focus into an open mail and back to its row", async () => {
    listThreads.mockResolvedValue({ threads: [thread("t1"), thread("t2")], nextCursor: null });
    onTestFinished(() => {
      listThreads.mockResolvedValue({ threads: [], nextCursor: null });
    });
    const { container } = renderShell();
    const row = await waitFor(() => {
      const found = container.querySelector<HTMLElement>('[data-thread-id="t2"] button');
      expect(found).toBeTruthy();
      return found!;
    });
    row.focus();
    act(() => useUi.setState({ selectedThreadId: "t2" }));
    expect(document.activeElement?.className).toContain("z-30");
    act(() => useUi.setState({ selectedThreadId: null }));
    expect(document.activeElement).toBe(row);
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

  it("puts a tab's areas above the tab bar and its search top right", async () => {
    calendarsAvailable.mockResolvedValue(true);
    onTestFinished(() => {
      calendarsAvailable.mockResolvedValue(false);
    });
    const { container } = renderShell();
    // Mail: search is a round button in the bar on top, none sits beside the tab bar.
    await screen.findByRole("navigation", { name: i18n.t("nav.apps") });
    expect(container.querySelector(".uwu-searchbutton")).toBeNull();
    expect(screen.getAllByRole("button", { name: i18n.t("list.search") }).length).toBeGreaterThan(0);
    expect(container.querySelector(".uwu-tabbar-above")).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: /Calendar/ }));
    // The calendar tab loads lazily: give it time on a busy machine.
    const above = await waitFor(
      () => {
        const slot = container.querySelector<HTMLElement>(".uwu-tabbar-above");
        expect(slot?.querySelector('[role="radiogroup"]')).toBeTruthy();
        return slot!;
      },
      { timeout: 4000 },
    );
    expect(within(above).getByRole("radio", { name: "List" })).toBeTruthy();
    expect(screen.getByRole("heading", { level: 1, name: "Calendar" })).toBeTruthy();
    // The avatar is on every tab.
    expect(screen.getByRole("button", { name: i18n.t("nav.accounts") })).toBeTruthy();
  });

  it("closes the search with the back gesture instead of leaving the app", async () => {
    renderShell();
    await screen.findByRole("navigation", { name: i18n.t("nav.apps") });
    fireEvent.click(screen.getAllByRole("button", { name: i18n.t("list.search") })[0]!);
    await screen.findByRole("searchbox");
    await waitFor(() => expect((window.history.state as { uwuLayer?: boolean } | null)?.uwuLayer).toBe(true));
    act(() => window.history.back());
    await waitFor(() => expect(screen.queryByRole("searchbox")).toBeNull());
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
