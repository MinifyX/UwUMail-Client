import "@/test/dom";
import { QueryClient } from "@tanstack/react-query";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { Folder, Message } from "@/backend/types";
import { trashMail } from "@/lib/queries";
import { useToasts } from "@/state/toasts";

const inbox: Folder = {
  id: "acc:inbox",
  accountId: "acc",
  name: "Inbox",
  path: "Inbox",
  role: "inbox",
  delimiter: "/",
  selectable: true,
  unread: 0,
  total: 1,
} as Folder;

const trash: Folder = { ...inbox, id: "acc:trash", name: "Trash", path: "Trash", role: "trash" } as Folder;

const message = {
  id: "e1",
  threadId: "t1",
  accountId: "acc",
  folderId: "acc:inbox",
  from: { name: "Mia", email: "mia@example.com" },
  to: [{ name: "Mini", email: "mini@example.org" }],
  cc: [],
  replyTo: [],
  subject: "Sommerfest",
  date: "2026-09-01T09:00:00Z",
  flags: { seen: true, flagged: false, answered: false, draft: false },
  snippet: "",
  bodyHtml: null,
  bodyText: "",
  hasRemoteContent: false,
  attachments: [],
} as Message;

const fake = {
  listFolders: vi.fn(async () => [inbox, trash]),
  trash: vi.fn(async () => ({ stayed: [], moved: [] })),
  deleteForever: vi.fn(async () => 0),
};

vi.mock("@/backend/backend", async (original) => ({
  ...(await original<typeof import("@/backend/backend")>()),
  backend: () => fake,
}));

const client = () => new QueryClient({ defaultOptions: { queries: { retry: false } } });
const messages = () => useToasts.getState().toasts.map((toast) => toast.message);

afterEach(() => {
  vi.clearAllMocks();
  useToasts.setState({ toasts: [] });
});

describe("deleting a mail whose row is left behind", () => {
  it("clears the row when the server no longer has the mail", async () => {
    fake.trash.mockRejectedValueOnce(new Error("Email does not exist"));
    fake.deleteForever.mockResolvedValueOnce(1);
    expect(await trashMail(client(), [message])).toBe(true);
    expect(fake.deleteForever).toHaveBeenCalledWith(["e1"]);
    expect(messages()).toContain("Gone forever (｡•́︿•̀｡)");
  });

  it("says what went wrong when nothing could be deleted either", async () => {
    fake.trash.mockRejectedValueOnce(new Error("Not connected"));
    fake.deleteForever.mockResolvedValueOnce(0);
    expect(await trashMail(client(), [message])).toBe(false);
    expect(messages()).toContain("Not connected");
  });

  it("moves the mail to the trash as before when that works", async () => {
    expect(await trashMail(client(), [message])).toBe(true);
    expect(fake.trash).toHaveBeenCalledWith(["e1"]);
    expect(fake.deleteForever).not.toHaveBeenCalled();
  });
});
