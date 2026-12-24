import "@/test/dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { DemoSpace } from "@/backend/demo-space";
import { BackendError } from "@/backend/backend";
import type { NewsInvocation } from "@/backend/types";
import { i18n } from "@/i18n";
import { todayKey } from "@/lib/calendarDates";
import { useSettings } from "@/state/settings";
import { SpaceCaptureBar } from "./SpaceCaptureBar";
import { pendingCaptures } from "./space";
import { useSpaceCaptureBridge } from "./useSpace";

const server = new DemoSpace("acc");
const fake = {
  kind: "tauri",
  spaceAccounts: vi.fn(async () => [{ accountId: "acc" }]),
  spaceCall: vi.fn(async (_accountId: string, calls: NewsInvocation[]) => server.call(calls)),
  loadUserSettings: vi.fn(async () => ({ state: "1", values: { "space.ai": false } })),
  subscribe: vi.fn(() => () => {}),
};
vi.mock("@/backend/backend", async (original) => ({
  ...(await original<typeof import("@/backend/backend")>()),
  backend: () => fake,
}));

const phone = vi.hoisted(() => ({
  take: vi.fn(async () => [
    { id: "1-a.json", text: "Milch kaufen" },
    { id: "2-b.json", text: "https://example.com/rezept" },
  ]),
  ack: vi.fn(async (_ids: string[]) => undefined),
  sync: vi.fn(async () => undefined),
  dictationAvailable: vi.fn(async () => true),
  dictate: vi.fn(async () => "Ole anrufen"),
  dictateStop: vi.fn(async () => undefined),
}));
vi.mock("@/backend/mobile", async (original) => {
  const real = await original<typeof import("@/backend/mobile")>();
  return { ...real, nativeMobile: true, mobile: { ...real.mobile, space: phone, onLaunchAction: () => () => {} } };
});

function Bridge() {
  useSpaceCaptureBridge();
  return null;
}

describe("Space on the phone", () => {
  beforeAll(async () => {
    await i18n.changeLanguage("en");
    useSettings.getState().update({ tone: "neutral" });
  });
  afterEach(cleanup);

  it("sends what the share sheet saved and hands today's tasks to the widget", async () => {
    server.call([["SpaceTask/set", { create: { t: { title: "Steuer", bucket: "today" } } }]]);
    render(
      <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
        <Bridge />
      </QueryClientProvider>,
    );
    await waitFor(() =>
      expect(fake.spaceCall).toHaveBeenCalledWith("acc", [["Space/capture", { text: "Milch kaufen" }]]),
    );
    await waitFor(() => expect(pendingCaptures()).toEqual([]));
    expect(fake.spaceCall).toHaveBeenCalledWith("acc", [["Space/capture", { text: "https://example.com/rezept" }]]);
    expect(phone.ack).toHaveBeenCalledWith(["1-a.json", "2-b.json"]);
    await waitFor(() =>
      expect(phone.sync).toHaveBeenCalledWith({ date: todayKey(), tasks: expect.arrayContaining(["Steuer"]) }),
    );
  });

  it("keeps the phone's captures on this device while the server can't be reached", async () => {
    phone.ack.mockClear();
    phone.take.mockResolvedValueOnce([
      { id: "3-c.json", text: "Brot" },
      { id: "4-d.json", text: "Brot" },
    ]);
    fake.spaceCall.mockImplementation(async (_accountId, calls) => {
      if (calls[0]?.[0] === "Space/capture") throw new BackendError("connection_failed", "offline");
      return server.call(calls);
    });
    render(
      <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
        <Bridge />
      </QueryClientProvider>,
    );
    await waitFor(() => expect(phone.ack).toHaveBeenCalledWith(["3-c.json", "4-d.json"]));
    // Two same texts stay two captures.
    await waitFor(() => expect(pendingCaptures().map((p) => p.text)).toEqual(["Brot", "Brot"]));
    fake.spaceCall.mockImplementation(async (_accountId, calls) => server.call(calls));
    localStorage.clear();
  });

  it("puts dictated text into the field for reading over", async () => {
    render(
      <QueryClientProvider client={new QueryClient()}>
        <SpaceCaptureBar accountId="acc" />
      </QueryClientProvider>,
    );
    const field = screen.getByRole("textbox", { name: "Note" });
    fireEvent.change(field, { target: { value: "Morgen:" } });
    fireEvent.click(await screen.findByRole("button", { name: "Dictate" }));
    await waitFor(() => expect(field).toHaveProperty("value", "Morgen: Ole anrufen"));
    expect(fake.spaceCall).not.toHaveBeenCalledWith("acc", [["Space/capture", { text: "Morgen: Ole anrufen" }]]);
  });
});
