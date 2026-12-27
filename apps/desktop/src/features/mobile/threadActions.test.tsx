import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderHook } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import type { ThreadSummary } from "@/backend/types";
import { useSettings } from "@/state/settings";
import { useThreadActions } from "./threadActions";

const server = vi.hoisted(() => ({ getThread: vi.fn(), setFlags: vi.fn(async () => {}) }));
vi.mock("@/backend/backend", async (original) => ({
  ...(await original<typeof import("@/backend/backend")>()),
  backend: () => server,
}));

it("marks single mails unread, whose row id isn't their conversation's", async () => {
  useSettings.setState({ conversations: false });
  const row = { id: "m:m1", messageCount: 1, unreadCount: 0, flagged: false } as ThreadSummary;
  server.getThread.mockResolvedValue({ thread: row, messages: [{ id: "m1", threadId: "t1", folderId: "inbox" }] });
  const client = new QueryClient();
  const { result } = renderHook(() => useThreadActions(), {
    wrapper: ({ children }) => <QueryClientProvider client={client}>{children}</QueryClientProvider>,
  });
  await result.current.run("read", [row]);
  expect(server.setFlags).toHaveBeenCalledWith(["m1"], { seen: false });
});
