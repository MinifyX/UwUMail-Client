// PRM 2 of the demo: channels the person made, handles, one-to-one chats, signals, suggestions and
// photo libraries, played like the server's JMAP methods (UwUMail-Server docs/plans/prm-channels.md).
// Made up; no service is named, the channels have neutral names like a person would give them.

import { demoDay } from "./demo-prm";
import type { ContactEntryInput, NewsInvocation } from "./types";

type Lang = "de" | "en";
type Json = Record<string, unknown>;
type Response = [string, Json];

interface Channel {
  id: string;
  kind: string;
  name: string;
  icon: string;
  color: string | null;
  linkTemplate: string | null;
  storeText: boolean;
  bridge: {
    hasToken: boolean;
    name: string | null;
    seenAt: string | null;
    state: string | null;
    detail: string | null;
  };
  createdAt: string;
}

interface Handle {
  id: string;
  channelId: string;
  value: string;
  displayName: string | null;
  phone: string | null;
  contactId: string | null;
  firstSeen: string;
  lastSeen: string;
  ignored: boolean;
  suggestedContactIds: string[];
}

interface Message {
  id: string;
  channelId: string;
  conversationId: string;
  handleId: string;
  kind: "message" | "call";
  direction: "in" | "out";
  sentAt: string;
  text: string | null;
  attachments: { kind: string; name: string; size: number }[];
  durationSeconds: number | null;
  editedAt: null;
  deleted: false;
}

interface Suggestion {
  id: string;
  kind: string;
  contactId: string | null;
  payload: Json;
  source: "rule" | "ai";
  state: string;
  createdAt: string;
}

/** An ISO time `days` ago at `hh:mm` local. */
function at(days: number, time: string): string {
  const date = new Date(`${demoDay(-days)}T${time}:00`);
  return date.toISOString();
}

let next = 100;
const newId = (prefix: string) => `${prefix}${next++}`;

export class DemoPrmChannels {
  private channels: Channel[];
  private handles: Handle[];
  private messages: Message[];
  private manual: { contactId: string; day: string }[] = [];
  private suggestions: Suggestion[];
  private sources: {
    id: string;
    kind: string;
    name: string;
    baseUrl: string;
    username: string | null;
    status: string | null;
    detail: string | null;
    syncedAt: string | null;
  }[] = [];
  private people: { id: string; sourceId: string; name: string; contactId: string | null; ignored: boolean }[] = [];

  constructor(
    private lang: Lang,
    /** The demo's address book: for "did the check-in reach someone" and capture's names. */
    private contacts: () => { id: string; displayName: string }[],
    /** "Hab mich gemeldet" and assigned chats count as contact (prm.md §6). */
    private touched: (contactId: string, day: string) => void,
    private onChange: () => void,
    /** What accepting a suggestion does on the server (debts, rhythm, entries); throws when it can't. */
    private apply: (suggestion: { kind: string; contactId: string | null; payload: Json }, accept: Json) => void,
  ) {
    const de = lang === "de";
    const builtin = (kind: string, name: string, icon: string): Channel => ({
      id: `pc-${kind}`,
      kind,
      name,
      icon,
      color: null,
      linkTemplate: null,
      storeText: true,
      bridge: { hasToken: false, name: null, seenAt: null, state: null, detail: null },
      createdAt: at(400, "09:00"),
    });
    this.channels = [
      builtin("mail", de ? "Mail" : "Mail", "mail"),
      builtin("calendar", de ? "Kalender" : "Calendar", "users"),
      builtin("call", de ? "Anrufe" : "Calls", "phone"),
      builtin("manual", de ? "Gemeldet" : "Checked in", "heart"),
      {
        id: "pc1",
        kind: "custom",
        name: "Messenger",
        icon: "message",
        color: "#16a34a",
        linkTemplate: "https://messenger.example/chat/{handle}",
        storeText: true,
        bridge: { hasToken: true, name: "messenger-link/0.3", seenAt: at(0, "09:58"), state: "ok", detail: null },
        createdAt: at(60, "10:00"),
      },
      {
        id: "pc2",
        kind: "custom",
        name: de ? "Gaming-Chat" : "Gaming chat",
        icon: "headphones",
        color: "#7c3aed",
        linkTemplate: "https://games.example/dm/{handle}",
        storeText: true,
        bridge: { hasToken: false, name: null, seenAt: null, state: null, detail: null },
        createdAt: at(30, "10:00"),
      },
      {
        id: "pc3",
        kind: "custom",
        name: de ? "Foto-DMs" : "Photo DMs",
        icon: "camera",
        color: "#ea580c",
        linkTemplate: null,
        storeText: true,
        bridge: {
          hasToken: true,
          name: "dm-link/0.1",
          seenAt: at(2, "18:00"),
          state: "needsLogin",
          detail: de ? "Anmeldung nötig" : "Needs a login",
        },
        createdAt: at(20, "10:00"),
      },
    ];
    const handle = (h: Partial<Handle> & Pick<Handle, "id" | "channelId" | "value">): Handle => ({
      displayName: null,
      phone: null,
      contactId: null,
      firstSeen: at(50, "10:00"),
      lastSeen: at(1, "10:00"),
      ignored: false,
      suggestedContactIds: [],
      ...h,
    });
    this.handles = [
      handle({ id: "ph1", channelId: "pc1", value: "+491705550101", displayName: "Leni", contactId: "contact-leni" }),
      handle({ id: "ph2", channelId: "pc2", value: "noah#4821", displayName: "Noah", contactId: "contact-noah" }),
      handle({ id: "ph3", channelId: "pc3", value: "@mia.mood", displayName: "Mia", contactId: "contact-mia" }),
      handle({
        id: "ph4",
        channelId: "pc1",
        value: "+49305550103",
        displayName: "Finn C.",
        phone: "+49305550103",
        suggestedContactIds: ["contact-finn"],
      }),
      handle({
        id: "ph5",
        channelId: "pc3",
        value: "@leni.wanders",
        displayName: "Len",
        suggestedContactIds: ["contact-leni"],
      }),
      handle({ id: "ph6", channelId: "pc2", value: "pixel_lu", displayName: "Lu", suggestedContactIds: [] }),
    ];
    const say = (
      id: string,
      handleId: string,
      direction: "in" | "out",
      days: number,
      time: string,
      text: string | null,
      kind: "message" | "call" = "message",
    ): Message => {
      const h = this.handles.find((x) => x.id === handleId)!;
      return {
        id,
        channelId: h.channelId,
        conversationId: `pv-${handleId}`,
        handleId,
        kind,
        direction,
        sentAt: at(days, time),
        text,
        attachments: [],
        durationSeconds: kind === "call" ? 840 : null,
        editedAt: null,
        deleted: false,
      };
    };
    this.messages = de
      ? [
          say("pm1", "ph1", "in", 9, "22:04", "die fotos vom konzert sind sooo gut 😍"),
          say("pm2", "ph1", "in", 9, "22:05", "Schick mir die mal, die mit dem Konfetti!"),
          say("pm3", "ph1", "out", 9, "22:10", "klar, schick ich dir morgen"),
          say("pm4", "ph1", "in", 30, "19:30", null, "call"),
          say("pm5", "ph1", "out", 31, "08:12", "Bist du am Samstag beim Lauf dabei?"),
          say("pm6", "ph1", "in", 31, "08:40", "Ja! 10 km diesmal 💪"),
          say("pm7", "ph2", "in", 46, "21:00", "morgen wieder ne Runde?"),
          say("pm8", "ph2", "out", 46, "21:02", "klar, ab 20 Uhr"),
          say("pm9", "ph3", "in", 3, "12:00", "haha das bin ja ich"),
          say("pm10", "ph4", "in", 1, "17:45", "bin um 8 da, Glühwein?"),
          say("pm11", "ph5", "in", 3, "11:20", "schau mal, das Bild vom Lauf"),
          say("pm12", "ph6", "in", 20, "23:10", "hast du die Datei noch?"),
        ]
      : [
          say("pm1", "ph1", "in", 9, "22:04", "the concert photos are sooo good 😍"),
          say("pm2", "ph1", "in", 9, "22:05", "Send them to me, the ones with the confetti!"),
          say("pm3", "ph1", "out", 9, "22:10", "sure, I'll send them tomorrow"),
          say("pm4", "ph1", "in", 30, "19:30", null, "call"),
          say("pm5", "ph1", "out", 31, "08:12", "Are you in for the run on Saturday?"),
          say("pm6", "ph1", "in", 31, "08:40", "Yes! 10 km this time 💪"),
          say("pm7", "ph2", "in", 46, "21:00", "another round tomorrow?"),
          say("pm8", "ph2", "out", 46, "21:02", "sure, from 8 pm"),
          say("pm9", "ph3", "in", 3, "12:00", "haha that's me"),
          say("pm10", "ph4", "in", 1, "17:45", "there at 8, mulled wine?"),
          say("pm11", "ph5", "in", 3, "11:20", "look, the picture from the run"),
          say("pm12", "ph6", "in", 20, "23:10", "do you still have the file?"),
        ];
    this.suggestions = [
      {
        id: "ps1",
        kind: "payment",
        contactId: "contact-leni",
        payload: {
          direction: "in",
          amount: { amount: "35.00", currency: "EUR" },
          counterparty: { name: "Leni Wanders", email: null },
          note: de ? "Konzertkarte" : "Concert ticket",
        },
        source: "rule",
        state: "open",
        createdAt: at(0, "08:00"),
      },
      {
        id: "ps2",
        kind: "rhythm",
        contactId: "contact-mia",
        payload: { days: 28 },
        source: "rule",
        state: "open",
        createdAt: at(2, "18:00"),
      },
      {
        id: "ps3",
        kind: "task",
        contactId: "contact-leni",
        payload: {
          entry: {
            kind: "task",
            contactIds: ["contact-leni"],
            title: de ? "Konzertfotos schicken" : "Send the concert photos",
            text: null,
            date: null,
            done: false,
          },
          reason: de ? "„klar, schick ich dir morgen“" : "“sure, I'll send them tomorrow”",
        },
        source: "ai",
        state: "open",
        createdAt: at(8, "01:00"),
      },
      {
        id: "ps4",
        kind: "cheatSheet",
        contactId: "contact-leni",
        payload: {
          text: de
            ? "Zuletzt: Konzert. Offen: Konzertfotos schicken. Frag nach: dem 10-km-Lauf."
            : "Last: the concert. Open: send the concert photos. Ask about: the 10 km run.",
          until: at(-1, "23:00"),
        },
        source: "ai",
        state: "open",
        createdAt: at(0, "07:00"),
      },
    ];
  }

  private channelOf = (id: unknown) => this.channels.find((c) => c.id === id);

  /** Signals as the server keeps them: per card, day, channel, direction, with a count. */
  private signals(contactId: string): Json[] {
    const counts = new Map<string, Json>();
    const add = (day: string, channelId: string, direction: string) => {
      const key = `${day}|${channelId}|${direction}`;
      const row = counts.get(key) ?? { contactId, day, channelId, direction, count: 0 };
      row.count = (row.count as number) + 1;
      counts.set(key, row);
    };
    for (const message of this.messages) {
      const handle = this.handles.find((h) => h.id === message.handleId);
      if (handle?.contactId !== contactId) continue;
      const local = new Date(message.sentAt);
      const day = `${local.getFullYear()}-${String(local.getMonth() + 1).padStart(2, "0")}-${String(local.getDate()).padStart(2, "0")}`;
      add(day, message.channelId, message.direction);
    }
    for (const check of this.manual) if (check.contactId === contactId) add(check.day, "pc-manual", "out");
    return [...counts.values()].sort((a, b) => String(b.day).localeCompare(String(a.day)));
  }

  private messageRow(message: Message): Json {
    const handle = this.handles.find((h) => h.id === message.handleId);
    const channel = this.channelOf(message.channelId);
    return {
      ...message,
      contactId: handle?.contactId ?? null,
      text: channel?.storeText === false ? null : message.text,
    };
  }

  private capture(text: string, picked: string[]): Json[] {
    const de = this.lang === "de";
    const named = this.contacts()
      .filter((c) => {
        const first = c.displayName.split(" ")[0];
        return first && first.length > 2 && text.toLowerCase().includes(first.toLowerCase());
      })
      .map((c) => c.id);
    const ids = [...new Set([...picked, ...named])];
    if (ids.length === 0) return [];
    const proposals: { entry: ContactEntryInput; reason: string }[] = [
      {
        entry: {
          kind: "activity",
          contactIds: ids,
          title: de ? "Treffen" : "Meet-up",
          text: text.slice(0, 200),
          date: demoDay(),
          time: null,
          durationMinutes: null,
        },
        reason: de ? "Ihr habt euch heute gesehen" : "You met today",
      },
    ];
    const move = /(umzug|zieht|moving|moves)/i.test(text);
    if (move)
      proposals.push({
        entry: {
          kind: "lifeEvent",
          contactIds: [ids[0]!],
          title: de ? "Umzug" : "Moving",
          text: null,
          date: null,
          category: "home",
        },
        reason: de ? "Ein Umzug wurde erwähnt" : "A move was mentioned",
      });
    proposals.push({
      entry: {
        kind: "note",
        contactIds: [ids[0]!],
        title: null,
        text: text.slice(0, 500),
        date: demoDay(),
        pinned: false,
      },
      reason: de ? "Als Notiz behalten" : "Keep it as a note",
    });
    return proposals;
  }

  call(calls: NewsInvocation[]): Response[] {
    const results: Response[] = [];
    const resolve = (args: Json): Json => {
      const ref = args["#ids"] as { resultOf: string } | undefined;
      if (!ref) return args;
      const from = results[Number(ref.resultOf)]?.[1];
      return { ...args, ids: (from?.ids as string[]) ?? [] };
    };
    let changed = false;
    for (const [name, raw] of calls) {
      const args = resolve(raw);
      const ids = args.ids as string[] | null | undefined;
      const filter = (args.filter ?? {}) as Json;
      const pick = <T extends { id: string }>(list: T[]) =>
        ids == null ? list : list.filter((item) => ids.includes(item.id));
      switch (name) {
        case "PrmChannel/get":
          results.push([name, { list: pick(this.channels).map((c) => structuredClone(c)) }]);
          break;
        case "PrmChannel/set": {
          const created: Json = {};
          const updated: Json = {};
          const notUpdated: Json = {};
          for (const [key, input] of Object.entries((args.create ?? {}) as Record<string, Json>)) {
            const channel: Channel = {
              id: newId("pc"),
              kind: "custom",
              name: String(input.name ?? "").slice(0, 80),
              icon: String(input.icon ?? "message"),
              color: (input.color as string | null) ?? null,
              linkTemplate: (input.linkTemplate as string | null) ?? null,
              storeText: true,
              bridge: { hasToken: true, name: null, seenAt: null, state: null, detail: null },
              createdAt: new Date().toISOString(),
            };
            this.channels.push(channel);
            created[key] = { id: channel.id, bridgeToken: `uwub_demo${next}` };
          }
          for (const [id, patch] of Object.entries((args.update ?? {}) as Record<string, Json>)) {
            const channel = this.channelOf(id);
            if (!channel || channel.kind !== "custom") {
              notUpdated[id] = { type: "notFound" };
              continue;
            }
            const { rotateToken, ...rest } = patch;
            Object.assign(channel, rest);
            if (rotateToken) {
              channel.bridge = { hasToken: true, name: null, seenAt: null, state: null, detail: null };
              updated[id] = { bridgeToken: `uwub_demo${next++}` };
            } else updated[id] = null;
          }
          for (const id of (args.destroy ?? []) as string[]) {
            this.channels = this.channels.filter((c) => c.id !== id || c.kind !== "custom");
            const gone = new Set(this.handles.filter((h) => h.channelId === id).map((h) => h.id));
            this.handles = this.handles.filter((h) => !gone.has(h.id));
            this.messages = this.messages.filter((m) => m.channelId !== id);
          }
          changed = true;
          results.push([name, { created, updated, notUpdated, destroyed: args.destroy ?? [] }]);
          break;
        }
        case "PrmHandle/query": {
          const list = this.handles.filter(
            (h) =>
              (filter.contactId === undefined || h.contactId === filter.contactId) &&
              (filter.channelId === undefined || h.channelId === filter.channelId) &&
              (filter.unassigned !== true || (h.contactId === null && !h.ignored)),
          );
          results.push([name, { ids: list.map((h) => h.id) }]);
          break;
        }
        case "PrmHandle/get":
          results.push([name, { list: pick(this.handles).map((h) => structuredClone(h)) }]);
          break;
        case "PrmHandle/set": {
          for (const [id, patch] of Object.entries((args.update ?? {}) as Record<string, Json>)) {
            const handle = this.handles.find((h) => h.id === id);
            if (!handle) continue;
            if ("contactId" in patch) handle.contactId = (patch.contactId as string | null) ?? null;
            if ("ignored" in patch) handle.ignored = patch.ignored === true;
            // Assigning backfills the card's last contact from its chats (§5.4).
            if (handle.contactId) {
              const last = this.messages
                .filter((m) => m.handleId === handle.id)
                .map((m) => m.sentAt.slice(0, 10))
                .sort()
                .pop();
              if (last) this.touched(handle.contactId, last);
            }
          }
          changed = true;
          results.push([name, { updated: args.update ?? {} }]);
          break;
        }
        case "PrmMessage/query": {
          const contactHandles = (contactId: unknown) =>
            new Set(this.handles.filter((h) => h.contactId === contactId).map((h) => h.id));
          const mine = filter.contactId ? contactHandles(filter.contactId) : null;
          const text = typeof filter.text === "string" ? filter.text.toLowerCase() : null;
          const sort = (args.sort as { isAscending?: boolean }[] | undefined)?.[0];
          const list = this.messages
            .filter(
              (m) =>
                (!mine || mine.has(m.handleId)) &&
                (!filter.channelId || m.channelId === filter.channelId) &&
                (!filter.conversationId || m.conversationId === filter.conversationId) &&
                (!filter.before || m.sentAt < String(filter.before)) &&
                (!filter.after || m.sentAt >= String(filter.after)) &&
                (!text || (m.text ?? "").toLowerCase().includes(text)),
            )
            .sort((a, b) => (sort?.isAscending ? 1 : -1) * a.sentAt.localeCompare(b.sentAt))
            .slice(0, Number(args.limit ?? 50));
          results.push([name, { ids: list.map((m) => m.id) }]);
          break;
        }
        case "PrmMessage/get":
          results.push([name, { list: pick(this.messages).map((m) => this.messageRow(m)) }]);
          break;
        case "PrmSignal/query":
          results.push([name, { list: this.signals(String(filter.contactId)).slice(0, Number(args.limit ?? 200)) }]);
          break;
        case "Prm/checkIn": {
          const day = demoDay();
          for (const id of (args.contactIds ?? []) as string[]) {
            this.manual.push({ contactId: id, day });
            this.touched(id, day);
          }
          changed = true;
          results.push([name, { date: day }]);
          break;
        }
        case "Prm/importChat":
          results.push(
            args.ownName
              ? [name, { imported: true, names: [], accepted: 0 }]
              : [name, { imported: false, names: ["Ich", "Leni"] }],
          );
          break;
        case "PrmSuggestion/query":
          results.push([name, { ids: this.suggestions.filter((s) => s.state === "open").map((s) => s.id) }]);
          break;
        case "PrmSuggestion/get":
          results.push([name, { list: pick(this.suggestions).map((s) => structuredClone(s)) }]);
          break;
        case "PrmSuggestion/set":
          for (const [id, patch] of Object.entries((args.update ?? {}) as Record<string, Json>)) {
            const suggestion = this.suggestions.find((s) => s.id === id);
            if (!suggestion) continue;
            if (patch.state === "accepted") this.apply(suggestion, (patch.accept ?? {}) as Json);
            suggestion.state = String(patch.state);
          }
          changed = true;
          results.push([name, { updated: args.update ?? {} }]);
          break;
        case "Prm/capture":
          results.push([
            name,
            { proposals: this.capture(String(args.text ?? ""), (args.contactIds ?? []) as string[]) },
          ]);
          break;
        case "PrmPhotoSource/get":
          results.push([name, { list: structuredClone(this.sources) }]);
          break;
        case "PrmPhotoSource/set": {
          for (const input of Object.values((args.create ?? {}) as Record<string, Json>)) {
            const id = newId("pp");
            this.sources.push({
              id,
              kind: String(input.kind),
              name: String(input.name ?? input.kind),
              baseUrl: String(input.baseUrl),
              username: typeof input.username === "string" ? input.username : null,
              status: "ok",
              detail: null,
              syncedAt: new Date().toISOString(),
            });
            const de = this.lang === "de";
            this.people.push(
              { id: newId("pf"), sourceId: id, name: "Leni", contactId: null, ignored: false },
              {
                id: newId("pf"),
                sourceId: id,
                name: de ? "Unbekannt 1" : "Unknown 1",
                contactId: null,
                ignored: false,
              },
            );
          }
          for (const id of (args.destroy ?? []) as string[]) {
            this.sources = this.sources.filter((s) => s.id !== id);
            this.people = this.people.filter((p) => p.sourceId !== id);
          }
          changed = true;
          results.push([name, { created: {}, destroyed: args.destroy ?? [] }]);
          break;
        }
        case "PrmPhotoSource/test":
          results.push([name, { ok: true, people: 2 }]);
          break;
        case "PrmPhotoPerson/query":
          results.push([name, { ids: this.people.map((p) => p.id) }]);
          break;
        case "PrmPhotoPerson/get":
          results.push([
            name,
            {
              list: pick(this.people).map((p) => ({
                ...p,
                suggestedContactIds: p.name === "Leni" && !p.contactId ? ["contact-leni"] : [],
              })),
            },
          ]);
          break;
        case "PrmPhotoPerson/set":
          for (const [id, patch] of Object.entries((args.update ?? {}) as Record<string, Json>)) {
            const person = this.people.find((p) => p.id === id);
            if (!person) continue;
            if ("contactId" in patch) person.contactId = (patch.contactId as string | null) ?? null;
            if ("ignored" in patch) person.ignored = patch.ignored === true;
          }
          changed = true;
          results.push([name, { updated: args.update ?? {} }]);
          break;
        default:
          results.push(["error", { type: "unknownMethod" }]);
      }
    }
    if (changed) this.onChange();
    return results;
  }
}
