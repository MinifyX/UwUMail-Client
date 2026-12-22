import { QueryClient } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Folder, Message, MovedMessage, ThreadSummary } from "@/backend/types";
import { answerDeleteForever } from "@/state/deleteForever";
import { useToasts } from "@/state/toasts";
import { useUi } from "@/state/ui";
import { trashMail } from "./queries";

const server = vi.hoisted(() => ({
  trash: vi.fn<(ids: string[]) => Promise<MovedMessage[]>>(),
  deleteForever: vi.fn<(ids: string[]) => Promise<number>>(),
  moveMessages: vi.fn<(ids: string[], folderId: string) => Promise<MovedMessage[]>>(),
}));
vi.mock("@/backend/backend", async (original) => ({
  ...(await original<typeof import("@/backend/backend")>()),
  backend: () => server,
}));
const nyu = vi.hoisted(() => vi.fn());
vi.mock("@/components/nyu/cameo", async (original) => ({
  ...(await original<typeof import("@/components/nyu/cameo")>()),
  playNyu: nyu,
}));

const row = (id: string, messageCount: number) =>
  ({ id, messageCount, unreadCount: 1, flagged: false }) as ThreadSummary;
const message = (id: string, seen = false) =>
  ({ id, threadId: "t1", folderId: "inbox", flags: { seen, flagged: false } }) as unknown as Message;
const messages = [message("m1"), message("m2", true)];

function setup() {
  const client = new QueryClient();
  const list = { pages: [{ threads: [row("t1", 2), row("t2", 1)] }], pageParams: [undefined] };
  client.setQueryData(["threads", "inbox"], list);
  client.setQueryData(["thread", "t1", true], { thread: row("t1", 2), messages });
  client.setQueryData<Folder[]>(
    ["folders"],
    [
      { id: "inbox", role: "inbox", unread: 3, total: 10 } as Folder,
      { id: "trash", role: "trash", unread: 0, total: 0 } as Folder,
    ],
  );
  const rows = () =>
    (client.getQueryData(["threads", "inbox"]) as typeof list).pages[0]!.threads.map((thread) => thread.id);
  return { client, list, rows };
}

const leaving = () => useUi.getState().leavingThreadIds;
const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

beforeEach(() => {
  vi.clearAllMocks();
  useUi.setState({ leavingThreadIds: [], view: { kind: "unified", role: "inbox" }, search: "" });
  useToasts.setState({ toasts: [] });
});

describe("trashMail", () => {
  it("takes the mail away before the server answered, and Nyu plays meanwhile", async () => {
    const { client, list, rows } = setup();
    let answer!: (moved: MovedMessage[]) => void;
    server.trash.mockReturnValue(new Promise((resolve) => (answer = resolve)));
    const leave = vi.fn();

    expect(await trashMail(client, messages, { leave, threadIds: ["t1"] })).toBe(true);
    expect(rows()).toEqual(["t2"]);
    expect(leaving()).toEqual(["t1"]);
    expect(leave).toHaveBeenCalledOnce();
    expect(nyu).toHaveBeenCalledWith("trashed");
    expect(client.getQueryData<Folder[]>(["folders"])![0]).toMatchObject({ unread: 2, total: 8 });
    expect(server.trash).toHaveBeenCalledWith(["m1", "m2"]);

    // A list that loads meanwhile still has the row; it stays left out.
    client.setQueryData(["threads", "inbox"], list);
    expect(leaving()).toEqual(["t1"]);

    answer([]);
    await settle();
    expect(leaving()).toEqual([]);
  });

  it("leaves rows at once even while their messages still load", async () => {
    const { client } = setup();
    server.trash.mockResolvedValue([]);
    let load!: (messages: Message[]) => void;
    const pending = trashMail(client, new Promise<Message[]>((resolve) => (load = resolve)), { threadIds: ["t1"] });
    expect(leaving()).toEqual(["t1"]);
    load(messages);
    expect(await pending).toBe(true);
  });

  it("puts the mail back with an error when the server refuses", async () => {
    const { client } = setup();
    server.trash.mockRejectedValue(new Error("Server says no"));

    expect(await trashMail(client, messages, { threadIds: ["t1"] })).toBe(true);
    await settle();
    expect(leaving()).toEqual([]);
    expect(useToasts.getState().toasts).toContainEqual(
      expect.objectContaining({ message: "Server says no", tone: "error" }),
    );
  });

  it("undo moves the mail back where it came from", async () => {
    const { client } = setup();
    server.trash.mockResolvedValue([
      { id: "m1", fromFolderId: "inbox" },
      { id: "m2", fromFolderId: "inbox" },
    ] as MovedMessage[]);
    server.moveMessages.mockResolvedValue([]);

    await trashMail(client, messages, { threadIds: ["t1"] });
    await settle();
    const undo = useToasts.getState().toasts.find((each) => each.action)?.action;
    expect(undo).toBeDefined();
    undo!.run();
    await settle();
    expect(server.moveMessages).toHaveBeenCalledWith(["m1", "m2"], "inbox");
  });

  it("asks before deleting for good, and keeps the mail when the answer is no", async () => {
    const { client, rows } = setup();
    useUi.setState({ view: { kind: "folder", accountId: "a", folderId: "trash" } });
    const inTrash = messages.map((each) => ({ ...each, folderId: "trash" }));
    const asked = trashMail(client, inTrash, { threadIds: ["t1"] });
    await settle();
    // Nothing leaves while Nyu asks.
    expect(leaving()).toEqual([]);
    expect(rows()).toEqual(["t1", "t2"]);
    answerDeleteForever(false);
    expect(await asked).toBe(false);
    expect(server.deleteForever).not.toHaveBeenCalled();
  });
});
