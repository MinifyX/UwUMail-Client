import { describe, expect, it } from "vitest";
import { DemoBackend } from "./demo";

describe("DemoBackend sender groups", () => {
  it("moves grouped senders' mail from the inbox to the group's view and back", async () => {
    const demo = new DemoBackend();
    const inbox = {
      view: { kind: "folder", accountId: "acc-studio", folderId: "acc-studio:inbox" } as const,
      filter: "all" as const,
      conversations: false,
      limit: 200,
    };
    const group = { ...inbox, view: { kind: "group", groupId: "grp-systems" } as const };
    const senders = async (query: typeof inbox | typeof group) =>
      (await demo.listThreads(query)).threads.map((t) => t.participants[0]!.email);

    expect(await senders(group)).toHaveLength(4);
    expect(await senders(inbox)).not.toContain("nas@storage.example");
    const [systems] = await demo.senderGroups();
    expect(systems).toMatchObject({ icon: "server", unread: 3 });

    const before = (await demo.listFolders("acc-studio")).find((f) => f.role === "inbox")!;
    await demo.removeGroupRule("grp-systems", "@storage.example");
    expect(await senders(inbox)).toContain("nas@storage.example");
    const after = (await demo.listFolders("acc-studio")).find((f) => f.role === "inbox")!;
    expect(after.total).toBe(before.total + 2);

    const made = await demo.saveSenderGroup({
      id: "",
      name: " NAS ",
      icon: "cloud",
      rules: ["@Storage.example"],
      unread: 0,
    });
    expect(made).toMatchObject({ name: "NAS", rules: ["@storage.example"], unread: 1 });
    await demo.deleteSenderGroup(made.id);
    expect((await demo.senderGroups()).map((g) => g.id)).toEqual(["grp-systems"]);
  });
});
