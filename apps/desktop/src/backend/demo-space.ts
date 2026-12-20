import { addDays, todayKey } from "@/lib/calendarDates";
import type { JournalEntry, NewsInvocation, SpaceBucket, SpaceNote, SpaceTask } from "./types";

type Response = [string, Record<string, unknown>];

/** What a task reads as (UwUMail-Server docs/jmap-space.md): due by today is today, then the kept bucket, then planned. */
export function readBucket(due: string | null, kept: SpaceBucket | null, today = todayKey()): SpaceBucket {
  if (due && due.slice(0, 10) <= today) return "today";
  if (kept) return kept;
  return due ? "planned" : "inbox";
}

/**
 * Space for the demo: a JMAP Space server in memory, answering the same methods the app sends a
 * UwUMail server, so the views can't tell the difference.
 */
export class DemoSpace {
  private notes: SpaceNote[];
  private journal: JournalEntry[];
  /** Tasks with the bucket they keep (`X-UWUMAIL-SPACE-BUCKET`); `bucket` is read from it. */
  private tasks: (SpaceTask & { kept: SpaceBucket | null })[];
  private next = 100;

  constructor(
    readonly accountId: string,
    now: Date = new Date(),
  ) {
    const today = todayKey(now);
    const at = (hours: number) => new Date(now.getTime() - hours * 3_600_000).toISOString();
    const note = (
      id: string,
      state: SpaceNote["state"],
      text: string,
      hours: number,
      extra: Partial<SpaceNote> = {},
    ) => ({
      id,
      state,
      text,
      tags: [],
      pinned: false,
      sourceNoteId: null,
      createdAt: at(hours),
      updatedAt: at(hours),
      ...extra,
    });
    this.notes = [
      note("sn1", "inbox", "Mama zurückrufen wegen Weihnachten", 1),
      note("sn2", "inbox", "Idee: Fotobuch vom Sommerurlaub machen", 20),
      note("sn3", "note", "WLAN Gäste\nName: Gast-Netz\nDas Passwort steht auf dem Router.", 24 * 9, {
        pinned: true,
        tags: ["zuhause"],
      }),
      note("sn4", "note", "Buchtipps\n- Der Report der Magd\n- Klara und die Sonne", 24 * 3, { tags: ["lesen"] }),
    ];
    this.journal = [
      {
        id: "sj1",
        date: addDays(today, -1),
        text: "Langer Spaziergang am Fluss, danach Waffeln. Guter Tag.",
        private: false,
        createdAt: at(30),
        updatedAt: at(30),
      },
      { id: "sj2", date: addDays(today, -3), text: "", private: true, createdAt: at(80), updatedAt: at(80) },
    ];
    const task = (
      id: string,
      title: string,
      due: string | null,
      kept: SpaceBucket | null,
      extra: Partial<SpaceTask> = {},
    ) => ({
      id,
      title,
      notes: "",
      due,
      kept,
      bucket: readBucket(due, kept, today),
      done: false,
      order: null,
      parentId: null,
      updatedAt: at(5),
      ...extra,
    });
    this.tasks = [
      task("st1", "Geschenke einpacken", today, null, { notes: "Papier ist im Keller" }),
      task("st2", "Zahnarzt anrufen", null, "today"),
      task("st3", "Steuerunterlagen sortieren", null, "soon"),
      task("st4", "Reifenwechsel", `${addDays(today, 4)}T09:30:00`, null),
      task("st5", "Spanisch lernen", null, "someday"),
      task("st6", "Kassenbon für den Mixer suchen", null, null),
      task("st7", "Tesafilm kaufen", today, null, { parentId: "st1" }),
    ];
  }

  /** One request: every call in turn, as a server would. */
  call(calls: NewsInvocation[]): Response[] {
    return calls.map(([name, args]) => {
      try {
        return [name, { accountId: this.accountId, ...this.run(name, args) }];
      } catch (error) {
        return ["error", { type: error instanceof Error ? error.message : "serverFail" }];
      }
    });
  }

  private run(name: string, args: Record<string, unknown>): Record<string, unknown> {
    const [type, method] = name.split("/");
    if (name === "Space/capture") {
      const text = String(args.text ?? "");
      if (!text.trim()) throw new Error("invalidArguments");
      const now = new Date().toISOString();
      const id = `sn${this.next++}`;
      this.notes.unshift({
        id,
        state: "inbox",
        text,
        tags: [],
        pinned: false,
        sourceNoteId: null,
        createdAt: now,
        updatedAt: now,
      });
      return { id };
    }
    const list: { id: string }[] | undefined =
      type === "SpaceNote"
        ? this.notes
        : type === "Journal"
          ? this.journal
          : type === "SpaceTask"
            ? this.tasks
            : undefined;
    if (!list) throw new Error("unknownMethod");
    switch (method) {
      case "get": {
        const ids = args.ids as string[] | null;
        const found = ids ? list.filter((x) => ids.includes(x.id)) : list;
        return {
          list: structuredClone(found).map((x) => {
            delete (x as { kept?: unknown }).kept;
            return x;
          }),
          notFound: ids ? ids.filter((id) => !list.some((x) => x.id === id)) : [],
          state: String(this.next),
        };
      }
      case "query": {
        const found = this.query(type!, (args.filter ?? {}) as Record<string, unknown>);
        return { ids: found.slice(0, Number(args.limit ?? 5000)).map((x) => x.id), position: 0 };
      }
      case "set":
        return this.set(type!, args);
      default:
        throw new Error("unknownMethod");
    }
  }

  private query(type: string, filter: Record<string, unknown>): { id: string }[] {
    const text = typeof filter.text === "string" ? filter.text.toLowerCase() : null;
    if (type === "SpaceNote") {
      return this.notes
        .filter((n) => (!filter.state || n.state === filter.state) && (!text || n.text.toLowerCase().includes(text)))
        .sort((a, b) => b.updatedAt.localeCompare(a.updatedAt));
    }
    if (type === "Journal") return [...this.journal].sort((a, b) => b.date.localeCompare(a.date));
    return this.tasks.filter(
      (t) => (filter.done === undefined || t.done === filter.done) && (!filter.bucket || t.bucket === filter.bucket),
    );
  }

  private set(type: string, args: Record<string, unknown>): Record<string, unknown> {
    const now = new Date().toISOString();
    const created: Record<string, { id: string }> = {};
    const notCreated: Record<string, { type: string; existingId?: string }> = {};
    const updated: Record<string, null> = {};
    const notUpdated: Record<string, { type: string }> = {};
    for (const [key, fields] of Object.entries((args.create ?? {}) as Record<string, Record<string, unknown>>)) {
      const existing = type === "Journal" ? this.journal.find((e) => e.date === fields.date) : undefined;
      if (existing) {
        notCreated[key] = { type: "alreadyExists", existingId: existing.id };
        continue;
      }
      const id = `${type === "SpaceNote" ? "sn" : type === "Journal" ? "sj" : "st"}${this.next++}`;
      if (type === "SpaceNote")
        this.notes.unshift({
          id,
          state: "note",
          text: "",
          tags: [],
          pinned: false,
          sourceNoteId: null,
          createdAt: now,
          updatedAt: now,
          ...fields,
        });
      else if (type === "Journal")
        this.journal.unshift({
          id,
          date: String(fields.date),
          text: "",
          private: false,
          createdAt: now,
          updatedAt: now,
          ...fields,
        });
      else {
        const due = (fields.due as string | null | undefined) ?? null;
        const kept = keptOf(fields.bucket as SpaceBucket | undefined);
        this.tasks.push({
          ...{ title: "", notes: "", done: false, order: null, parentId: null },
          ...(fields as Partial<SpaceTask>),
          id,
          due,
          kept,
          bucket: readBucket(due, kept),
          updatedAt: now,
        });
      }
      created[key] = { id };
    }
    for (const [id, patch] of Object.entries((args.update ?? {}) as Record<string, Record<string, unknown>>)) {
      const item = (type === "SpaceNote" ? this.notes : type === "Journal" ? this.journal : this.tasks).find(
        (x) => x.id === id,
      );
      if (!item) {
        notUpdated[id] = { type: "notFound" };
        continue;
      }
      if (type === "SpaceTask") {
        const task = item as SpaceTask & { kept: SpaceBucket | null };
        const due = "due" in patch ? ((patch.due as string | null) ?? null) : task.due;
        const kept = "bucket" in patch ? keptOf(patch.bucket as SpaceBucket) : "due" in patch ? null : task.kept;
        Object.assign(task, patch, { due, kept, bucket: readBucket(due, kept), updatedAt: now });
      } else Object.assign(item, patch, { updatedAt: now });
      updated[id] = null;
    }
    const destroyed: string[] = [];
    for (const id of (args.destroy ?? []) as string[]) {
      this.notes = this.notes.filter((x) => x.id !== id);
      this.journal = this.journal.filter((x) => x.id !== id);
      this.tasks = this.tasks.filter((x) => x.id !== id);
      destroyed.push(id);
    }
    return { created, notCreated, updated, notUpdated, destroyed, newState: String(this.next) };
  }
}

/** The bucket a write keeps: today, soon and someday; inbox and planned come from the due day. */
const keptOf = (bucket: SpaceBucket | undefined | null): SpaceBucket | null =>
  bucket === "today" || bucket === "soon" || bucket === "someday" ? bucket : null;
