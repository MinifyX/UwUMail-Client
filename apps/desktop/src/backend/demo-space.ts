import { addDays, todayKey } from "@/lib/calendarDates";
import type { JournalEntry, NewsInvocation, SpaceBucket, SpaceNote, SpaceTask, YearReview } from "./types";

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
  /** Journal photos by blob id, as data: URLs. */
  private photos = new Map<string, string>();

  constructor(
    readonly accountId: string,
    now: Date = new Date(),
    /** Whether the "AI" sorts new captures by itself (`space.ai`), and what to call once it did. */
    private readonly ai: { on: () => boolean; changed: () => void; delay: number } = {
      on: () => false,
      changed: () => {},
      delay: 0,
    },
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
      note("sn5", "processed", "Zahnarzt anrufen, Termin fürs neue Jahr", 6, {
        results: [{ type: "SpaceTask", id: "st2", person: null }],
        sortError: null,
      }),
      note("sn6", "processed", "Mittwoch 20 Uhr Kino mit Nyu", 3, {
        results: [
          { type: "EventSuggestion", title: "Kino mit Nyu", start: `${addDays(today, 2)}T20:00:00`, people: ["Nyu"] },
        ],
        sortError: null,
      }),
    ];
    this.journal = [
      {
        id: "sj1",
        date: addDays(today, -1),
        text: "Langer Spaziergang am Fluss, danach Waffeln. Guter Tag.",
        private: false,
        mood: 4,
        moodLabel: null,
        prompt: null,
        photos: [],
        links: [{ type: "contact", id: "contact-leni" }],
        createdAt: at(30),
        updatedAt: at(30),
      },
      { id: "sj2", date: addDays(today, -3), text: "", private: true, createdAt: at(80), updatedAt: at(80) },
    ];
    const last = now.getFullYear() - 1;
    this.journal.push({
      id: "sj3",
      date: `${last}-12-31`,
      text: `Rückblick ${last}`,
      private: false,
      review: {
        ...reviewOf([last], [{ year: last, done: 212, notes: 64, entries: 188 }]),
        summary:
          "Ein Jahr mit viel Bewegung: der Umzug im Frühjahr, danach endlich Zeit fürs Backen und lange Spaziergänge. Du hast mehr abgehakt, als es sich angefühlt hat.",
      },
      createdAt: `${last}-12-31T18:00:00.000Z`,
      updatedAt: `${last}-12-31T18:00:00.000Z`,
    });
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
      alert: null,
      sourceNoteId: null,
      done: false,
      order: null,
      parentId: null,
      updatedAt: at(5),
      ...extra,
    });
    this.tasks = [
      task("st1", "Geschenke einpacken", today, null, {
        notes: "Papier ist im Keller",
        links: [{ type: "contact", id: "contact-leni" }],
      }),
      task("st2", "Zahnarzt anrufen", null, "today", { sourceNoteId: "sn5" }),
      task("st3", "Steuerunterlagen sortieren", null, "soon"),
      task("st4", "Reifenwechsel", `${addDays(today, 4)}T09:30:00`, null, { alert: `${addDays(today, 4)}T08:30:00` }),
      task("st5", "Spanisch lernen", null, "someday"),
      task("st6", "Kassenbon für den Mixer suchen", null, null),
      task("st7", "Tesafilm kaufen", today, null, { parentId: "st1" }),
      task("st8", "Abwasch", today, null, { done: true, completedAt: at(2) }),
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
      if (this.ai.on()) this.sortSoon([id]);
      return { id };
    }
    if (name === "SpaceNote/process") {
      const ids = (args.ids as string[]).filter((id, i, all) => all.indexOf(id) === i);
      const inbox = ids.filter((id) => this.notes.some((n) => n.id === id && n.state === "inbox"));
      this.sortSoon(inbox);
      return {
        processing: inbox,
        notProcessing: Object.fromEntries(
          ids.filter((id) => !inbox.includes(id)).map((id) => [id, { type: "notFound" }]),
        ),
      };
    }
    if (name === "Space/prompt") {
      const date = typeof args.date === "string" ? args.date : todayKey();
      const list = String(args.language ?? "de").startsWith("de") ? PROMPTS_DE : PROMPTS_EN;
      const day = Math.floor(new Date(`${date}T12:00:00Z`).getTime() / 86_400_000);
      return { date, prompt: list[day % list.length], source: "list" };
    }
    if (name === "Space/review") {
      const years = [...new Set(args.years as number[])].sort();
      const thisYear = new Date().getFullYear();
      if (years.length < 1 || years.length > 5 || years.some((y) => !Number.isInteger(y) || y < 1970 || y > thisYear))
        throw new Error("invalidArguments");
      const counts = years.map((year) => this.counts(year));
      if (counts.every((c) => c.done + c.notes + c.entries === 0)) throw new Error("nothingFound");
      const now = new Date().toISOString();
      const id = `sj${this.next++}`;
      const date = years.length === 1 && years[0]! < thisYear ? `${years[0]}-12-31` : todayKey();
      this.journal.unshift({
        id,
        date,
        text: "",
        private: false,
        review: { ...reviewOf(years, counts), pending: true, themes: [], people: [], highlights: [], summary: "" },
        createdAt: now,
        updatedAt: now,
      });
      setTimeout(() => {
        const entry = this.journal.find((e) => e.id === id);
        if (!entry) return;
        entry.review = reviewOf(years, counts);
        entry.text = `Rückblick ${years.join(", ")}\n\n${entry.review.summary}`;
        entry.updatedAt = new Date().toISOString();
        this.ai.changed();
      }, this.ai.delay * 2);
      return { jobId: id };
    }
    if (name === "Space/linksFor") {
      const [type, id] =
        (
          [
            ["contact", args.contactId],
            ["email", args.emailId],
            ["event", args.eventId],
            ["document", args.documentId],
          ] as const
        ).find(([, value]) => typeof value === "string") ?? [];
      if (!type) throw new Error("invalidArguments");
      const linked = (links?: { type: string; id: string }[]) => links?.some((l) => l.type === type && l.id === id);
      return {
        type,
        id,
        items: [
          ...this.notes.filter((n) => linked(n.links)).map((n) => ({ type: "SpaceNote", id: n.id })),
          ...this.journal.filter((e) => linked(e.links)).map((e) => ({ type: "Journal", id: e.id })),
          ...this.tasks.filter((t) => linked(t.links)).map((t) => ({ type: "SpaceTask", id: t.id })),
        ],
      };
    }
    if (name === "SpaceTask/moveToTomorrow") {
      const today = todayKey();
      const tomorrow = addDays(today, 1);
      const ids =
        (args.ids as string[] | null | undefined) ??
        this.tasks.filter((t) => !t.done && t.bucket === "today").map((t) => t.id);
      const moved: Record<string, SpaceTask> = {};
      const notMoved: Record<string, { type: string }> = {};
      for (const id of ids) {
        const task = this.tasks.find((t) => t.id === id);
        if (!task) notMoved[id] = { type: "notFound" };
        else if (task.done) notMoved[id] = { type: "invalidProperties" };
        else {
          const due = !task.due || task.due.slice(0, 10) <= today ? tomorrow + (task.due?.slice(10) ?? "") : task.due;
          const alert = task.alert && task.alert.slice(0, 10) <= today ? tomorrow + task.alert.slice(10) : task.alert;
          Object.assign(task, {
            due,
            alert,
            kept: null,
            bucket: readBucket(due, null),
            updatedAt: new Date().toISOString(),
          });
          moved[id] = structuredClone(task);
        }
      }
      return { moved, notMoved };
    }
    if (name === "SpaceNote/undo") {
      const note = this.notes.find((n) => n.id === args.id);
      if (!note || note.state !== "processed") throw new Error("invalidArguments");
      for (const result of note.results ?? []) {
        if (result.type === "SpaceTask") this.tasks = this.tasks.filter((t) => t.id !== result.id);
        if (result.type === "SpaceNote") this.notes = this.notes.filter((n) => n.id !== result.id);
      }
      Object.assign(note, { state: "inbox", results: [], updatedAt: new Date().toISOString() });
      return { id: note.id };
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

  /** What the server counts for a year review: done tasks, notes and journal entries that aren't private. */
  private counts(year: number) {
    const inYear = (date?: string | null) => !!date && date.startsWith(String(year));
    return {
      year,
      done: this.tasks.filter((t) => t.done && inYear(t.completedAt)).length,
      notes: this.notes.filter((n) => inYear(n.createdAt)).length,
      entries: this.journal.filter((e) => !e.private && !e.review && inYear(e.date)).length,
    };
  }

  /** The demo's "AI": a time ("um 9", "14:30 Uhr") makes a reminder, "Idee" a note, anything else a task for today. */
  private sortSoon(ids: string[]) {
    if (ids.length === 0) return;
    setTimeout(() => {
      for (const id of ids) this.sort(id);
      this.ai.changed();
    }, this.ai.delay);
  }

  sort(id: string) {
    const note = this.notes.find((n) => n.id === id && n.state === "inbox");
    if (!note) return;
    const now = new Date().toISOString();
    const text = note.text.trim();
    const title = (text.split("\n")[0] ?? "").slice(0, 200);
    const made = `${/^(idee|idea)\b/i.test(text) ? "sn" : "st"}${this.next++}`;
    if (made.startsWith("sn")) {
      this.notes.unshift({
        ...note,
        id: made,
        state: "note",
        sourceNoteId: id,
        results: undefined,
        createdAt: now,
        updatedAt: now,
      });
    } else {
      const time = /(?:\bum\s+|\bat\s+)(\d{1,2})(?::(\d{2}))?|(\d{1,2}):(\d{2})\s*uhr/i.exec(text);
      const day = /\b(morgen|tomorrow)\b/i.test(text) ? addDays(todayKey(), 1) : todayKey();
      const hour = time ? Number(time[1] ?? time[3]) : null;
      const at =
        hour !== null && hour < 24
          ? `${day}T${String(hour).padStart(2, "0")}:${time![2] ?? time![4] ?? "00"}:00`
          : null;
      const due = at ?? day;
      this.tasks.push({
        ...{ notes: "", done: false, order: null, parentId: null, kept: null },
        id: made,
        title,
        due,
        alert: at,
        bucket: readBucket(due, null),
        updatedAt: now,
        sourceNoteId: id,
      });
    }
    Object.assign(note, {
      state: "processed",
      results: [
        made.startsWith("sn") ? { type: "SpaceNote", id: made } : { type: "SpaceTask", id: made, person: null },
      ],
      sortError: null,
      updatedAt: now,
    });
  }

  private query(type: string, filter: Record<string, unknown>): { id: string }[] {
    const text = typeof filter.text === "string" ? filter.text.toLowerCase() : null;
    if (type === "SpaceNote") {
      return this.notes
        .filter((n) => (!filter.state || n.state === filter.state) && (!text || n.text.toLowerCase().includes(text)))
        .sort((a, b) => b.updatedAt.localeCompare(a.updatedAt));
    }
    if (type === "Journal") return [...this.journal].sort((a, b) => b.date.localeCompare(a.date));
    return this.tasks
      .filter(
        (t) => (filter.done === undefined || t.done === filter.done) && (!filter.bucket || t.bucket === filter.bucket),
      )
      .sort((a, b) => (filter.done ? b.updatedAt.localeCompare(a.updatedAt) : 0));
  }

  /** Keeps a photo the page uploaded; returns its blob id. */
  upload(dataUrl: string): string {
    const id = `U${this.next++}`;
    this.photos.set(id, dataUrl);
    return id;
  }

  /** Like the server: uploads (`U…`) named in a journal's `photos` become its own photos (`J…`). */
  private sealPhotos(fields: Record<string, unknown>) {
    if (!Array.isArray(fields.photos)) return undefined;
    fields.photos = (fields.photos as string[]).map((id) => {
      const data = id.startsWith("U") ? this.photos.get(id) : undefined;
      if (data === undefined) return id;
      const sealed = `J${this.next++}`;
      this.photos.set(sealed, data);
      return sealed;
    });
    return { photos: fields.photos as string[] };
  }

  photo(blobId: string): string | undefined {
    return this.photos.get(blobId);
  }

  private set(type: string, args: Record<string, unknown>): Record<string, unknown> {
    const now = new Date().toISOString();
    const created: Record<string, { id: string; photos?: string[] }> = {};
    const notCreated: Record<string, { type: string; existingId?: string }> = {};
    const updated: Record<string, { photos: string[] } | null> = {};
    const notUpdated: Record<string, { type: string }> = {};
    for (const [key, fields] of Object.entries((args.create ?? {}) as Record<string, Record<string, unknown>>)) {
      const existing = type === "Journal" ? this.journal.find((e) => e.date === fields.date && !e.review) : undefined;
      if (existing) {
        notCreated[key] = { type: "alreadyExists", existingId: existing.id };
        continue;
      }
      const sealed = type === "Journal" ? this.sealPhotos(fields) : undefined;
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
          ...{ title: "", notes: "", done: false, order: null, parentId: null, alert: null, sourceNoteId: null },
          ...(fields as Partial<SpaceTask>),
          id,
          due,
          kept,
          bucket: readBucket(due, kept),
          updatedAt: now,
        });
      }
      created[key] = { id, ...sealed };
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
        const completedAt = "done" in patch ? (patch.done ? now : null) : task.completedAt;
        Object.assign(task, patch, { due, kept, completedAt, bucket: readBucket(due, kept), updatedAt: now });
      } else Object.assign(item, patch, { updatedAt: now });
      updated[id] =
        (type === "Journal" && "photos" in patch && this.sealPhotos(item as unknown as Record<string, unknown>)) ||
        null;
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

/** A finished year review as the demo's "AI" writes it. */
function reviewOf(years: number[], counts: YearReview["counts"]): YearReview {
  return {
    years,
    pending: false,
    error: null,
    counts,
    summary:
      "Du hast viel geschafft und trotzdem Zeit für die Menschen gefunden, die dir wichtig sind. Spaziergänge am Fluss und Waffeln danach waren dein Ritual.",
    themes: ["Zuhause", "Spaziergänge", "Backen"],
    people: ["Leni Wanders", "Nyu"],
    highlights: ["Der lange Spaziergang am Fluss mit Leni.", "Endlich die Steuerunterlagen sortiert."],
    comparison: years.length > 1 ? `Mehr erledigt als ${years[0]}, und öfter ins Journal geschrieben.` : null,
  };
}

/** The bucket a write keeps: today, soon and someday; inbox and planned come from the due day. */
const keptOf = (bucket: SpaceBucket | undefined | null): SpaceBucket | null =>
  bucket === "today" || bucket === "soon" || bucket === "someday" ? bucket : null;

/** The demo's writing prompts (the server has 30 per language). */
const PROMPTS_DE = [
  "Worüber hast du heute gelacht?",
  "Was hat dir heute Kraft gegeben?",
  "Wofür bist du heute dankbar?",
  "Was möchtest du morgen anders machen?",
  "Wer hat dir heute gutgetan?",
];
const PROMPTS_EN = [
  "What made you laugh today?",
  "What gave you energy today?",
  "What are you grateful for today?",
  "What would you do differently tomorrow?",
  "Who was good for you today?",
];
