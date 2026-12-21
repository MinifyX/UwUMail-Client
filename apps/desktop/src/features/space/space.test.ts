import { afterEach, describe, expect, it, vi } from "vitest";
import { BackendError } from "@/backend/backend";
import { DemoSpace, readBucket } from "@/backend/demo-space";
import type { SpaceNote, SpaceResult, SpaceTask } from "@/backend/types";
import {
  resultLabels,
  bucketToSend,
  capture,
  flushCaptures,
  forgetSpace,
  knownSpaceAccounts,
  pendingCaptures,
  splitTags,
  tasksOf,
  weekDays,
  withKnownSpace,
  writeJournal,
} from "./space";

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
    expect(await capture("acc", "Milch kaufen")).toBe(null);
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

  it("drops a waiting capture only when the server refuses it for good", async () => {
    for (const text of ["a", "b", "c", "d"]) {
      spaceCall.mockRejectedValueOnce(new BackendError("connection_failed", "offline"));
      await capture("acc", text);
    }
    spaceCall
      .mockRejectedValueOnce(new BackendError("auth_failed", "password changed"))
      .mockResolvedValueOnce([["error", { type: "accountNotSupportedByMethod" }]])
      .mockResolvedValueOnce([["error", { type: "invalidProperties" }]])
      .mockRejectedValueOnce(new BackendError("connection_failed", "offline"));
    expect(await flushCaptures()).toBe(0);
    expect(pendingCaptures().map((p) => p.text)).toEqual(["a", "b", "d"]);
    forgetSpace(["acc"]);
    expect(pendingCaptures()).toEqual([]);
  });

  it("sends the bucket only where the server can't read it from the due day", () => {
    const today = "2026-12-20";
    const cases: [SpaceTask["due"], SpaceTask["bucket"], string | null, SpaceTask["bucket"]][] = [
      ["2026-12-24", "planned", "2026-12-24", "soon"],
      ["2026-12-24", "soon", "2026-12-24", "inbox"],
      [null, "someday", null, "inbox"],
      [null, "inbox", "2026-12-28", "inbox"],
      ["2026-12-24", "planned", "2026-12-19", "soon"],
      [null, "today", "2026-12-24", "today"],
      [null, "today", null, "inbox"],
    ];
    for (const [was, bucket, due, chosen] of cases) {
      const kept = bucket === "today" || bucket === "soon" || bucket === "someday" ? bucket : null;
      const sent = bucketToSend({ due: was, bucket }, due, chosen, today);
      // The server: today, soon and someday are kept, inbox and planned take a kept one away.
      const after = sent === undefined ? kept : sent === "inbox" || sent === "planned" ? null : sent;
      const reads = readBucket(due, after, today);
      if (sent) expect(reads, `${was} ${bucket} → ${due} ${chosen}`).toBe(sent);
      const wanted = due && due <= today ? "today" : chosen === "inbox" ? (due ? "planned" : "inbox") : chosen;
      expect(reads, `${was} ${bucket} → ${due} ${chosen}`).toBe(wanted);
    }
  });

  it("adds the journal text below the entry another device made first", async () => {
    const server = new DemoSpace("acc");
    spaceCall.mockImplementation(async (_id: string, calls: [string, Record<string, unknown>][]) => server.call(calls));
    const first = await writeJournal("acc", "2020-01-01", undefined, { text: "Erster" });
    const second = await writeJournal("acc", "2020-01-01", undefined, { text: "Zweiter" });
    expect(second).toEqual({ id: first.id, before: "Erster\n\n" });
    const got = server.call([["Journal/get", { ids: [first.id] }]])[0]![1] as { list: { text: string }[] };
    expect(got.list[0]!.text).toBe("Erster\n\nZweiter");
  });

  it("keeps a mailbox that had Space while its server can't be asked", () => {
    expect(withKnownSpace([{ accountId: "a" }, { accountId: "b", offline: true }])).toEqual([{ accountId: "a" }]);
    expect(withKnownSpace([{ accountId: "a", offline: true }])).toEqual([{ accountId: "a", offline: true }]);
    expect(knownSpaceAccounts()).toEqual(["a"]);
  });

  it("names what the AI made, and the demo makes a reminder from a time", () => {
    const t = (key: string, options?: Record<string, unknown>) => `${key}${options?.title ? `:${options.title}` : ""}`;
    expect(
      resultLabels(
        [
          { type: "SpaceTask", id: "st1" },
          { type: "SpaceTask", id: "gone" },
          { type: "CalendarEvent", id: "v1" },
          { type: "EventSuggestion", title: "Kino", start: "2026-12-23T20:00:00" },
          { type: "Journal", id: "sj1" },
          { type: "Later", id: "x1" } as unknown as SpaceResult,
        ],
        [{ id: "st1", title: "Tee" }],
        t,
      ),
    ).toEqual([
      "space.result.task:Tee",
      "space.result.taskUntitled",
      "space.result.event",
      "space.result.suggestion:Kino",
      "space.result.journal",
      null,
    ]);
    const server = new DemoSpace("acc");
    server.call([["SpaceNote/set", { update: { sn1: { text: "Mama anrufen um 9" } } }]]);
    server.sort("sn1");
    const note = (server.call([["SpaceNote/get", { ids: ["sn1"] }]])[0]![1] as { list: SpaceNote[] }).list[0]!;
    expect(note.state).toBe("processed");
    const made = note.results![0] as { id: string };
    const task = (server.call([["SpaceTask/get", { ids: [made.id] }]])[0]![1] as { list: SpaceTask[] }).list[0]!;
    expect(task.alert).toMatch(/T09:00:00$/);
    expect(server.call([["SpaceNote/undo", { id: "sn1" }]])[0]![0]).toBe("SpaceNote/undo");
    expect(server.call([["SpaceTask/get", { ids: [made.id] }]])[0]![1]).toMatchObject({ notFound: [made.id] });
  });
});
