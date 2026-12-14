import { describe, expect, it } from "vitest";
import type { Folder } from "@/backend/types";
import { takesThreadDrag, type ThreadDrag } from "./threadDrag";

const folder = (id: string, extra: Partial<Folder> = {}): Folder => ({
  id,
  accountId: "a1",
  name: id,
  path: id,
  role: null,
  parentId: null,
  selectable: true,
  unread: 0,
  total: 0,
  ...extra,
});

const drag = (from: ThreadDrag["from"], accountId = "a1"): ThreadDrag => ({ threads: [{ id: "t1", accountId }], from });
const own = { id: "a1" };

describe("takesThreadDrag", () => {
  it("takes mail into another folder of the same account", () => {
    expect(takesThreadDrag(drag({ folderId: "inbox" }), folder("archive"), own)).toBe(true);
  });

  it("refuses the folder the mail is in, also the inbox of All inboxes", () => {
    expect(takesThreadDrag(drag({ folderId: "archive" }), folder("archive"), own)).toBe(false);
    expect(takesThreadDrag(drag({ role: "inbox" }), folder("in", { role: "inbox" }), own)).toBe(false);
  });

  it("refuses containers, read-only shared mailboxes and other accounts", () => {
    expect(takesThreadDrag(drag({}), folder("root", { selectable: false }), own)).toBe(false);
    expect(takesThreadDrag(drag({}), folder("team"), { id: "a1", readOnly: true })).toBe(false);
    expect(takesThreadDrag(drag({}, "a2"), folder("archive"), own)).toBe(false);
  });
});
