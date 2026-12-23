import "@/test/dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { DemoSpace } from "@/backend/demo-space";
import { ARMING_MS } from "@/components/ui/armed";
import { useCalendarUi } from "../calendar/state";
import type { JournalEntry, NewsInvocation } from "@/backend/types";
import { i18n } from "@/i18n";
import { addDays, todayKey } from "@/lib/calendarDates";
import { queryKeys } from "@/lib/queries";
import { useSettings } from "@/state/settings";
import { useToasts } from "@/state/toasts";
import { SpaceView } from "./SpaceView";
import { openSpaceYearReview, useSpaceCaptureBridge, useSpaceUi } from "./useSpace";

const device = vi.hoisted(() => ({ phone: false }));
vi.mock("@/lib/device", async (original) => ({
  ...(await original<typeof import("@/lib/device")>()),
  useIsPhone: () => device.phone,
}));

/** The part of the quick capture that follows what the AI sorts (mounted by CaptureDialog in the app). */
function CaptureBridge() {
  useSpaceCaptureBridge();
  return null;
}

let server = new DemoSpace("acc");
let client = new QueryClient();
const fake = {
  kind: "tauri",
  listAccounts: vi.fn(async () => []),
  spaceAccounts: vi.fn(async () => [{ accountId: "acc" }]),
  // Writes refresh Space like the engine's `space:changed` does in the app.
  spaceCall: vi.fn(async (_accountId: string, calls: NewsInvocation[]) => {
    const answers = server.call(calls);
    if (
      calls.some(
        ([name]) =>
          name.endsWith("/set") ||
          /^(Space\/(capture|review)|SpaceNote\/(process|undo)|SpaceTask\/moveToTomorrow)$/.test(name),
      )
    )
      void client.invalidateQueries({ queryKey: queryKeys.space });
    return answers;
  }),
  calendarEvents: vi.fn(async () => []),
  loadUserSettings: vi.fn(async () => ({ state: "1", values: { "space.ai": false } })),
  subscribe: vi.fn(() => () => {}),
  prmContactPrefix: () => "",
  contactsAvailable: vi.fn(async () => true),
  contacts: vi.fn(async () => [
    { id: "contact-leni", accountId: "acc", displayName: "Leni", emails: [] },
    { id: "contact-noah", accountId: "acc", displayName: "Noah", emails: [] },
    { id: "contact-wanders", accountId: "acc", displayName: "Leni Wanders", emails: [] },
  ]),
  uwudocsLibraries: vi.fn(async () => []),
  spaceUpload: vi.fn(async (_accountId: string, data: string, mime: string) =>
    server.upload(`data:${mime};base64,${data}`),
  ),
  spacePhoto: vi.fn(async (_accountId: string, blobId: string) => server.photo(blobId) ?? ""),
};

vi.mock("@/backend/backend", async (original) => ({
  ...(await original<typeof import("@/backend/backend")>()),
  backend: () => fake,
}));

const wrap = () => {
  client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={client}>
      <SpaceView />
      <CaptureBridge />
    </QueryClientProvider>,
  );
};

describe("Space view", () => {
  beforeAll(async () => {
    await i18n.changeLanguage("en");
    useSettings.getState().update({ tone: "neutral" });
  });
  beforeEach(() => {
    server = new DemoSpace("acc");
    useSpaceUi.setState({
      accountId: null,
      area: "inbox",
      tasksList: null,
      noteId: null,
      taskId: null,
      journalDate: null,
      sorting: {},
      review: null,
      yearReview: { id: null },
    });
  });
  afterEach(cleanup);

  it("opens on Heute and saves the capture bar's text with Enter", async () => {
    useSpaceUi.setState({ area: "home" });
    wrap();
    expect(await screen.findByRole("heading", { level: 1, name: "Today" })).toBeTruthy();
    const due = await screen.findByRole("region", { name: "Due today" });
    await within(due).findByText("Geschenke einpacken");
    const field = screen.getByRole("textbox", { name: "Note" });
    expect(screen.queryByRole("button", { name: "Save" })).toBeNull();
    fireEvent.change(field, { target: { value: "Ole anrufen" } });
    expect(screen.getByRole("button", { name: "Save" })).toBeTruthy();
    // Shift+Enter is a new line, Enter saves.
    fireEvent.keyDown(field, { key: "Enter", shiftKey: true });
    expect(fake.spaceCall).not.toHaveBeenCalledWith("acc", [["Space/capture", { text: "Ole anrufen" }]]);
    fireEvent.keyDown(field, { key: "Enter" });
    await waitFor(() =>
      expect(fake.spaceCall).toHaveBeenCalledWith("acc", [["Space/capture", { text: "Ole anrufen" }]]),
    );
    await waitFor(() => expect((field as HTMLTextAreaElement).value).toBe(""));
    const inbox = screen.getByRole("region", { name: "Inbox" });
    await within(inbox).findByText("Ole anrufen");
  });

  it("ticks a task off in the Heute fällig card and takes it back", async () => {
    useSpaceUi.setState({ area: "home" });
    wrap();
    const due = await screen.findByRole("region", { name: "Due today" });
    fireEvent.click(await within(due).findByRole("checkbox", { name: "“Geschenke einpacken” done" }));
    await waitFor(() => expect(within(due).queryByText("Geschenke einpacken")).toBeNull());
    const toast = useToasts.getState().toasts.find((t) => t.message === "“Geschenke einpacken” done");
    toast!.action!.run();
    await within(due).findByText("Geschenke einpacken");
  });

  it("shows the AI sorting in the Eingang card", async () => {
    useSpaceUi.setState({ area: "home" });
    wrap();
    const inbox = await screen.findByRole("region", { name: "Inbox" });
    await within(inbox).findByText("Mama zurückrufen wegen Weihnachten");
    useSpaceUi.getState().watchSort("acc", ["sn1"], true);
    expect(await within(inbox).findByText("The AI is sorting …")).toBeTruthy();
  });

  it("fails one card with a retry and no Nyu, the others still show", async () => {
    useSpaceUi.setState({ area: "home" });
    const real = fake.spaceCall.getMockImplementation()!;
    fake.spaceCall.mockImplementation(async (accountId, calls) => {
      if (calls[0]?.[0] === "SpaceTask/query") throw new Error("offline");
      return real(accountId, calls);
    });
    try {
      wrap();
      const due = await screen.findByRole("region", { name: "Due today" });
      await within(due).findByText("This couldn't be loaded right now.");
      expect(within(due).queryByText("Nothing left for today")).toBeNull();
      expect(due.querySelector("svg[class*=nyu], img")).toBeNull();
      await within(screen.getByRole("region", { name: "Journal" })).findByRole("button", { name: "Good" });
    } finally {
      fake.spaceCall.mockImplementation(real);
    }
  });

  it("makes today's journal entry from a mood in the Journal card", async () => {
    useSpaceUi.setState({ area: "home" });
    wrap();
    const card = await screen.findByRole("region", { name: "Journal" });
    fireEvent.click(await within(card).findByRole("button", { name: "Good" }));
    await waitFor(() => {
      const ids = (server.call([["Journal/query", {}]])[0]![1] as { ids: string[] }).ids;
      const got = server.call([["Journal/get", { ids }]])[0]![1] as { list: JournalEntry[] };
      expect(got.list.find((e) => e.date === todayKey() && !e.review)).toMatchObject({ mood: 4 });
    });
  });

  it("switches areas on the phone with the segments and opens a list from Aufgaben", async () => {
    device.phone = true;
    try {
      useSpaceUi.setState({ area: "home" });
      wrap();
      const segments = await screen.findByRole("radiogroup", { name: "Space" });
      fireEvent.click(within(segments).getByRole("radio", { name: "Tasks" }));
      fireEvent.click(await screen.findByRole("button", { name: /^Soon/ }));
      await screen.findByText("Steuerunterlagen sortieren");
      // A pushed list has no segments.
      expect(screen.queryByRole("radiogroup", { name: "Space" })).toBeNull();
      fireEvent.click(screen.getByRole("button", { name: /^(Back|Zurück)$/ }));
      fireEvent.click(
        within(await screen.findByRole("radiogroup", { name: "Space" })).getByRole("radio", { name: "Journal" }),
      );
      await screen.findByRole("textbox", { name: "Journal entry" });
    } finally {
      device.phone = false;
    }
  });

  it("goes back to Heute from a list opened on Heute on a phone", async () => {
    device.phone = true;
    try {
      useSpaceUi.setState({ area: "home" });
      wrap();
      const all = await screen.findAllByRole("button", { name: /^All \(\d+\)$/ });
      // The last "All" belongs to the inbox card.
      fireEvent.click(all[all.length - 1]!);
      await waitFor(() => expect(screen.queryByRole("radiogroup", { name: "Space" })).toBeNull());
      fireEvent.click(screen.getByRole("button", { name: /^(Back|Zurück)$/ }));
      const segments = await screen.findByRole("radiogroup", { name: "Space" });
      expect(within(segments).getByRole("radio", { name: "Today" }).getAttribute("aria-checked")).toBe("true");
    } finally {
      device.phone = false;
    }
  });

  // Right after the app comes back the server may not answer: that is no "All done for today".
  it("shows a failed load with a retry, not an empty list", async () => {
    useSpaceUi.setState({ area: "today" });
    fake.spaceCall.mockRejectedValueOnce(new Error("offline")).mockRejectedValueOnce(new Error("offline"));
    wrap();
    expect(await screen.findByText("This couldn't be loaded right now.")).toBeTruthy();
    expect(screen.queryByText(i18n.t("space.empty.today"))).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    await waitFor(() => expect(screen.queryByText("This couldn't be loaded right now.")).toBeNull());
  });

  it("captures into the inbox and sorts a note into today's tasks", async () => {
    wrap();
    const field = await screen.findByRole("textbox", { name: "Note" });
    fireEvent.change(field, { target: { value: "Pick up the parcel" } });
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    const notes = await screen.findByRole("list", { name: "Captured notes" });
    await within(notes).findByText("Pick up the parcel");

    const row = within(notes).getByText("Pick up the parcel").closest("li")!;
    fireEvent.click(within(row).getByRole("button", { name: "Sort" }));
    fireEvent.click(await screen.findByRole("menuitem", { name: "Task for today" }));
    await waitFor(() => expect(screen.queryByText("Pick up the parcel")).toBeNull());

    fireEvent.click(screen.getByRole("button", { name: /^For today/ }));
    await screen.findByText("Pick up the parcel");
  });

  it("lets the AI sort a note, says what came of it and takes it back", async () => {
    server = new DemoSpace("acc", new Date(), {
      on: () => false,
      changed: () => void client.invalidateQueries({ queryKey: queryKeys.space }),
      delay: 0,
    });
    wrap();
    const notes = await screen.findByRole("list", { name: "Captured notes" });
    const row = within(notes).getByText("Mama zurückrufen wegen Weihnachten").closest("li")!;
    fireEvent.click(within(row).getByRole("button", { name: "Sort" }));
    fireEvent.click(await screen.findByRole("menuitem", { name: "Sort with AI" }));
    await waitFor(() =>
      expect(useToasts.getState().toasts.map((t) => t.message)).toContain(
        "Made from it: Task “Mama zurückrufen wegen Weihnachten”",
      ),
    );

    useSpaceUi.getState().setArea("processed");
    const sorted = await screen.findByRole("list", { name: "Sorted" });
    const item = within(sorted).getByText("Mama zurückrufen wegen Weihnachten").closest("li")!;
    expect(within(item).getByRole("button", { name: "Task “Mama zurückrufen wegen Weihnachten”" })).toBeTruthy();
    fireEvent.click(within(item).getByRole("button", { name: "Undo" }));
    expect(await screen.findByText("Undo the sorting?")).toBeTruthy();
    // An armed button: it waits a moment before a click counts.
    const now = vi.spyOn(performance, "now").mockReturnValue(performance.now() + ARMING_MS + 10);
    fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Undo" }));
    now.mockRestore();
    await waitFor(() => expect(within(sorted).queryByText("Mama zurückrufen wegen Weihnachten")).toBeNull());
    expect(fake.spaceCall.mock.calls.flatMap(([, calls]) => calls).some(([name]) => name === "SpaceNote/undo")).toBe(
      true,
    );
  });

  it("opens a suggested event in the calendar editor, without anyone invited", async () => {
    useSpaceUi.setState({ area: "processed" });
    wrap();
    const chip = await screen.findByRole("button", { name: /Suggested event “Kino mit Nyu”/ });
    fireEvent.click(chip);
    const draft = useCalendarUi.getState().editor?.draft;
    expect(draft).toMatchObject({ title: "Kino mit Nyu", allDay: false, accountId: "acc" });
    expect(draft?.end.slice(11, 16)).toBe("21:00");
    useCalendarUi.setState({ editor: null });
  });

  it("stops showing “sorting” after a while when no answer comes", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      wrap();
      await screen.findByRole("list", { name: "Captured notes" });
      useSpaceUi.getState().watchSort("acc", ["sn1"], true);
      expect(await screen.findByText("The AI is sorting …")).toBeTruthy();
      await vi.advanceTimersByTimeAsync(4 * 60_000);
      await waitFor(() => expect(screen.queryByText("The AI is sorting …")).toBeNull());
    } finally {
      vi.useRealTimers();
    }
  });

  it("shows a reminder as a toast, or keeps it for when the window comes to the front", async () => {
    let listener: (event: unknown) => void = () => {};
    fake.subscribe.mockImplementation(((fn: (event: unknown) => void) => {
      listener = fn;
      return () => {};
    }) as never);
    const focus = vi.spyOn(document, "hasFocus").mockReturnValue(false);
    try {
      wrap();
      await screen.findByRole("list", { name: "Captured notes" });
      useToasts.setState({ toasts: [] });
      const reminder = { accountId: "acc", taskId: "st3", title: "Tee" };
      listener({ type: "space:changed", reminders: [reminder] });
      expect(useToasts.getState().toasts).toHaveLength(0);
      window.dispatchEvent(new Event("focus"));
      expect(useToasts.getState().toasts.map((t) => t.message)).toEqual(["Reminder: Tee"]);
      // Nothing opens by itself.
      expect(useSpaceUi.getState().taskId ?? null).toBeNull();
      focus.mockReturnValue(true);
      listener({ type: "space:changed", reminders: [{ ...reminder, title: "Brot" }] });
      expect(useToasts.getState().toasts.map((t) => t.message)).toContain("Reminder: Brot");
    } finally {
      focus.mockRestore();
      fake.subscribe.mockImplementation(() => () => {});
    }
  });

  it("sets a reminder on a task", async () => {
    useSpaceUi.setState({ area: "soon" });
    wrap();
    fireEvent.click(await screen.findByRole("button", { name: "Edit “Steuerunterlagen sortieren”" }));
    fireEvent.change(await screen.findByLabelText("Reminder"), { target: { value: "2030-01-02T09:30" } });
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => {
      const sets = fake.spaceCall.mock.calls.flatMap(([, calls]) => calls).filter(([name]) => name === "SpaceTask/set");
      expect(sets.at(-1)?.[1]).toEqual({ update: { st3: { alert: "2030-01-02T09:30:00" } } });
    });
  });

  it("ticks a task off", async () => {
    useSpaceUi.setState({ area: "soon" });
    wrap();
    const box = await screen.findByRole("checkbox", { name: "“Steuerunterlagen sortieren” done" });
    fireEvent.click(box);
    await waitFor(() => expect(screen.queryByText("Steuerunterlagen sortieren")).toBeNull());
    const sets = fake.spaceCall.mock.calls.flatMap(([, calls]) => calls).filter(([name]) => name === "SpaceTask/set");
    expect(sets.at(-1)![1]).toEqual({ update: { st3: { done: true } } });
  });

  it("shows the week with due tasks and journal entries", async () => {
    useSpaceUi.setState({ area: "planner" });
    server.call([["Journal/set", { create: { j: { date: todayKey(), text: "Snow all day" } } }]]);
    wrap();
    await screen.findByText("Geschenke einpacken");
    expect(await screen.findByText("Snow all day")).toBeTruthy();
  });

  it("keeps a mood, shows the prompt and links a contact in the journal", async () => {
    useSpaceUi.setState({ area: "journal" });
    wrap();
    await screen.findByRole("textbox", { name: "Journal entry" });
    fireEvent.click(await screen.findByRole("button", { name: "Good" }));
    await waitFor(() => {
      const entry = (server.call([["Journal/query", {}]])[0]![1] as { ids: string[] }).ids[0]!;
      const got = server.call([["Journal/get", { ids: [entry] }]])[0]![1] as { list: { date: string; mood: number }[] };
      expect(got.list[0]).toMatchObject({ date: todayKey(), mood: 4 });
    });
    expect(screen.getByRole("button", { name: "Good" }).getAttribute("aria-pressed")).toBe("true");
    expect(screen.getByText(/Prompt of the day/)).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "Link" }));
    fireEvent.change(await screen.findByRole("searchbox"), { target: { value: "noa" } });
    fireEvent.click(await screen.findByRole("button", { name: /Noah/ }));
    await screen.findByRole("button", { name: "Remove link to Noah" });
  });

  it("adds photos one after another without losing the first", async () => {
    useSpaceUi.setState({ area: "journal" });
    const { container } = wrap();
    await screen.findByRole("textbox", { name: "Journal entry" });
    const photos = () => {
      const ids = (server.call([["Journal/query", {}]])[0]![1] as { ids: string[] }).ids;
      const got = server.call([["Journal/get", { ids }]])[0]![1] as { list: JournalEntry[] };
      return got.list[0]?.photos ?? [];
    };
    const input = container.querySelector<HTMLInputElement>('input[type="file"]')!;
    const add = (name: string) =>
      fireEvent.change(input, { target: { files: [new File(["GIF89a"], name, { type: "image/gif" })] } });
    add("a.gif");
    await waitFor(() => expect(photos()).toHaveLength(1));
    await waitFor(() => expect(screen.getByRole("button", { name: "Add photo" }).hasAttribute("disabled")).toBe(false));
    add("b.gif");
    await waitFor(() => expect(photos()).toHaveLength(2));
    expect(photos().every((id) => id.startsWith("J"))).toBe(true);
  });

  it("reviews the day and moves what is left to tomorrow", async () => {
    useSpaceUi.setState({ area: "today", review: {} });
    wrap();
    const dialog = await screen.findByRole("dialog", { name: "What did you get done today?" });
    await within(dialog).findByText("Geschenke einpacken");
    await within(dialog).findByText("Geschenke einpacken");
    fireEvent.click(within(dialog).getByRole("button", { name: /to tomorrow/ }));
    await waitFor(() => expect(useSpaceUi.getState().review).toBeNull());
    const open = server.call([["SpaceTask/query", { filter: { bucket: "today", done: false } }]])[0]![1] as {
      ids: string[];
    };
    expect(open.ids).toEqual([]);
  });

  it("shows a review from yesterday without moving today's tasks", async () => {
    useSpaceUi.setState({
      area: "today",
      review: { pushed: { accountId: "acc", date: addDays(todayKey(), -1), done: [], doneCount: 0, left: 0 } },
    });
    wrap();
    const dialog = await screen.findByRole("dialog", { name: "What did you get done today?" });
    await within(dialog).findByText(/Done \(/);
    expect(within(dialog).queryByText("Abwasch")).toBeNull();
    expect(within(dialog).queryByRole("button", { name: /to tomorrow/ })).toBeNull();
  });

  it("writes a year review, shows it while pending and when done, and deletes it", async () => {
    const year = new Date().getFullYear();
    openSpaceYearReview("acc", year);
    wrap();
    expect((await screen.findByRole("button", { name: String(year) })).getAttribute("aria-pressed")).toBe("true");
    expect(screen.getByRole("button", { name: String(year - 1) }).getAttribute("aria-pressed")).toBe("false");
    // Last year's review is in the list of earlier ones.
    const earlier = await screen.findByRole("navigation", { name: "Earlier reviews" });
    await within(earlier).findByText(`Review ${year - 1}`);

    fireEvent.click(screen.getByRole("button", { name: "Write my review" }));
    await screen.findByText(/being written/);
    await client.invalidateQueries({ queryKey: queryKeys.space });
    // A person who is a contact opens it; one who isn't is just a name.
    await screen.findByRole("button", { name: /Leni Wanders/ });
    expect(screen.getByText("Nyu").closest("button")).toBeNull();
    expect(screen.getByText(/one task done|tasks done/)).toBeTruthy();
    expect(screen.getByRole("heading", { name: `Review ${year}` })).toBeTruthy();

    const id = useSpaceUi.getState().yearReview.id!;
    const now = vi.spyOn(performance, "now").mockReturnValue(performance.now() + ARMING_MS + 10);
    fireEvent.click(screen.getByRole("button", { name: "Delete" }));
    now.mockRestore();
    await waitFor(() =>
      expect((server.call([["Journal/get", { ids: [id] }]])[0]![1] as { notFound: string[] }).notFound).toEqual([id]),
    );
  });

  it("keeps the journal's day apart from a review on the same day and marks the review", async () => {
    server.call([["Space/review", { years: [new Date().getFullYear()] }]]);
    useSpaceUi.setState({ area: "journal" });
    wrap();
    const editor = await screen.findByRole("textbox", { name: "Journal entry" });
    expect((editor as HTMLTextAreaElement).value).toBe("");
    const days = await screen.findByRole("navigation", { name: "Entries" });
    expect(within(days).getAllByText("Review").length).toBeGreaterThan(0);
  });
});
