import "@/test/dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { loadBackend } from "@/backend/backend";
import type { Message } from "@/backend/types";
import { i18n } from "@/i18n";
import { useSettings } from "@/state/settings";
import { isPlaceholder } from "./imageSizes";
import { MessageView } from "./MessageView";

// The body as the reader hands it on; the frame itself is MessageBody's business.
const shownBodies: (string | null)[] = [];
vi.mock("./MessageBody", async (original) => ({
  ...(await original<typeof import("./MessageBody")>()),
  MessageBody: ({ message }: { message: Message }) => {
    shownBodies.push(message.bodyHtml);
    return null;
  },
}));

const message: Message = {
  id: "m1",
  threadId: "t1",
  accountId: "acc",
  folderId: "inbox",
  from: { name: "Pixel Parts", email: "news@pixelparts.example" },
  to: [{ email: "mini@uwumail.example" }],
  cc: [],
  replyTo: [],
  subject: "Autumn newsletter",
  date: "2026-09-21T10:00:00Z",
  flags: { seen: true, flagged: false, answered: false, draft: false },
  snippet: "",
  bodyHtml:
    '<p>Hi</p><img src="https://cdn.pixelparts.example/hero.png" width="600" height="200"><img src="https://pixelparts.example/o.gif" width="1" height="1">',
  bodyText: "",
  hasRemoteContent: true,
  attachments: [],
};

function show(extra: Partial<Message> = {}) {
  shownBodies.length = 0;
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={client}>
      <MessageView message={{ ...message, ...extra }} accounts={[]} collapsed={false} onExpand={() => {}} />
    </QueryClientProvider>,
  );
  const root = document.createElement("div");
  root.innerHTML = shownBodies.at(-1) ?? "";
  return Array.from(root.querySelectorAll("img")).map((image) => image.getAttribute("src"));
}

describe("tracking pixels in the reader", () => {
  beforeAll(async () => {
    await loadBackend();
    await i18n.changeLanguage("en");
    useSettings.getState().update({ tone: "neutral" });
  });
  afterEach(cleanup);

  it("swaps the pixel for a placeholder and says so", () => {
    useSettings.getState().update({ blockTrackers: "server" });
    const sources = show();
    expect(sources[0]).toBe("https://cdn.pixelparts.example/hero.png");
    expect(isPlaceholder(sources[1])).toBe(true);
    expect(screen.getByText(/1 tracker blocked/)).toBeTruthy();
  });

  it("leaves the mail as it is when switched off", () => {
    useSettings.getState().update({ blockTrackers: "off" });
    expect(show()).toEqual(["https://cdn.pixelparts.example/hero.png", "https://pixelparts.example/o.gif"]);
    expect(screen.queryByText(/tracker blocked/)).toBeNull();
  });
});

it("says when only this mail of a conversation couldn't be loaded", async () => {
  await loadBackend();
  await i18n.changeLanguage("en");
  show({ bodyMissing: true, bodyHtml: null });
  expect(shownBodies).toEqual([]);
  expect(screen.getByRole("button", { name: "Try again" })).toBeTruthy();
  cleanup();
});
