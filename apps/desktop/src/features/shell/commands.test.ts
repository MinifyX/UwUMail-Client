import { QueryClient } from "@tanstack/react-query";
import { beforeEach, expect, it, vi } from "vitest";
import { useToasts } from "@/state/toasts";
import { useUi } from "@/state/ui";
import { buildCommands } from "./commands";

const server = vi.hoisted(() => ({ archive: vi.fn(), markSpam: vi.fn(), setFlags: vi.fn() }));
vi.mock("@/backend/backend", async (original) => ({
  ...(await original<typeof import("@/backend/backend")>()),
  backend: () => server,
}));

const client = new QueryClient();
const row = (id: string) => ({ id, messageCount: 1, unreadCount: 0, flagged: false });
const run = async (id: string) => {
  await buildCommands(client, (key) => key)
    .find((command) => command.id === id)!
    .run();
};

beforeEach(() => {
  vi.clearAllMocks();
  client.setQueryData(["threads", "inbox"], { pages: [{ threads: [row("t1"), row("t2")] }], pageParams: [undefined] });
  const messages = [{ id: "m1", threadId: "t1", folderId: "inbox", flags: { seen: true, flagged: false } }];
  client.setQueryData(["thread", "t1", true], { thread: row("t1"), messages });
  useUi.setState({ selectedThreadId: "t1", visibleThreadIds: ["t1"] });
  useToasts.setState({ toasts: [] });
});

it.each([
  ["archive", server.archive],
  ["spam", server.markSpam],
  ["flag", server.setFlags],
  ["unread", server.setFlags],
])("says when %s failed and loads the lists again", async (id, call) => {
  call.mockRejectedValue(new Error("offline"));
  await run(id);
  expect(useToasts.getState().toasts).toMatchObject([{ message: "offline", tone: "error" }]);
  expect(client.getQueryState(["threads", "inbox"])!.isInvalidated).toBe(true);
});

it("closes the conversation marked unread only when it worked and is still the open one", async () => {
  server.setFlags.mockRejectedValueOnce(new Error("offline"));
  await run("unread");
  expect(useUi.getState().selectedThreadId).toBe("t1");

  server.setFlags.mockImplementationOnce(async () => useUi.getState().selectThread("t2"));
  await run("unread");
  expect(useUi.getState().selectedThreadId).toBe("t2");

  useUi.setState({ selectedThreadId: "t1" });
  server.setFlags.mockResolvedValueOnce(undefined);
  await run("unread");
  expect(useUi.getState().selectedThreadId).toBeNull();
});
