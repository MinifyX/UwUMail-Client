/**
 * PRM 2 on a UwUMail server (`urn:uwumail:jmap:prmchannels`, UwUMail-Server
 * docs/plans/prm-channels.md): channels the person makes, handles, one-to-one chats, signals,
 * suggestions, capture, check-ins, chat imports, photo libraries and the PRM switch with its
 * presets. The page speaks the methods itself through `prmCall`; the server's card and entry ids
 * become app ids here (`prmContactPrefix`). What the server sends is read with bounds.
 */

import { backend } from "./backend";
import { toContactEntry } from "./prm";
import type { ContactEntry, ContactEntryInput, NewsInvocation } from "./types";

type Json = Record<string, unknown>;

export type BridgeState = "ok" | "needsLogin" | "error";

export interface PrmChannel {
  id: string;
  /** `custom`, or a built-in: `mail`, `calendar`, `call`, `manual`, `photos:<source>`. */
  kind: string;
  name: string;
  /** A key of the design's channel icons (`channelIcon`). */
  icon: string;
  color: string | null;
  /** `https://…/{handle}`: where "open" goes. */
  linkTemplate: string | null;
  storeText: boolean;
  bridge: {
    hasToken: boolean;
    name: string | null;
    seenAt: string | null;
    state: BridgeState | null;
    detail: string | null;
  };
  createdAt: string;
}

export interface PrmHandle {
  id: string;
  channelId: string;
  value: string;
  displayName: string | null;
  phone: string | null;
  contactId: string | null;
  firstSeen: string;
  lastSeen: string;
  ignored: boolean;
  /** The server's guesses for an unassigned handle, best first (§6.1). */
  suggestedContactIds: string[];
}

export interface PrmMessage {
  id: string;
  channelId: string;
  conversationId: string;
  handleId: string;
  contactId: string | null;
  kind: "message" | "call";
  direction: "in" | "out";
  sentAt: string;
  text: string | null;
  attachments: { kind: string; name: string; size: number }[];
  durationSeconds: number | null;
  editedAt: string | null;
  deleted: boolean;
}

export interface PrmSignal {
  contactId: string;
  /** YYYY-MM-DD */
  day: string;
  channelId: string;
  direction: "in" | "out";
  count: number;
}

export type SuggestionKind =
  "payment" | "rhythm" | "fact" | "lifeEvent" | "task" | "gift" | "askAbout" | "cheatSheet" | "howWas" | "digest";

/**
 * How accepting goes; the server applies it (`PrmSuggestion/set` `accept`), the app never does it
 * a second time. Ids are the app's.
 */
export type SuggestionAccept =
  | { action: "settle" | "subtract"; debtId: string }
  | { action: "create"; contactId?: string; title?: string }
  | { text?: string };

export interface PrmSuggestion {
  id: string;
  kind: SuggestionKind;
  contactId: string | null;
  payload: Json;
  source: "rule" | "ai";
  state: "open" | "accepted" | "dismissed" | "never";
  createdAt: string;
}

export type PhotoSourceKind = "immich" | "photoprism" | "synology";
export const PHOTO_SOURCE_KINDS: readonly PhotoSourceKind[] = ["immich", "photoprism", "synology"];

export interface PrmPhotoSource {
  id: string;
  kind: PhotoSourceKind;
  name: string;
  baseUrl: string;
  /** `new`, `ok` or `error`; `detail` says why. */
  status: string | null;
  detail: string | null;
  syncedAt: string | null;
}

export interface PrmPhotoPerson {
  id: string;
  sourceId: string;
  name: string;
  contactId: string | null;
  ignored: boolean;
  suggestedContactIds: string[];
}

/** A proposal of `Prm/capture`: a ready entry (app ids) and why; saved with `createContactEntry`. */
export interface CaptureProposal {
  entry: ContactEntryInput;
  reason: string | null;
}

/** The PRM error a method answered with (`type`, e.g. `prmDisabled`). */
export class PrmError extends Error {
  constructor(
    readonly type: string,
    readonly details: Json = {},
  ) {
    super(typeof details.description === "string" ? details.description : type);
  }
}

const isObject = (value: unknown): value is Json =>
  typeof value === "object" && value !== null && !Array.isArray(value);
const str = (value: unknown, max = 2000): string | null =>
  typeof value === "string" && value !== "" ? value.slice(0, max) : null;
const strs = (value: unknown): string[] =>
  Array.isArray(value) ? value.filter((v): v is string => typeof v === "string").slice(0, 50) : [];
const listOf = (response: Json): Json[] => (Array.isArray(response.list) ? response.list.filter(isObject) : []);

/** Runs PRM methods in one request; an `error` answer throws. */
export async function prmCall(accountId: string, calls: NewsInvocation[]): Promise<Json[]> {
  const responses = await backend().prmCall(accountId, calls);
  return responses.map(([name, args]) => {
    if (name === "error") throw new PrmError(String(args.type ?? "serverFail"), args);
    return args;
  });
}

async function one(accountId: string, name: string, args: Json = {}): Promise<Json> {
  const [response] = await prmCall(accountId, [[name, args]]);
  if (!response) throw new PrmError("serverFail");
  return response;
}

/** The first refusal of a `/set` answer as an error. */
function checkSet(response: Json) {
  for (const key of ["notCreated", "notUpdated", "notDestroyed"]) {
    const refused = Object.values((response[key] ?? {}) as Record<string, Json>)[0];
    if (refused) throw new PrmError(String(refused.type ?? "invalidProperties"), refused);
  }
}

/**
 * An entry a proposal or suggestion carries, as the app writes it: null for a kind this app
 * doesn't know (a newer server) or one without a contact.
 */
export function entryInput(raw: unknown): ContactEntryInput | null {
  if (!isObject(raw)) return null;
  const parsed = toContactEntry({ ...raw, id: "proposal" }) as Partial<ContactEntry> | null;
  if (!parsed || !parsed.contactIds?.length) return null;
  delete parsed.id;
  delete parsed.createdAt;
  delete parsed.updatedAt;
  return parsed as ContactEntryInput;
}

/** Turns the server's card and entry ids into the app's and back. */
export function prmIds(accountId: string) {
  const prefix = backend().prmContactPrefix(accountId);
  return {
    toApp: (id: string) => prefix + id,
    toRemote: (id: string) => (id.startsWith(prefix) ? id.slice(prefix.length) : id),
    toAppOrNull: (id: unknown) => (typeof id === "string" && id ? prefix + id : null),
  };
}

const BRIDGE_STATES: readonly BridgeState[] = ["ok", "needsLogin", "error"];

export function toChannel(raw: Json): PrmChannel | null {
  if (typeof raw.id !== "string" || typeof raw.name !== "string") return null;
  const bridge = isObject(raw.bridge) ? raw.bridge : {};
  return {
    id: raw.id,
    kind: str(raw.kind, 60) ?? "custom",
    name: raw.name.slice(0, 80),
    icon: str(raw.icon, 40) ?? "message",
    color: typeof raw.color === "string" && /^#[0-9a-f]{6}$/i.test(raw.color) ? raw.color : null,
    linkTemplate: str(raw.linkTemplate, 500),
    storeText: raw.storeText !== false,
    bridge: {
      hasToken: bridge.hasToken === true,
      name: str(bridge.name, 120),
      seenAt: str(bridge.seenAt, 40),
      state: BRIDGE_STATES.includes(bridge.state as BridgeState) ? (bridge.state as BridgeState) : null,
      detail: str(bridge.detail, 300),
    },
    createdAt: str(raw.createdAt, 40) ?? "",
  };
}

/**
 * Where "open" goes for a handle: the channel's template with the handle filled in, only http(s)
 * (the server checks it too). Null without a template or for anything else.
 */
export function channelLink(channel: Pick<PrmChannel, "linkTemplate">, handle: string): string | null {
  if (!channel.linkTemplate) return null;
  const url = channel.linkTemplate.replaceAll("{handle}", encodeURIComponent(handle));
  try {
    const parsed = new URL(url);
    return parsed.protocol === "https:" || parsed.protocol === "http:" ? parsed.href : null;
  } catch {
    return null;
  }
}

/** Custom channels may name only http(s) templates; empty is none. */
export function validTemplate(template: string): boolean {
  const value = template.trim();
  if (!value) return true;
  return channelLink({ linkTemplate: value }, "x") !== null;
}

export class PrmApi {
  private ids: ReturnType<typeof prmIds>;

  constructor(readonly accountId: string) {
    this.ids = prmIds(accountId);
  }

  private toHandle = (raw: Json): PrmHandle | null =>
    typeof raw.id === "string" && typeof raw.channelId === "string" && typeof raw.value === "string"
      ? {
          id: raw.id,
          channelId: raw.channelId,
          value: raw.value.slice(0, 200),
          displayName: str(raw.displayName, 200),
          phone: str(raw.phone, 40),
          contactId: this.ids.toAppOrNull(raw.contactId),
          firstSeen: str(raw.firstSeen, 40) ?? "",
          lastSeen: str(raw.lastSeen, 40) ?? "",
          ignored: raw.ignored === true,
          suggestedContactIds: strs(raw.suggestedContactIds).map(this.ids.toApp),
        }
      : null;

  private toMessage = (raw: Json): PrmMessage | null =>
    typeof raw.id === "string" && typeof raw.sentAt === "string"
      ? {
          id: raw.id,
          channelId: str(raw.channelId, 40) ?? "",
          conversationId: str(raw.conversationId, 40) ?? "",
          handleId: str(raw.handleId, 40) ?? "",
          contactId: this.ids.toAppOrNull(raw.contactId),
          kind: raw.kind === "call" ? "call" : "message",
          direction: raw.direction === "out" ? "out" : "in",
          sentAt: raw.sentAt,
          text: str(raw.text, 20000),
          attachments: (Array.isArray(raw.attachments) ? raw.attachments : [])
            .filter(isObject)
            .slice(0, 20)
            .map((a) => ({
              kind: str(a.kind, 20) ?? "file",
              name: str(a.name, 200) ?? "",
              size: typeof a.size === "number" ? a.size : 0,
            })),
          durationSeconds: typeof raw.durationSeconds === "number" ? raw.durationSeconds : null,
          editedAt: str(raw.editedAt, 40),
          deleted: raw.deleted === true,
        }
      : null;

  private toSuggestion = (raw: Json): PrmSuggestion | null => {
    if (typeof raw.id !== "string" || typeof raw.kind !== "string") return null;
    const payload = isObject(raw.payload) ? { ...raw.payload } : {};
    // Card and entry ids inside the payload are the server's too.
    for (const key of ["contactIds", "debtIds"])
      if (key in payload) payload[key] = strs(payload[key]).map(this.ids.toApp);
    if (isObject(payload.entry)) payload.entry = this.entryToApp(payload.entry);
    if (Array.isArray(payload.entries)) payload.entries = payload.entries.filter(isObject).map(this.entryToApp);
    return {
      id: raw.id,
      kind: raw.kind as SuggestionKind,
      contactId: this.ids.toAppOrNull(raw.contactId),
      payload,
      source: raw.source === "ai" ? "ai" : "rule",
      state: (["open", "accepted", "dismissed", "never"] as const).find((s) => s === raw.state) ?? "open",
      createdAt: str(raw.createdAt, 40) ?? "",
    };
  };

  private entryToApp = (entry: Json): Json => ({
    ...entry,
    contactIds: strs(entry.contactIds).map(this.ids.toApp),
    ...(typeof entry.relatedContactId === "string" ? { relatedContactId: this.ids.toApp(entry.relatedContactId) } : {}),
  });

  // Channels

  async channels(): Promise<PrmChannel[]> {
    const answer = await one(this.accountId, "PrmChannel/get", { ids: null });
    return listOf(answer)
      .map(toChannel)
      .filter((c): c is PrmChannel => c !== null);
  }

  /** Returns the new channel's id and its bridge token, shown once. */
  async createChannel(input: {
    name: string;
    icon: string;
    color: string | null;
    linkTemplate: string | null;
  }): Promise<{ id: string; bridgeToken: string | null }> {
    const answer = await one(this.accountId, "PrmChannel/set", { create: { c: { kind: "custom", ...input } } });
    checkSet(answer);
    const created = ((answer.created ?? {}) as Record<string, Json>).c ?? {};
    return { id: String(created.id ?? ""), bridgeToken: str(created.bridgeToken, 200) };
  }

  async updateChannel(
    id: string,
    patch: Partial<Pick<PrmChannel, "name" | "icon" | "color" | "linkTemplate" | "storeText">>,
  ) {
    checkSet(await one(this.accountId, "PrmChannel/set", { update: { [id]: patch } }));
  }

  /** A new bridge token (the old one stops working); shown once. */
  async rotateToken(id: string): Promise<string | null> {
    const answer = await one(this.accountId, "PrmChannel/set", { update: { [id]: { rotateToken: true } } });
    checkSet(answer);
    const updated = ((answer.updated ?? {}) as Record<string, Json | null>)[id];
    return str(updated?.bridgeToken, 200);
  }

  async deleteChannel(id: string) {
    checkSet(await one(this.accountId, "PrmChannel/set", { destroy: [id] }));
  }

  // Handles

  async handles(filter: { contactId?: string; unassigned?: boolean; channelId?: string }): Promise<PrmHandle[]> {
    const remote: Json = { ...filter };
    if (filter.contactId) remote.contactId = this.ids.toRemote(filter.contactId);
    const [, got] = await prmCall(this.accountId, [
      ["PrmHandle/query", { filter: remote, limit: 500 }],
      ["PrmHandle/get", { "#ids": { resultOf: "0", name: "PrmHandle/query", path: "/ids" } }],
    ]);
    return listOf(got ?? {})
      .map(this.toHandle)
      .filter((h): h is PrmHandle => h !== null);
  }

  /** `contactId` null unassigns; `ignored` hides it from the assignment list. */
  async setHandle(id: string, patch: { contactId?: string | null; ignored?: boolean }) {
    const remote: Json = { ...patch };
    if (patch.contactId) remote.contactId = this.ids.toRemote(patch.contactId);
    checkSet(await one(this.accountId, "PrmHandle/set", { update: { [id]: remote } }));
  }

  // Chats and signals

  /**
   * Messages, newest first unless `ascending`. Only inside a profile: chats are never part of the
   * mail search (§11.1).
   */
  async messages(
    filter: {
      contactId?: string;
      channelId?: string;
      conversationId?: string;
      before?: string;
      after?: string;
      text?: string;
    },
    limit = 50,
    ascending = false,
  ): Promise<PrmMessage[]> {
    const remote: Json = {};
    for (const [key, value] of Object.entries(filter)) if (value) remote[key] = value;
    if (filter.contactId) remote.contactId = this.ids.toRemote(filter.contactId);
    const [, got] = await prmCall(this.accountId, [
      ["PrmMessage/query", { filter: remote, sort: [{ property: "sentAt", isAscending: ascending }], limit }],
      ["PrmMessage/get", { "#ids": { resultOf: "0", name: "PrmMessage/query", path: "/ids" } }],
    ]);
    const list = listOf(got ?? {})
      .map(this.toMessage)
      .filter((m): m is PrmMessage => m !== null);
    return list.sort((a, b) => (ascending ? 1 : -1) * a.sentAt.localeCompare(b.sentAt));
  }

  async signals(contactId: string, limit = 200): Promise<PrmSignal[]> {
    const answer = await one(this.accountId, "PrmSignal/query", {
      filter: { contactId: this.ids.toRemote(contactId) },
      limit,
    });
    return listOf(answer)
      .filter((s) => typeof s.day === "string" && typeof s.channelId === "string")
      .map((s) => ({
        contactId,
        day: String(s.day).slice(0, 10),
        channelId: String(s.channelId),
        direction: s.direction === "out" ? ("out" as const) : ("in" as const),
        count: typeof s.count === "number" ? s.count : 1,
      }));
  }

  /** "Hab mich gemeldet": a `manual` signal for today (or a channel's). */
  async checkIn(contactIds: string[], channelId?: string | null, date?: string) {
    await one(this.accountId, "Prm/checkIn", {
      contactIds: contactIds.map(this.ids.toRemote),
      ...(channelId ? { channelId } : {}),
      ...(date ? { date } : {}),
    });
  }

  /** Android's call log (§7): only calls with a known number; the server keeps those it can match. */
  async callLog(calls: { number: string; direction: "in" | "out"; startedAt: string; durationSeconds: number }[]) {
    await one(this.accountId, "Prm/callLog", { calls });
  }

  /**
   * A chat export into a channel (`lines-v1`). Without `ownName` the server may answer with the
   * names it found (`imported: false`), one of which is the person's own.
   */
  async importChat(
    blobId: string,
    channelId: string,
    ownName?: string,
  ): Promise<{ imported: boolean; names: string[]; accepted: number }> {
    const answer = await one(this.accountId, "Prm/importChat", {
      blobId,
      channelId,
      format: "lines-v1",
      ...(ownName ? { ownName } : {}),
    });
    return {
      imported: answer.imported === true,
      names: strs(answer.names),
      accepted: typeof answer.accepted === "number" ? answer.accepted : 0,
    };
  }

  // Suggestions

  async suggestions(): Promise<PrmSuggestion[]> {
    const [, got] = await prmCall(this.accountId, [
      ["PrmSuggestion/query", { filter: { state: "open" }, limit: 200 }],
      ["PrmSuggestion/get", { "#ids": { resultOf: "0", name: "PrmSuggestion/query", path: "/ids" } }],
    ]);
    return listOf(got ?? {})
      .map(this.toSuggestion)
      .filter((s): s is PrmSuggestion => s !== null && s.state === "open");
  }

  async decide(id: string, state: "accepted" | "dismissed" | "never", accept?: SuggestionAccept) {
    const how: Json | undefined =
      accept && state === "accepted"
        ? {
            ...accept,
            ...("debtId" in accept ? { debtId: this.ids.toRemote(accept.debtId) } : {}),
            ...("contactId" in accept && accept.contactId ? { contactId: this.ids.toRemote(accept.contactId) } : {}),
          }
        : undefined;
    checkSet(
      await one(this.accountId, "PrmSuggestion/set", { update: { [id]: { state, ...(how ? { accept: how } : {}) } } }),
    );
  }

  // Capture

  /** Text (typed or a transcript) in, proposals out; nothing is stored (§9.2). */
  async capture(text: string, contactIds: string[]): Promise<CaptureProposal[]> {
    const answer = await one(this.accountId, "Prm/capture", {
      text,
      contactIds: contactIds.map(this.ids.toRemote),
    });
    const proposals: CaptureProposal[] = [];
    for (const raw of (Array.isArray(answer.proposals) ? answer.proposals : []).filter(isObject).slice(0, 30)) {
      if (!isObject(raw.entry)) continue;
      // An entry of a kind this app doesn't know (a newer server) is left out.
      const entry = entryInput(this.entryToApp(raw.entry));
      if (entry) proposals.push({ entry, reason: str(raw.reason, 300) });
    }
    return proposals;
  }

  // Photo libraries

  async photoSources(): Promise<PrmPhotoSource[]> {
    const answer = await one(this.accountId, "PrmPhotoSource/get", { ids: null });
    return listOf(answer)
      .filter((s) => typeof s.id === "string" && PHOTO_SOURCE_KINDS.includes(s.kind as PhotoSourceKind))
      .map((s) => ({
        id: String(s.id),
        kind: s.kind as PhotoSourceKind,
        name: str(s.name, 100) ?? "",
        baseUrl: str(s.baseUrl, 500) ?? "",
        status: str(s.status, 20),
        detail: str(s.detail, 300),
        syncedAt: str(s.syncedAt, 40),
      }));
  }

  /** Secrets are write-only: they go out, never come back. */
  async addPhotoSource(input: {
    kind: PhotoSourceKind;
    name: string;
    baseUrl: string;
    secret: string;
    username?: string;
  }) {
    checkSet(await one(this.accountId, "PrmPhotoSource/set", { create: { s: input } }));
  }

  async deletePhotoSource(id: string) {
    checkSet(await one(this.accountId, "PrmPhotoSource/set", { destroy: [id] }));
  }

  /** Whether the server reaches the library with these details; the answer's words, or null when fine. */
  async testPhotoSource(id: string): Promise<string | null> {
    const answer = await one(this.accountId, "PrmPhotoSource/test", { sourceId: id });
    return answer.ok === true ? null : (str(answer.error, 300) ?? "?");
  }

  async photoPeople(): Promise<PrmPhotoPerson[]> {
    const [, got] = await prmCall(this.accountId, [
      ["PrmPhotoPerson/query", { limit: 500 }],
      ["PrmPhotoPerson/get", { "#ids": { resultOf: "0", name: "PrmPhotoPerson/query", path: "/ids" } }],
    ]);
    return listOf(got ?? {})
      .filter((p) => typeof p.id === "string")
      .map((p) => ({
        id: String(p.id),
        sourceId: str(p.sourceId, 40) ?? "",
        name: str(p.name, 200) ?? "",
        contactId: this.ids.toAppOrNull(p.contactId),
        ignored: p.ignored === true,
        suggestedContactIds: strs(p.suggestedContactIds).map(this.ids.toApp),
      }));
  }

  async setPhotoPerson(id: string, patch: { contactId?: string | null; ignored?: boolean }) {
    const remote: Json = { ...patch };
    if (patch.contactId) remote.contactId = this.ids.toRemote(patch.contactId);
    checkSet(await one(this.accountId, "PrmPhotoPerson/set", { update: { [id]: remote } }));
  }
}

// Settings and presets (§11)

export const PRM_ENABLED = "prm.enabled";
export const PRM_START = "prm.start";

export type AiChoice = "off" | "local" | "claude";
export type PrmOptionKey =
  | "prm.afterMeeting"
  | "prm.chatImport"
  | "prm.callLog"
  | "prm.photos"
  | "prm.ai.notes"
  | "prm.ai.chats"
  | "prm.ai.mail"
  | "prm.payments"
  | "prm.rhythm"
  | "prm.cheatSheet";

type PresetIndex = 0 | 1 | 2;
/**
 * The "Kontakte" area: key and its value in `off`, `balanced`, `on`. Kept equal to the server's
 * table (uwumail-store prm/presets.rs); unset keys count as their `balanced` value there too.
 */
export const CONTACT_PRESETS: readonly (readonly [PrmOptionKey, readonly [unknown, unknown, unknown]])[] = [
  ["prm.afterMeeting", [false, true, true]],
  ["prm.chatImport", [false, true, true]],
  ["prm.callLog", [false, false, true]],
  ["prm.photos", [false, false, true]],
  ["prm.ai.notes", ["off", "claude", "claude"]],
  ["prm.ai.chats", ["off", "local", "claude"]],
  ["prm.ai.mail", ["off", "local", "local"]],
  ["prm.payments", [false, true, true]],
  ["prm.rhythm", ["off", "weekly", "weekly"]],
  ["prm.cheatSheet", [false, true, true]],
];

const PRESETS = ["off", "balanced", "on"] as const;
export type AreaPreset = (typeof PRESETS)[number];

/** A setting's value, its balanced default when unset. */
export function optionValue(values: Json, key: PrmOptionKey): unknown {
  const row = CONTACT_PRESETS.find(([name]) => name === key)!;
  return key in values ? values[key] : row[1][1];
}

/** The preset these settings match, or `custom`. */
export function currentPreset(values: Json): AreaPreset | "custom" {
  const index = PRESETS.findIndex((_, i) =>
    CONTACT_PRESETS.every(([key, presets]) => optionValue(values, key) === presets[i as PresetIndex]),
  );
  return index < 0 ? "custom" : PRESETS[index]!;
}

/** What choosing a preset writes, in one call. */
export function presetWrites(preset: AreaPreset): Json {
  const index = PRESETS.indexOf(preset);
  return Object.fromEntries(CONTACT_PRESETS.map(([key, presets]) => [key, presets[index]]));
}

/** Whether PRM is on: from the switch where the server has PRM 2, always on for PRM 1 servers. */
export function prmEnabled(values: Json, channels: boolean): boolean {
  return channels ? values[PRM_ENABLED] === true : true;
}
