import { afterEach, describe, expect, it, vi } from "vitest";
import { BackendError } from "@/backend/backend";
import { DemoSpace, readBucket } from "@/backend/demo-space";
import type { SpaceTask } from "@/backend/types";
import { capture, flushCaptures, pendingCaptures, splitTags, tasksOf, weekDays } from "./space";

const spaceCall = vi.fn();
vi.mock("@/backend/backend", async (original) => ({
  ...(await original<typeof import("@/backend/backend")>()),
  backend: () => ({ spaceCall }),
}));

const task = (id: string, bucket: SpaceTask["bucket"], extra: Partial<SpaceTask> = {}) =>
  ({
    id,
    title: id,
    notes: "",
    due: null,
    bucket,
    done: false,
    order: null,
    parentId: null,
    updatedAt: "",
    ...extra,
  }) as SpaceTask;

describe("Space helpers", () => {
  afterEach(() => {
    localStorage.clear();
    spaceCall.mockReset();
  });

  it("reads buckets like the server: due by today is today, then the kept one, then planned", () => {
    expect(readBucket("2026-12-01", "someday", "2026-12-20")).toBe("today");
    expect(readBucket("2026-12-24T09:00:00", "soon", "2026-12-20")).toBe("soon");
    expect(readBucket("2026-12-24", null, "2026-12-20")).toBe("planned");
    expect(readBucket(null, null, "2026-12-20")).toBe("inbox");
  });

  it("sorts open tasks of a bucket by order, then due, then title", () => {
    const list = [
      task("b", "today"),
      task("a", "today", { due: "2026-12-01" }),
      task("c", "today", { order: 1 }),
      task("d", "today", { done: true }),
      task("e", "soon"),
    ];
    expect(tasksOf(list, "today").map((t) => t.id)).toEqual(["c", "b", "a"]);
  });

  it("gives the week from Monday and splits tags", () => {
    expect(weekDays(0, "2026-12-20")).toEqual([
      "2026-12-14",
      "2026-12-15",
      "2026-12-16",
      "2026-12-17",
      "2026-12-18",
      "2026-12-19",
      "2026-12-20",
    ]);
    expect(weekDays(1, "2026-12-21")[0]).toBe("2026-12-28");
    expect(splitTags("#zuhause, lesen  lesen")).toEqual(["zuhause", "lesen"]);
  });

  it("keeps a capture on the device while the server can't be reached, and sends it later", async () => {
    spaceCall.mockRejectedValueOnce(new BackendError("connection_failed", "offline"));
    expect(await capture("acc", "Milch kaufen")).toBe(false);
    expect(pendingCaptures().map((p) => p.text)).toEqual(["Milch kaufen"]);

    const server = new DemoSpace("acc");
    spaceCall.mockImplementation(async (_id: string, calls: [string, Record<string, unknown>][]) => server.call(calls));
    expect(await flushCaptures()).toBe(1);
    expect(pendingCaptures()).toEqual([]);
    const ids = (server.call([["SpaceNote/query", { filter: { state: "inbox" } }]])[0]![1] as { ids: string[] }).ids;
    const got = server.call([["SpaceNote/get", { ids }]])[0]![1] as { list: { text: string }[] };
    expect(got.list.map((n) => n.text)).toContain("Milch kaufen");
  });

  it("throws a refusal of the server instead of keeping it", async () => {
    spaceCall.mockResolvedValueOnce([["error", { type: "invalidArguments" }]]);
    await expect(capture("acc", " ")).rejects.toThrow("invalidArguments");
    expect(pendingCaptures()).toEqual([]);
  });

  it("demo keeps the bucket a new task asks for", () => {
    const server = new DemoSpace("acc");
    server.call([["SpaceTask/set", { create: { t: { title: "x", bucket: "soon" } } }]]);
    const q = server.call([["SpaceTask/query", { filter: { bucket: "soon" } }]])[0]![1] as { ids: string[] };
    expect(q.ids.length).toBeGreaterThan(1);
  });
});
