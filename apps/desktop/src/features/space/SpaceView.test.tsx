import "@/test/dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { DemoSpace } from "@/backend/demo-space";
import type { NewsInvocation } from "@/backend/types";
import { i18n } from "@/i18n";
import { todayKey } from "@/lib/calendarDates";
import { queryKeys } from "@/lib/queries";
import { useSettings } from "@/state/settings";
import { SpaceView } from "./SpaceView";
import { useSpaceUi } from "./useSpace";

let server = new DemoSpace("acc");
let client = new QueryClient();
const fake = {
  kind: "tauri",
  listAccounts: vi.fn(async () => []),
  spaceAccounts: vi.fn(async () => [{ accountId: "acc" }]),
  // Writes refresh Space like the engine's `space:changed` does in the app.
  spaceCall: vi.fn(async (_accountId: string, calls: NewsInvocation[]) => {
    const answers = server.call(calls);
    if (calls.some(([name]) => name.endsWith("/set") || name === "Space/capture"))
      void client.invalidateQueries({ queryKey: queryKeys.space });
    return answers;
  }),
  calendarEvents: vi.fn(async () => []),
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
    useSpaceUi.setState({ accountId: null, area: "inbox", noteId: null, journalDate: null });
  });
  afterEach(cleanup);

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

    fireEvent.click(screen.getByRole("button", { name: /^Today/ }));
    await screen.findByText("Pick up the parcel");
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
});
