import { QueryClient } from "@tanstack/react-query";
import { describe, expect, it } from "vitest";
import type { ThreadDetail, ThreadSummary } from "@/backend/types";
import { applyFlags, hideMessages, hideThreads } from "./optimistic";

const thread = (id: string, messageCount: number, unreadCount = 0) =>
  ({ id, messageCount, unreadCount, flagged: false }) as ThreadSummary;
const message = (id: string, threadId: string) =>
  ({ id, threadId, flags: { seen: false, flagged: false } }) as unknown as ThreadDetail["messages"][number];

function setup() {
  const client = new QueryClient();
  client.setQueryData(["threads", "inbox"], {
    pages: [{ threads: [thread("t1", 2, 2), thread("t2", 1, 1)] }],
    pageParams: [undefined],
  });
  client.setQueryData(["thread", "t1", true], {
    thread: thread("t1", 2),
    messages: [message("m1", "t1"), message("m2", "t1")],
  });
  client.setQueryData(["thread", "t2", true], { thread: thread("t2", 1), messages: [message("m3", "t2")] });
  const rows = () =>
    (client.getQueryData(["threads", "inbox"]) as { pages: { threads: ThreadSummary[] }[] }).pages[0]!.threads;
  return { client, rows };
}

describe("optimistic lists", () => {
  it("hides a whole conversation at once", () => {
    const { client, rows } = setup();
    hideThreads(client, ["t2"]);
    expect(rows().map((t) => t.id)).toEqual(["t1"]);
  });

  it("takes a conversation out only when all its messages go", () => {
    const { client, rows } = setup();
    hideMessages(client, ["m1"]);
    expect(rows().find((t) => t.id === "t1")?.messageCount).toBe(1);
    hideMessages(client, ["m1", "m2", "m3"]);
    expect(rows()).toEqual([]);
  });

  it("shows read and flagged right away", () => {
    const { client, rows } = setup();
    applyFlags(client, ["m1", "m2"], { seen: true, flagged: true });
    expect(rows()[0]).toMatchObject({ unreadCount: 0, flagged: true });
    const detail = client.getQueryData<ThreadDetail>(["thread", "t1", true])!;
    expect(detail.messages.every((m) => m.flags.seen && m.flags.flagged)).toBe(true);
  });
});
