import { describe, expect, it } from "vitest";
import { DemoBackend } from "./demo";

describe("DemoBackend reports", () => {
  it("asks about the studio, then hides its reports from the list unless shown", async () => {
    const demo = new DemoBackend();
    const studio = (await demo.reportAccounts()).find((a) => a.accountId === "acc-studio");
    expect(studio).toMatchObject({ separate: null, inboxFolderId: "acc-studio:inbox" });
    expect(studio!.recent).toBeGreaterThanOrEqual(3);
    expect((await demo.reportOverview(30)).domains).toEqual([]);

    const query = {
      view: { kind: "folder", accountId: "acc-studio", folderId: "acc-studio:inbox" } as const,
      filter: "all" as const,
      conversations: false,
      limit: 200,
    };
    const before = (await demo.listThreads(query)).threads.length;
    await demo.setReportsSeparate("acc-studio", true);
    const hidden = (await demo.listThreads(query)).threads.length;
    expect(hidden).toBe(before - 5);
    expect((await demo.listThreads({ ...query, showReports: true })).threads.length).toBe(before);

    const overview = await demo.reportOverview(30);
    expect(overview.domains.map((d) => d.domain)).toEqual(["pixelstudio.example", "studio-shop.example"]);
    expect(overview.domains[0]!.forensic).toHaveLength(1);
    expect((await demo.reportOverview(9999)).days).toBe(400);
  });
});
