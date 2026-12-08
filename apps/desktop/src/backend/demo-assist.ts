// A made-up AI assistant for the demo: no model anywhere, only answers that look like one wrote
// them, streamed in small pieces like the server does. Everything starts over with every reload.

import { assistKind } from "@/lib/assistKinds";
import { AssistError } from "./backend";
import {
  ASSIST_FEATURES,
  type AssistAnswer,
  type AssistComposeRequest,
  type AssistComposeResult,
  type AssistCost,
  type AssistEffective,
  type AssistEstimate,
  type AssistEstimateCost,
  type AssistEstimateMethod,
  type AssistEvent,
  type AssistEventsResult,
  type AssistFeature,
  type AssistLabel,
  NOT_FOR_AI_KEYWORD,
  type AssistLabelInput,
  type AssistLabelPatch,
  type AssistLabelLogEntry,
  type AssistLabelSuggestion,
  LABEL_BASES,
  type LabelBase,
  type LabelOverlap,
  type AssistModels,
  type AssistOptions,
  type AssistPrice,
  type AssistProvider,
  type AssistProviderInput,
  type AssistSettings,
  type AssistSettingsPatch,
  type AssistSpamBand,
  type AssistSpamCheck,
  type AssistSpamEvidence,
  type AssistStreamHandlers,
  type AssistSummarizeRequest,
  type AssistSummary,
  type AssistUsage,
  type AssistVerdict,
  type ChatgptLogin,
  type ChatgptPoll,
  type Message,
} from "./types";

type Lang = "de" | "en";

const MINUTE = 60_000;
const DAY = 24 * 60 * MINUTE;

/** Milliseconds between two pieces of a streamed answer. */
export const DEMO_STREAM_STEP = 35;

const OPTIONS: AssistOptions = {
  features: { compose: true, summarize: true, spamCheck: true, extractEvents: true, autoLabels: true },
  mayAddProviders: true,
  mayUsePrivateAddresses: true,
  maxProviders: 5,
  maxLabels: 30,
  maxLabelConditions: 10,
  baseLabels: [...LABEL_BASES],
  maxInstructionChars: 2000,
  maxTextChars: 20000,
  foreignMail: true,
  foreignServers: [],
};

const SERVER_PROVIDER: AssistProvider = {
  id: "q1",
  name: "Mistral (Server)",
  kind: "mistral",
  scope: "server",
  baseUrl: null,
  hasKey: true,
  keyHint: null,
  model: "mistral-medium-latest",
  fastModel: "mistral-small-latest",
  features: [...ASSIST_FEATURES],
  quota: { requestsPerDay: 200, tokensPerDay: 400_000 },
  experimental: false,
  connected: true,
  inputPricePerMillion: null,
  outputPricePerMillion: null,
  price: null,
};

/** The made-up local model "this device" starts with in the demo. */
const DEVICE_PROVIDER: AssistProvider = {
  id: "d1",
  name: "Ollama",
  kind: "ollama",
  scope: "personal",
  baseUrl: "http://localhost:11434",
  hasKey: false,
  keyHint: null,
  model: "llama3.1:8b",
  fastModel: "llama3.2:3b",
  features: [...ASSIST_FEATURES],
  quota: null,
  experimental: false,
  connected: true,
  inputPricePerMillion: null,
  outputPricePerMillion: null,
  price: null,
};

/** Made-up but realistic prices, USD per million tokens (input, output). */
const DEMO_PRICES: Record<string, [number, number]> = {
  "mistral-medium-latest": [0.4, 2],
  "mistral-small-latest": [0.1, 0.3],
  "mistral-large-latest": [2, 6],
  "gpt-5": [1.25, 10],
  "gpt-5-mini": [0.25, 2],
  "gpt-5-nano": [0.05, 0.4],
  "claude-haiku-4-5": [1, 5],
  "claude-sonnet-4-5": [3, 15],
  "gemini-2.5-flash": [0.3, 2.5],
  "gemini-2.5-flash-lite": [0.1, 0.4],
  "gemini-2.5-pro": [1.25, 10],
};

/** What a US dollar is worth, as the ECB's reference rates might say. */
const DEMO_RATES: Record<string, number> = { USD: 1, EUR: 0.86, JPY: 148, CNY: 7.1 };

/** A sum of costs in `currency`, from what each cost in USD; what has no cost adds nothing. */
function addCost(
  sum: AssistCost | null | undefined,
  usd: number | null | undefined,
  currency: string,
): AssistCost | null {
  const rate = DEMO_RATES[currency];
  if (usd === null || usd === undefined || rate === undefined) return sum ?? null;
  const total = (sum?.usd ?? 0) + usd;
  return { amount: total * rate, currency, usd: total };
}

/** Largest price a person may set by hand, per million tokens. */
const MAX_PRICE = 10_000;

function checkPrice(value: number | null | undefined, property: string) {
  if (value === undefined || value === null) return;
  if (!Number.isFinite(value) || value < 0 || value > MAX_PRICE) {
    throw new AssistError("invalidProperties", "A price of 0 to 10,000 USD per million tokens.", {
      properties: [property],
    });
  }
}

/** Whether an address is on this computer or in the local network, where models cost nothing. */
function isLocal(baseUrl: string | null): boolean {
  try {
    const host = new URL(baseUrl ?? "").hostname.replace(/^\[|\]$/g, "");
    return (
      host === "localhost" ||
      host === "::1" ||
      /^(127\.|10\.|192\.168\.|172\.(1[6-9]|2\d|3[01])\.)/.test(host) ||
      /\.(localhost|local|lan)$/.test(host)
    );
  } catch {
    return false;
  }
}

const DEMO_MODELS: Record<string, string[]> = {
  openai: ["gpt-5", "gpt-5-mini", "gpt-5-nano"],
  anthropic: ["claude-haiku-4-5", "claude-opus-5", "claude-sonnet-4-5"],
  gemini: ["gemini-2.5-flash", "gemini-2.5-flash-lite", "gemini-2.5-pro"],
  mistral: ["mistral-large-latest", "mistral-medium-latest", "mistral-small-latest"],
  openrouter: ["google/gemini-2.5-flash-lite", "mistralai/mistral-small-3.2-24b-instruct", "openai/gpt-5-mini"],
  ollama: ["gemma3:4b", "llama3.1:8b", "llama3.2:3b", "qwen3:8b"],
  openaiCompatible: ["local-model"],
  chatgpt: ["gpt-5", "gpt-5.1", "gpt-5.1-codex", "gpt-5.1-codex-mini"],
};

/** A lower-case ASCII keyword from a label's name, the way the server makes one. */
export function demoKeyword(name: string, taken: string[]): string {
  const base = name
    .toLowerCase()
    .replaceAll("ä", "ae")
    .replaceAll("ö", "oe")
    .replaceAll("ü", "ue")
    .replaceAll("ß", "ss")
    .normalize("NFKD")
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/-{2,}/g, "-")
    .replace(/^-|-$/g, "")
    .replace(/-und-|-and-/g, "-");
  const wanted = base || `label-${taken.length + 1}`;
  let keyword = wanted;
  for (let n = 2; taken.includes(keyword); n += 1) keyword = `${wanted}-${n}`;
  return keyword;
}

/** A new label with the server's defaults. */
function newLabel(id: string, input: AssistLabelInput, others: readonly AssistLabel[]): AssistLabel {
  return {
    id,
    name: input.name.trim(),
    description: input.description.trim(),
    color: input.color,
    keyword: demoKeyword(
      input.name.trim(),
      others.map((entry) => entry.keyword),
    ),
    base: null,
    auto: input.auto ?? true,
    rules: input.rules?.conditions.length ? input.rules : null,
    detector: input.detector ?? null,
    learnSenders: input.learnSenders ?? true,
    classifier: input.classifier ?? true,
    totalEmails: 0,
    unreadEmails: 0,
    examples: 0,
    previousDescription: null,
  };
}

function aborted(): DOMException {
  return new DOMException("Aborted", "AbortError");
}

/** Hands `text` to `onDelta` a few words at a time, like a model writing. */
async function streamText(text: string, handlers: AssistStreamHandlers | undefined): Promise<void> {
  const pieces = text.match(/\S+\s*|\s+/g) ?? [];
  for (let index = 0; index < pieces.length; index += 2) {
    if (handlers?.signal?.aborted) throw aborted();
    await new Promise((resolve) => setTimeout(resolve, DEMO_STREAM_STEP));
    if (handlers?.signal?.aborted) throw aborted();
    handlers?.onDelta?.(pieces.slice(index, index + 2).join(""));
  }
}

async function thinking(ms: number, signal?: AbortSignal): Promise<void> {
  await new Promise((resolve) => setTimeout(resolve, ms));
  if (signal?.aborted) throw aborted();
}

const tokens = (text: string) => Math.max(1, Math.round(text.length / 4));

const WEEKDAYS: Record<string, number> = {
  sonntag: 0,
  montag: 1,
  dienstag: 2,
  mittwoch: 3,
  donnerstag: 4,
  freitag: 5,
  samstag: 6,
  sunday: 0,
  monday: 1,
  tuesday: 2,
  wednesday: 3,
  thursday: 4,
  friday: 5,
  saturday: 6,
};

const pad = (value: number) => String(value).padStart(2, "0");

function localDate(date: Date): string {
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`;
}

function sentences(text: string): string[] {
  return text
    .replace(/\s+/g, " ")
    .split(/(?<=[.!?])\s+/)
    .map((sentence) => sentence.trim())
    .filter((sentence) => sentence.length > 0);
}

function plainSubject(subject: string): string {
  return subject.replace(/^((re|aw|fwd|wg):\s*)+/i, "").trim();
}

export class DemoAssist {
  private providers: AssistProvider[];
  private settings: Omit<AssistSettings, "effective"> = {
    default: null,
    features: Object.fromEntries(ASSIST_FEATURES.map((feature) => [feature, null])) as AssistSettings["features"],
    autoLabels: true,
    nonAiLabels: true,
    serverAssist: null,
  };
  private labels: AssistLabel[];
  private log: AssistLabelLogEntry[] = [];
  private usage: AssistUsage["days"] = [];
  private nextId = 1;
  private polls = new Map<string, number>();

  constructor(
    private readonly lang: Lang,
    /** The demo's mail, as it is now. */
    private readonly messages: () => Message[],
    private readonly changed: (mail: boolean) => void,
    /** The providers set up on this device, not a UwUMail server's assistant. */
    private readonly device = false,
    /** Mail of the app's other mailboxes this server's assistant may read (their `foreignMail`). */
    private readonly foreign: () => Message[] = () => [],
  ) {
    this.providers = [structuredClone(device ? DEVICE_PROVIDER : SERVER_PROVIDER)];
    // Every scope starts with the eight base labels, the server's and this device's alike.
    this.labels = [];
    for (const base of LABEL_BASES) {
      const examples = ["invoice", "newsletter", "shipping"].includes(base) ? 4 : 0;
      this.labels.push({ ...this.baseLabel(base), examples });
    }
    // The newsletters were the person's own label before the base label took it over, with their own words.
    this.byBase("newsletter")!.previousDescription =
      lang === "de"
        ? "Newsletter und Rundmails von Vereinen, die ich abonniert habe"
        : "Newsletters and circulars from clubs I signed up for";
    // A UwUMail server also has "Not for AI": fixed, and only ever set by hand.
    if (!device) this.labels.push(this.notForAiLabel());
    this.seedLabels();
    this.seedUsage();
  }

  /** The server's "Not for AI" label (`$notforai`). */
  private notForAiLabel(): AssistLabel {
    const de = this.lang === "de";
    return {
      ...newLabel(
        `g${this.nextId++}`,
        {
          name: de ? "Nicht für KI" : "Not for AI",
          description: de
            ? "KI-Assistenten sehen diese Mails und ihre Unterhaltung nicht."
            : "AI assistants don't see these mails or their conversation.",
          color: "#6b7280",
          auto: false,
        },
        this.labels,
      ),
      keyword: NOT_FOR_AI_KEYWORD,
      notForAI: true,
    };
  }

  /** A few weeks of made-up use, so the settings have something to show. */
  private seedUsage() {
    const features: AssistFeature[] = ["summarize", "autoLabels", "compose", "spamCheck"];
    for (let back = 1; back < 30; back += 1) {
      // Quiet on some days, busier on others; always the same.
      const requests = (back * 7) % 11;
      if (requests === 0) continue;
      const feature = features[back % features.length]!;
      this.usage.push({
        day: new Date(Date.now() - back * DAY).toISOString().slice(0, 10),
        providerId: this.providers[0]!.id,
        providerName: this.providers[0]!.name,
        feature,
        requests,
        inputTokens: requests * 1450,
        outputTokens: requests * (feature === "compose" ? 260 : 90),
        reasoningTokens: 0,
        cost: null,
      });
      const row = this.usage[this.usage.length - 1]!;
      const provider = this.providers[0]!;
      const model = feature === "compose" ? provider.model : provider.fastModel;
      row.cost = this.costOf(provider.id, model, row.inputTokens, row.outputTokens, "USD");
    }
  }

  /** A base label as the server makes it, in the demo's language. */
  private baseLabel(base: LabelBase): AssistLabel {
    const text = DEMO_BASE_LABELS[base];
    const name = this.lang === "de" ? text.de : text.en;
    return {
      ...newLabel(
        `g${this.nextId++}`,
        {
          name,
          description: this.lang === "de" ? text.deDescription : text.enDescription,
          color: text.color,
        },
        this.labels,
      ),
      base,
    };
  }

  private byBase(base: LabelBase): AssistLabel | undefined {
    return this.labels.find((label) => label.base === base);
  }

  /** The labels "the model" put on the sample mail before the demo started. */
  private seedLabels() {
    const de = this.lang === "de";
    const newsletter = this.byBase("newsletter");
    const orders = this.byBase("shipping");
    for (const message of this.messages()) {
      const subject = message.subject.toLowerCase();
      if (/newsletter|aktion|deal|herbstkarte|autumn menu/.test(subject)) {
        this.label(message, newsletter!, "Looks like a newsletter: it has List-Unsubscribe and List-Id", {
          source: "detector",
          code: "newsletter",
          params: { header: "List-Id" },
        });
      } else if (/bestellung|your order/.test(subject)) {
        this.label(
          message,
          orders!,
          de
            ? "Die Mail meldet den Versand einer Bestellung mit Sendungsverfolgung."
            : "The mail says an order has shipped and links to its tracking.",
        );
      }
    }
  }

  private label(
    message: Message,
    label: AssistLabel,
    reason: string,
    how: Pick<AssistLabelLogEntry, "source" | "code" | "params"> = { source: "ai", code: "ai", params: {} },
  ) {
    const who = how.source === "ai" ? this.effective("autoLabels") : null;
    message.keywords = [...new Set([...(message.keywords ?? []), label.keyword])].sort();
    this.log.unshift({
      id: `l${this.nextId++}`,
      emailId: message.id,
      labelId: label.id,
      name: label.name,
      keyword: label.keyword,
      ...how,
      reason,
      createdAt: new Date(new Date(message.date).getTime() + 2 * MINUTE).toISOString(),
      undone: false,
      providerName: how.source === "ai" ? (who?.providerName ?? this.providers[0]!.name) : null,
      model: how.source === "ai" ? (who?.model ?? this.providers[0]!.fastModel) : null,
    });
  }

  options(): AssistOptions {
    return this.device
      ? { ...structuredClone(OPTIONS), maxProviders: 10, foreignMail: false }
      : structuredClone(OPTIONS);
  }

  /** Per feature whether some provider may do it now; null when none can. */
  features(): AssistOptions["features"] | null {
    const features = Object.fromEntries(
      ASSIST_FEATURES.map((feature) => [feature, OPTIONS.features[feature] && this.effective(feature) !== null]),
    ) as AssistOptions["features"];
    return Object.values(features).some(Boolean) ? features : null;
  }

  listProviders(): AssistProvider[] {
    return this.providers.map((provider) => this.shown(provider));
  }

  /** A provider as the person sees it: own ones with the price of their default model. */
  private shown(provider: AssistProvider): AssistProvider {
    const copy = structuredClone(provider);
    if (provider.scope === "personal") copy.price = this.priceOf(provider, provider.model);
    return copy;
  }

  /** What a model of a provider costs: set by hand, free locally, or known. */
  private priceOf(provider: AssistProvider, model: string | null): AssistPrice | null {
    const manual = provider.inputPricePerMillion !== null || provider.outputPricePerMillion !== null;
    if (manual) {
      return {
        inputPerMillion: provider.inputPricePerMillion ?? 0,
        outputPerMillion: provider.outputPricePerMillion ?? 0,
        source: "manual",
      };
    }
    if (provider.kind === "ollama" || (provider.kind === "openaiCompatible" && isLocal(provider.baseUrl))) {
      return { inputPerMillion: 0, outputPerMillion: 0, source: "free" };
    }
    const known = model ? DEMO_PRICES[model] : undefined;
    return known ? { inputPerMillion: known[0], outputPerMillion: known[1], source: "auto" } : null;
  }

  /** What tokens cost with a provider's model, in `currency`; null where the price is unknown. */
  private costOf(
    providerId: string,
    model: string | null,
    inputTokens: number,
    outputTokens: number,
    currency: string,
  ): AssistCost | null {
    const provider = this.providers.find((entry) => entry.id === providerId);
    const rate = DEMO_RATES[currency];
    if (!provider || rate === undefined) return null;
    const price = this.priceOf(provider, model);
    if (!price) return null;
    const usd = (inputTokens * price.inputPerMillion + outputTokens * price.outputPerMillion) / 1_000_000;
    return { amount: usd * rate, currency, usd };
  }

  private provider(id: string): AssistProvider {
    const found = this.providers.find((provider) => provider.id === id);
    if (!found) throw new AssistError("notFound", "No such provider.");
    return found;
  }

  private own(id: string): AssistProvider {
    const found = this.provider(id);
    if (found.scope !== "personal") throw new AssistError("forbidden", "Server providers are the admin's.");
    return found;
  }

  private checkBaseUrl(kind: AssistProvider["kind"], baseUrl: string | null | undefined) {
    if (!assistKind(kind).baseUrl) return;
    if (!baseUrl || !/^https?:\/\/[^\s/@]+/i.test(baseUrl)) {
      throw new AssistError("invalidProperties", "The address must start with http:// or https://.", {
        properties: ["baseUrl"],
      });
    }
  }

  createProvider(input: AssistProviderInput): AssistProvider {
    const name = input.name?.trim() ?? "";
    if (!name || name.length > 60) {
      throw new AssistError("invalidProperties", "A name of 1 to 60 characters.", { properties: ["name"] });
    }
    const kind = input.kind ?? "openaiCompatible";
    this.checkBaseUrl(kind, input.baseUrl);
    if (this.providers.filter((provider) => provider.scope === "personal").length >= OPTIONS.maxProviders) {
      throw new AssistError("overQuota", "No more providers of your own.");
    }
    checkPrice(input.inputPricePerMillion, "inputPricePerMillion");
    checkPrice(input.outputPricePerMillion, "outputPricePerMillion");
    const key = input.apiKey?.trim() ?? "";
    const provider: AssistProvider = {
      id: `q${100 + this.nextId++}`,
      name,
      kind,
      scope: "personal",
      baseUrl: assistKind(kind).baseUrl ? (input.baseUrl?.trim() ?? null) : null,
      hasKey: key !== "",
      keyHint: key ? `…${key.slice(-4)}` : null,
      model: input.model?.trim() || null,
      fastModel: input.fastModel?.trim() || null,
      features: [...ASSIST_FEATURES],
      quota: null,
      experimental: kind === "chatgpt",
      connected: kind === "chatgpt" ? false : key !== "" || assistKind(kind).key !== "required",
      inputPricePerMillion: input.inputPricePerMillion ?? null,
      outputPricePerMillion: input.outputPricePerMillion ?? null,
      price: null,
    };
    this.providers.push(provider);
    this.changed(false);
    return this.shown(provider);
  }

  updateProvider(id: string, patch: AssistProviderInput) {
    const provider = this.own(id);
    if (patch.name !== undefined) {
      const name = patch.name.trim();
      if (!name || name.length > 60) {
        throw new AssistError("invalidProperties", "A name of 1 to 60 characters.", { properties: ["name"] });
      }
      provider.name = name;
    }
    if (patch.baseUrl !== undefined) {
      this.checkBaseUrl(provider.kind, patch.baseUrl);
      provider.baseUrl = patch.baseUrl?.trim() || null;
    }
    if (patch.apiKey !== undefined) {
      const key = patch.apiKey.trim();
      provider.hasKey = key !== "";
      provider.keyHint = key ? `…${key.slice(-4)}` : null;
      if (provider.kind !== "chatgpt") provider.connected = key !== "" || assistKind(provider.kind).key !== "required";
    }
    if (patch.model !== undefined) provider.model = patch.model?.trim() || null;
    if (patch.fastModel !== undefined) provider.fastModel = patch.fastModel?.trim() || null;
    checkPrice(patch.inputPricePerMillion, "inputPricePerMillion");
    checkPrice(patch.outputPricePerMillion, "outputPricePerMillion");
    if (patch.inputPricePerMillion !== undefined) provider.inputPricePerMillion = patch.inputPricePerMillion;
    if (patch.outputPricePerMillion !== undefined) provider.outputPricePerMillion = patch.outputPricePerMillion;
    this.changed(false);
  }

  deleteProvider(id: string) {
    this.own(id);
    this.providers = this.providers.filter((provider) => provider.id !== id);
    if (this.settings.default?.providerId === id) this.settings.default = null;
    for (const feature of ASSIST_FEATURES) {
      if (this.settings.features[feature]?.providerId === id) this.settings.features[feature] = null;
    }
    this.changed(false);
  }

  models(providerId: string): AssistModels {
    const provider = this.provider(providerId);
    if (provider.scope === "personal" && !provider.connected) {
      throw new AssistError("providerFailed", "The provider refused the key (401).");
    }
    const kind = assistKind(provider.kind);
    return {
      models: (DEMO_MODELS[provider.kind] ?? []).map((id) => ({ id, name: id })),
      model: provider.model ?? (kind.model || null),
      fastModel: provider.fastModel ?? (kind.fastModel || null),
    };
  }

  chatgptLogin(providerId: string): ChatgptLogin {
    const provider = this.own(providerId);
    if (provider.kind !== "chatgpt") throw new AssistError("invalidArguments", "Not a ChatGPT provider.");
    this.polls.set(providerId, 0);
    return {
      userCode: "UWU4-DEMO",
      verificationUri: "https://auth.example.com/device",
      interval: 2,
      expiresAt: new Date(Date.now() + 15 * MINUTE).toISOString(),
    };
  }

  chatgptPoll(providerId: string): ChatgptPoll {
    const provider = this.own(providerId);
    const count = (this.polls.get(providerId) ?? 0) + 1;
    this.polls.set(providerId, count);
    // The demo "signs in" on the third look.
    if (count < 3) return { status: "pending", description: null };
    provider.connected = true;
    this.polls.delete(providerId);
    this.changed(false);
    return { status: "connected", description: null };
  }

  private allowed(feature: AssistFeature): AssistProvider[] {
    return this.providers.filter((provider) => provider.features.includes(feature) && provider.connected);
  }

  private effective(feature: AssistFeature): AssistEffective | null {
    const allowed = this.allowed(feature);
    const pick = [this.settings.features[feature], this.settings.default]
      .filter((choice) => choice !== null)
      .map((choice) => ({ choice, provider: allowed.find((provider) => provider.id === choice.providerId) }))
      .find((entry) => entry.provider);
    const provider =
      pick?.provider ??
      allowed.find((entry) => entry.scope === "server") ??
      allowed.find((entry) => entry.scope === "personal");
    if (!provider) return null;
    const model =
      pick?.choice.model ?? (feature === "compose" ? provider.model : (provider.fastModel ?? provider.model));
    return { providerId: provider.id, providerName: provider.name, model, scope: provider.scope };
  }

  getSettings(): AssistSettings {
    return {
      ...structuredClone(this.settings),
      effective: Object.fromEntries(
        ASSIST_FEATURES.map((feature) => [feature, this.effective(feature)]),
      ) as AssistSettings["effective"],
    };
  }

  updateSettings(patch: AssistSettingsPatch) {
    const check = (choice: { providerId: string } | null | undefined, feature?: AssistFeature) => {
      if (!choice) return;
      const provider = this.providers.find((entry) => entry.id === choice.providerId);
      if (!provider || (feature && !provider.features.includes(feature))) {
        throw new AssistError("invalidProperties", "That provider can't be used for it.", {
          properties: [feature ? `features/${feature}` : "default"],
        });
      }
    };
    check(patch.default);
    for (const [feature, choice] of Object.entries(patch.features ?? {})) check(choice, feature as AssistFeature);
    if (patch.default !== undefined) this.settings.default = patch.default;
    for (const [feature, choice] of Object.entries(patch.features ?? {})) {
      if (choice !== undefined) this.settings.features[feature as AssistFeature] = choice;
    }
    if (patch.autoLabels !== undefined) this.settings.autoLabels = patch.autoLabels;
    if (patch.nonAiLabels !== undefined) this.settings.nonAiLabels = patch.nonAiLabels;
    if (patch.serverAssist !== undefined) {
      if (!this.device)
        throw new AssistError("invalidProperties", "Only this device has that.", { properties: ["serverAssist"] });
      this.settings.serverAssist = patch.serverAssist;
    }
    this.changed(false);
  }

  /** Who "answers" a feature, and the note of what it used. */
  /** Who answered, counted as a request of `feature`; also for the device's mail when this is its server. */
  answer(feature: AssistFeature, input: string, output: string): AssistAnswer {
    const effective = this.effective(feature);
    if (!effective) throw new AssistError("assistUnavailable", "No provider may do that.");
    const usage = { inputTokens: tokens(input) + 350, outputTokens: tokens(output) };
    this.usage.push({
      day: new Date().toISOString().slice(0, 10),
      providerId: effective.providerId,
      providerName: effective.providerName,
      feature,
      requests: 1,
      inputTokens: usage.inputTokens,
      outputTokens: usage.outputTokens,
      reasoningTokens: 0,
      // Kept in USD as it was at the time, like the server does.
      cost: this.costOf(effective.providerId, effective.model, usage.inputTokens, usage.outputTokens, "USD"),
    });
    return {
      providerId: effective.providerId,
      providerName: effective.providerName,
      model: effective.model,
      usage,
    };
  }

  /** What answers may read: the own mail, and other mailboxes' mail they send along. */
  private readable(): Message[] {
    return [...this.messages(), ...this.foreign()];
  }

  private message(emailId: string): Message {
    const found = this.readable().find((message) => message.id === emailId);
    if (!found) throw new AssistError("notFound", "That mail is gone.");
    return found;
  }

  private text(message: Message): string {
    return (message.bodyText ?? message.snippet).trim();
  }

  async compose(request: AssistComposeRequest, handlers?: AssistStreamHandlers): Promise<AssistComposeResult> {
    if (!this.effective("compose")) throw new AssistError("assistUnavailable", "No provider may write.");
    if ((request.mode === "write" || request.mode === "adjust") && !request.instruction?.trim()) {
      throw new AssistError("invalidArguments", "An instruction is needed.");
    }
    if (request.mode !== "write" && !request.text?.trim()) {
      throw new AssistError("invalidArguments", "There is no text to rewrite.");
    }
    await thinking(450, handlers?.signal);
    const subject = request.mode === "write" && request.wantSubject ? this.proposedSubject(request) : null;
    if (subject) handlers?.onSubject?.(subject);
    const text = this.composed(request);
    await streamText(text, handlers);
    return {
      ...this.answer("compose", `${request.instruction ?? ""}${request.text ?? ""}`, text),
      text,
      subject,
    };
  }

  private proposedSubject(request: AssistComposeRequest): string {
    const instruction = (request.instruction ?? "").trim().replace(/[.!?]+$/, "");
    const short = instruction.length > 48 ? `${instruction.slice(0, 45).trimEnd()}…` : instruction;
    return short.charAt(0).toUpperCase() + short.slice(1);
  }

  private composed(request: AssistComposeRequest): string {
    const de = this.lang === "de" || request.language === "de";
    const text = (request.text ?? "").trim();
    const replyTo = request.replyToEmailId
      ? this.readable().find((message) => message.id === request.replyToEmailId)
      : undefined;
    const name = replyTo?.from.name?.split(/\s+/)[0];
    const hello = name ? (de ? `Hallo ${name},` : `Hi ${name},`) : de ? "Hallo," : "Hi,";
    switch (request.mode) {
      case "write": {
        const wish = (request.instruction ?? "").trim().replace(/[.!]+$/, "");
        return de
          ? `${hello}\n\n${replyTo ? "danke für deine Nachricht! " : ""}Kurz zu deinem Anliegen: ${wish}.\n\nSag gern Bescheid, wenn noch etwas offen ist.\n\nLiebe Grüße`
          : `${hello}\n\n${replyTo ? "thanks for your message! " : ""}A quick note on this: ${wish}.\n\nJust let me know if anything is still open.\n\nBest`;
      }
      case "adjust":
        return de
          ? `${text}\n\n(Angepasst: ${request.instruction?.trim()})`
          : `${text}\n\n(Adjusted: ${request.instruction?.trim()})`;
      case "rewrite":
        return this.rewritten(text, request, de);
    }
  }

  private rewritten(text: string, request: AssistComposeRequest, de: boolean): string {
    const body = text.replace(/^(hallo|hi|hey|liebe[rs]?|dear)\b[^\n]*\n+/i, "").trim();
    switch (request.preset) {
      case "formal":
        return de
          ? `Sehr geehrte Damen und Herren,\n\n${body}\n\nMit freundlichen Grüßen`
          : `Dear Sir or Madam,\n\n${body}\n\nKind regards`;
      case "casual":
        return de ? `Hey,\n\n${body}\n\nLG` : `Hey,\n\n${body}\n\nCheers`;
      case "shorter": {
        const kept = sentences(body);
        return kept.slice(0, Math.max(1, Math.ceil(kept.length / 2))).join(" ");
      }
      case "friendlier":
        return de
          ? `Hallo,\n\n${body}\n\nVielen Dank dir schon mal – ich freu mich auf deine Antwort! 😊`
          : `Hi,\n\n${body}\n\nThanks so much in advance – looking forward to hearing from you! 😊`;
      case "clearer":
        return sentences(body)
          .map((sentence) => `- ${sentence}`)
          .join("\n");
      case "proofread":
        return text
          .replace(/[ \t]{2,}/g, " ")
          .replace(/\s+([,.!?])/g, "$1")
          .replace(/(^|[.!?]\s+)([a-zäöü])/g, (_, before: string, letter: string) => before + letter.toUpperCase())
          .replace(/\bi\b/g, "I");
      case "translate":
        return de
          ? `[Demo-Übersetzung ins ${request.targetLanguage ?? "Englische"}]\n\n${text}`
          : `[Demo translation into ${request.targetLanguage ?? "German"}]\n\n${text}`;
      default:
        return text;
    }
  }

  async summarize(request: AssistSummarizeRequest, handlers?: AssistStreamHandlers): Promise<AssistSummary> {
    if (!this.effective("summarize")) throw new AssistError("assistUnavailable", "No provider may summarize.");
    const de = this.lang === "de";
    let summary: string;
    if (request.threadId) {
      const thread = this.readable()
        .filter((message) => message.threadId === request.threadId)
        .sort((a, b) => a.date.localeCompare(b.date))
        .slice(-20);
      if (thread.length === 0) throw new AssistError("notFound", "That conversation is gone.");
      const people = [...new Set(thread.map((message) => message.from.name ?? message.from.email))];
      const lead = de
        ? `${thread.length} Nachrichten zwischen ${people.join(" und ")} zu „${plainSubject(thread[0]!.subject)}“.`
        : `${thread.length} messages between ${people.join(" and ")} about "${plainSubject(thread[0]!.subject)}".`;
      const points = thread
        .slice(-5)
        .map((message) => `- ${message.from.name ?? message.from.email}: ${sentences(this.text(message))[0] ?? ""}`);
      summary = [lead, ...points].join("\n");
    } else {
      const message = this.message(request.emailId ?? "");
      const all = sentences(this.text(message));
      const lead = de
        ? `${message.from.name ?? message.from.email} schreibt zu „${plainSubject(message.subject)}“.`
        : `${message.from.name ?? message.from.email} writes about "${plainSubject(message.subject)}".`;
      const points = all
        .filter((sentence) => /\d|\?|bitte|please|bis |by /i.test(sentence))
        .concat(all)
        .filter((sentence, index, list) => list.indexOf(sentence) === index)
        .slice(0, 3)
        .map((sentence) => `- ${sentence}`);
      summary = [lead, ...points].join("\n");
    }
    await thinking(500, handlers?.signal);
    await streamText(summary, handlers);
    return {
      ...this.answer("summarize", summary.repeat(3), summary),
      emailId: request.emailId ?? null,
      threadId: request.threadId ?? null,
      summary,
    };
  }

  async spamCheck(emailId: string): Promise<AssistSpamCheck> {
    if (!this.effective("spamCheck")) throw new AssistError("assistUnavailable", "No provider may check mail.");
    const message = this.message(emailId);
    const de = this.lang === "de";
    const address = message.from.email.toLowerCase();
    const domain = address.split("@")[1] ?? "";
    const earlier = this.readable().filter(
      (other) => other.id !== message.id && other.from.email.toLowerCase() === address && other.date < message.date,
    );
    const writtenTo = this.readable().filter(
      (other) => other.folderId.endsWith(":sent") && other.to.some((person) => person.email.toLowerCase() === address),
    ).length;
    const risky = message.attachments.some((attachment) => /\.(exe|scr|js|bat|cmd)$/i.test(attachment.filename));
    const pushy = /24 (stunden|hours)|sofort|immediately|konto gesperrt|verify/i.test(this.text(message));
    const newsletter = (message.keywords ?? []).some((keyword) => keyword.startsWith("newsletter"));
    // A sale mail from a shop that wrote before: the model's "spam" the server lowers.
    const advert = !risky && !pushy && earlier.length > 0 && /\d\s?%/.test(message.subject);
    const said: AssistVerdict = risky ? "phishing" : advert ? "spam" : pushy ? "suspicious" : "legitimate";
    const reasons = risky
      ? de
        ? [
            "Der Anhang heißt wie eine PDF, ist aber ein ausführbares Programm (.exe).",
            "Die Mail setzt mit einer Frist von 24 Stunden unter Druck.",
            "Der Absender hat noch nie zuvor geschrieben und nennt keinen Namen.",
          ]
        : [
            "The attachment is named like a PDF but is an executable program (.exe).",
            "The mail pressures you with a 24-hour deadline.",
            "The sender never wrote before and gives no name.",
          ]
      : pushy
        ? de
          ? ["Die Mail drängt zu schnellem Handeln.", "Der Absender ist unbekannt."]
          : ["The mail pushes for quick action.", "The sender is unknown."]
        : advert
          ? de
            ? ["Reine Werbung mit Rabatten.", "Lockt mit zeitlich begrenzten Angeboten."]
            : ["Pure advertising with discounts.", "Lures with limited-time offers."]
          : de
            ? [
                earlier.length > 0 ? "Der Absender hat schon öfter geschrieben." : "Der Inhalt passt zum Absender.",
                newsletter
                  ? "Ein üblicher Newsletter mit Abmeldelink."
                  : "Keine Aufforderung zu Zahlungen oder Logins.",
              ]
            : [
                earlier.length > 0 ? "The sender has written before." : "The content fits the sender.",
                newsletter ? "An ordinary newsletter with an unsubscribe link." : "No request for payments or logins.",
              ];
    // What the server weighed first, like `facts` of the real one: the band the verdict must stay in.
    const evidence: AssistSpamEvidence[] = risky
      ? [
          { code: "DMARC_FAIL", tone: "bad", weight: 2, detail: domain, phishing: false },
          { code: "FIRST_MAIL", tone: "bad", weight: 0.5, detail: null, phishing: false },
          { code: "HTML_ATTACHMENT", tone: "bad", weight: 1, detail: null, phishing: true },
          { code: "URGENCY", tone: "bad", weight: 0.5, detail: "24", phishing: false },
          { code: "FILTER_SOME_POINTS", tone: "bad", weight: 1.8, detail: "4.6/5.0", phishing: false },
        ]
      : [
          { code: "DMARC_PASS", tone: "good", weight: -1.5, detail: domain, phishing: false },
          ...(earlier.length > 0
            ? [
                {
                  code: "KNOWN_SENDER",
                  tone: "good" as const,
                  weight: -1.5,
                  detail: String(earlier.length),
                  phishing: false,
                },
              ]
            : [{ code: "FIRST_MAIL", tone: "bad" as const, weight: 0.5, detail: null, phishing: false }]),
          ...(pushy ? [{ code: "URGENCY", tone: "bad" as const, weight: 0.5, detail: null, phishing: false }] : []),
          { code: "FILTER_WANTED", tone: "good", weight: -0.5, detail: "0.3/5.0", phishing: false },
        ];
    const score = Math.round(evidence.reduce((sum, item) => sum + item.weight, 0) * 10) / 10;
    const band: AssistSpamBand =
      score <= -2 ? "clean" : score < 1.5 ? "leaningClean" : score < 4 ? "unclear" : score < 7 ? "leaningSpam" : "spam";
    // The ranks the band allows, as the server has them; phishing only with a phishing finding.
    const [low, high] = { clean: [0, 0], leaningClean: [0, 1], unclear: [0, 2], leaningSpam: [1, 2], spam: [2, 2] }[
      band
    ];
    const rank = (verdict: AssistVerdict) => ({ legitimate: 0, suspicious: 1, spam: 2, phishing: 2 })[verdict];
    const phishingPossible = evidence.some((item) => item.phishing);
    const allowed = (["legitimate", "suspicious", "spam", "phishing"] as const).filter(
      (verdict) => rank(verdict) >= low! && rank(verdict) <= high! && (verdict !== "phishing" || phishingPossible),
    );
    const defaultVerdict: AssistVerdict =
      high === 0 || band === "leaningClean"
        ? "legitimate"
        : band === "unclear"
          ? "suspicious"
          : phishingPossible
            ? "phishing"
            : "spam";
    // Like the server: what the model says stays only when the facts allow it.
    const verdict = allowed.includes(said) ? said : defaultVerdict;
    const reasonDetails = reasons.map((text, index) => ({
      text,
      quote: risky && index === 1 ? (de ? "24 Stunden" : "24 hours") : null,
      fact: risky && index === 1 ? null : `F${index + 1}`,
    }));
    await thinking(900);
    const answer = this.answer("spamCheck", this.text(message), reasons.join(" "));
    return {
      ...answer,
      emailId,
      verdict,
      confidence: risky ? 0.93 : verdict !== said ? 0.55 : pushy ? 0.64 : 0.86,
      // The model calls the advert spam, but a known sender whose mail passed every check is not.
      ...(verdict !== said ? { modelVerdict: said } : {}),
      reasons,
      reasonDetails,
      // The model also claimed a link the mail does not have; the server left that out.
      droppedReasons: risky ? 1 : 0,
      facts: { score, band, evidence, allowed, defaultVerdict },
      signals: {
        authentication: risky
          ? { spf: "softfail", dkim: "none", dmarc: "fail", fromDomain: domain }
          : { spf: "pass", dkim: "pass", dmarc: "pass", fromDomain: domain },
        spamScore: risky ? 4.6 : newsletter ? 1.2 : 0.3,
        spamThreshold: 5,
        tests: risky
          ? ["DMARC_FAIL", "MIME_EXE_ATTACHMENT", "URGENT_PAYMENT"]
          : newsletter
            ? ["HAS_LIST_UNSUB", "HTML_IMAGE_RATIO"]
            : [],
        inJunk: message.folderId.endsWith(":junk"),
        sender: {
          address,
          earlierMessages: earlier.length,
          earlierInJunk: earlier.filter((other) => other.folderId.endsWith(":junk")).length,
          writtenTo,
          inContacts: !risky && (writtenTo > 0 || earlier.length > 0),
          firstSeen: earlier[0]?.date ?? null,
        },
      },
    };
  }

  async extractEvents(emailId: string): Promise<AssistEventsResult> {
    if (!this.effective("extractEvents")) throw new AssistError("assistUnavailable", "No provider may do that.");
    const message = this.message(emailId);
    const text = this.text(message);
    const sent = new Date(message.date);
    const events: AssistEvent[] = [];
    for (const sentence of sentences(text)) {
      const day =
        /\b(montag|dienstag|mittwoch|donnerstag|freitag|samstag|sonntag|monday|tuesday|wednesday|thursday|friday|saturday|sunday)\b/i.exec(
          sentence,
        );
      if (!day || events.length >= 10) continue;
      const date = new Date(sent);
      const wanted = WEEKDAYS[day[1]!.toLowerCase()]!;
      date.setDate(date.getDate() + ((wanted - date.getDay() + 7) % 7 || 7));
      const time = /\b(\d{1,2})(?::(\d{2}))?\s*(uhr|am|pm)\b/i.exec(sentence);
      const deadline = /\bbis\b|\bby\b/i.test(sentence);
      let hour = time ? Number(time[1]) : null;
      if (hour !== null && time?.[3]?.toLowerCase() === "pm" && hour < 12) hour += 12;
      const start =
        hour === null ? `${localDate(date)}T00:00:00` : `${localDate(date)}T${pad(hour)}:${time?.[2] ?? "00"}:00`;
      const end = new Date(date);
      if (hour === null) end.setDate(end.getDate() + 1);
      const endText =
        hour === null
          ? `${localDate(end)}T00:00:00`
          : `${localDate(date)}T${pad(Math.min(23, hour + (deadline ? 1 : 3)))}:${time?.[2] ?? "00"}:00`;
      const title = plainSubject(message.subject).replace(/\?$/, "");
      events.push({
        title: deadline ? (this.lang === "de" ? `Frist: ${title}` : `Due: ${title}`) : title,
        start,
        end: endText,
        allDay: hour === null,
        timeZone: null,
        location: null,
        description: null,
        url: null,
        participants: message.from.name ? [{ name: message.from.name, email: message.from.email }] : [],
        confidence: hour === null ? 0.62 : 0.84,
        quote: sentence.slice(0, 300),
      });
    }
    await thinking(700);
    return { events, answer: this.answer("extractEvents", text, JSON.stringify(events)) };
  }

  /**
   * What a call would take, like the server's `Assist/estimate`: the text it would read, the fixed
   * instructions and a typical answer; nothing is counted. The server's provider has daily limits.
   */
  estimate(method: AssistEstimateMethod, args: Record<string, unknown>, currency = "EUR"): AssistEstimate {
    const feature: AssistFeature =
      method === "Assist/compose"
        ? "compose"
        : method === "Assist/summarize"
          ? "summarize"
          : method === "Assist/spamCheck"
            ? "spamCheck"
            : method === "AssistLabel/suggest"
              ? "autoLabels"
              : "extractEvents";
    const effective = this.effective(feature);
    if (!effective) throw new AssistError("assistUnavailable", "No provider may do that.");
    const text = (key: string) => (typeof args[key] === "string" ? (args[key] as string) : "");
    let input = 350;
    let output: number;
    if (method === "Assist/compose") {
      if ((text("mode") === "write" || text("mode") === "adjust") && !text("instruction").trim()) {
        throw new AssistError("invalidArguments", "An instruction is needed.");
      }
      input += tokens(text("instruction")) + tokens(text("text"));
      output = text("mode") === "write" ? 400 : Math.max(100, tokens(text("text")));
    } else if (method === "Assist/summarize" && text("threadId")) {
      const thread = this.readable()
        .filter((message) => message.threadId === text("threadId"))
        .slice(-20);
      input += thread.reduce((sum, message) => sum + tokens(this.text(message)), 0);
      output = Math.min(600, 150 + 50 * Math.max(0, thread.length - 1));
    } else if (method === "AssistLabel/suggest") {
      const labels = Array.isArray(args.foreignLabels) ? args.foreignLabels.length : this.labels.length;
      input += tokens(this.text(this.message(text("emailId")))) + labels * 30;
      output = 40 * labels + (args.suggestNew === false ? 0 : 120);
    } else {
      input += tokens(this.text(this.message(text("emailId"))));
      output = method === "Assist/summarize" ? 150 : method === "Assist/spamCheck" ? 150 : 250;
    }
    const provider = this.providers.find((entry) => entry.id === effective.providerId);
    const today = new Date().toISOString().slice(0, 10);
    const used = this.usage.filter((entry) => entry.day === today && entry.providerId === effective.providerId);
    const quota = provider?.scope === "server" ? provider.quota : null;
    const left = (limit: number | null | undefined, spent: number) =>
      limit === null || limit === undefined ? null : Math.max(0, limit - spent);
    return {
      method,
      inputTokens: input,
      outputTokens: output,
      totalTokens: input + output,
      providerId: effective.providerId,
      providerName: effective.providerName,
      model: effective.model,
      tokensLeftToday: left(
        quota?.tokensPerDay,
        used.reduce((sum, entry) => sum + entry.inputTokens + entry.outputTokens, 0),
      ),
      requestsLeftToday: left(
        quota?.requestsPerDay,
        used.reduce((sum, entry) => sum + entry.requests, 0),
      ),
      cost: this.estimateCost(effective.providerId, effective.model, input, output, currency),
      reasoningTokens: 0,
      imageCount: 0,
      calls: [
        { purpose: "main", inputTokens: input, outputTokens: output, reasoningTokens: 0, images: 0, weight: 1 },
        // A server asks once more, now and then, when a JSON answer comes back unusable.
        ...(!this.device && method !== "Assist/summarize" && method !== "Assist/compose"
          ? [{ purpose: "retry", inputTokens: input, outputTokens: output, reasoningTokens: 0, images: 0, weight: 0.1 }]
          : []),
      ],
      calibrated: false,
    };
  }

  /** An estimate's cost with its parts, and the worst case: an answer four times as long. */
  private estimateCost(
    providerId: string,
    model: string | null,
    input: number,
    output: number,
    currency: string,
  ): AssistEstimateCost | null {
    const cost = this.costOf(providerId, model, input, output, currency);
    const reading = this.costOf(providerId, model, input, 0, currency);
    const max = this.costOf(providerId, model, input, output * 4, currency);
    if (!cost || !reading || !max) return null;
    return {
      ...cost,
      max: { amount: max.amount, usd: max.usd },
      parts: {
        input: reading.amount,
        output: cost.amount - reading.amount,
        reasoning: 0,
        images: 0,
        requests: 0,
        other: 0,
      },
    };
  }

  /** The models at an address not saved yet: the demo's made-up local ones. */
  probeModels(kind: AssistProvider["kind"], baseUrl: string): AssistModels {
    this.checkBaseUrl(kind, baseUrl);
    return { models: (DEMO_MODELS[kind] ?? []).map((id) => ({ id, name: id })), model: null, fastModel: null };
  }

  /** Whether a provider at this address exists already. */
  hasAddress(baseUrl: string): boolean {
    const plain = (url: string | null) => (url ?? "").replace(/\/v1\/?$/, "").replace(/\/$/, "");
    return this.providers.some((provider) => plain(provider.baseUrl) === plain(baseUrl));
  }

  usageReport(days: number, currency = "EUR"): AssistUsage {
    const since = new Date(Date.now() - (days - 1) * DAY).toISOString().slice(0, 10);
    const today = new Date().toISOString().slice(0, 10);
    const grouped = new Map<string, AssistUsage["days"][number]>();
    for (const entry of this.usage.filter((item) => item.day >= since)) {
      const key = `${entry.day}|${entry.providerId}|${entry.feature}`;
      const sum = grouped.get(key) ?? { ...entry, requests: 0, inputTokens: 0, outputTokens: 0, cost: null };
      sum.cost = addCost(sum.cost, entry.cost?.usd, currency);
      sum.requests += entry.requests;
      sum.inputTokens += entry.inputTokens;
      sum.outputTokens += entry.outputTokens;
      grouped.set(key, sum);
    }
    const perProvider = new Map<string, AssistUsage["today"][number]>();
    for (const entry of this.usage.filter((item) => item.day === today)) {
      const provider = this.providers.find((item) => item.id === entry.providerId);
      const sum = perProvider.get(entry.providerId) ?? {
        providerId: entry.providerId,
        providerName: entry.providerName,
        requests: 0,
        tokens: 0,
        requestsPerDay: provider?.quota?.requestsPerDay ?? null,
        tokensPerDay: provider?.quota?.tokensPerDay ?? null,
        cost: null,
      };
      sum.cost = addCost(sum.cost, entry.cost?.usd, currency);
      sum.requests += entry.requests;
      sum.tokens += entry.inputTokens + entry.outputTokens;
      perProvider.set(entry.providerId, sum);
    }
    return { days: [...grouped.values()].sort((a, b) => b.day.localeCompare(a.day)), today: [...perProvider.values()] };
  }

  listLabels(): AssistLabel[] {
    return structuredClone(
      this.labels.map((label) => {
        const on = this.messages().filter((message) => message.keywords?.includes(label.keyword));
        return { ...label, totalEmails: on.length, unreadEmails: on.filter((m) => !m.flags.seen).length };
      }),
    );
  }

  private checkLabel(input: Partial<AssistLabelInput>, except?: string) {
    if (input.name !== undefined) {
      const name = input.name.trim();
      if (!name || name.length > 40) {
        throw new AssistError("invalidProperties", "A name of 1 to 40 characters.", { properties: ["name"] });
      }
      if (this.labels.some((label) => label.id !== except && label.name.toLowerCase() === name.toLowerCase())) {
        throw new AssistError("invalidProperties", "There is a label of that name.", { properties: ["name"] });
      }
    }
    const base = this.labels.find((label) => label.id === except)?.base;
    if (
      base &&
      input.description !== undefined &&
      input.description.trim() !== DEMO_BASE_LABELS[base][this.lang === "de" ? "deDescription" : "enDescription"]
    ) {
      throw new AssistError("invalidProperties", "A base label's description can't be changed.", {
        properties: ["description"],
      });
    }
    if (!base && input.description !== undefined && input.description.length > 300) {
      throw new AssistError("invalidProperties", "At most 300 characters.", { properties: ["description"] });
    }
    const conditions = input.rules?.conditions ?? [];
    if (conditions.length > OPTIONS.maxLabelConditions) {
      throw new AssistError("invalidProperties", "At most 10 conditions.", { properties: ["rules"] });
    }
    for (const condition of conditions) {
      const value = condition.value.trim();
      if (!value || value.length > 200 || (condition.field === "hasAttachment" && !["true", "false"].includes(value))) {
        throw new AssistError("invalidProperties", "A condition needs a value of 1 to 200 characters.", {
          properties: ["rules"],
        });
      }
    }
  }

  createLabel(input: AssistLabelInput): AssistLabel {
    this.checkLabel(input);
    // Base labels and Not for AI don't count.
    if (this.labels.filter((label) => !label.base && !label.notForAI).length >= OPTIONS.maxLabels) {
      throw new AssistError("overQuota", "No more labels.");
    }
    const label = newLabel(`g${this.nextId++}`, input, this.labels);
    this.labels.push(label);
    this.changed(false);
    return structuredClone(label);
  }

  updateLabel(id: string, patch: AssistLabelPatch) {
    const label = this.labels.find((entry) => entry.id === id);
    if (!label) throw new AssistError("notFound", "No such label.");
    if (label.notForAI) throw new AssistError("forbidden", "Not for AI can't be changed.");
    this.checkLabel(patch, id);
    if (patch.name !== undefined) label.name = patch.name.trim();
    if (patch.description !== undefined) label.description = patch.description.trim();
    if (patch.color !== undefined) label.color = patch.color;
    if (patch.rules !== undefined) label.rules = patch.rules?.conditions.length ? patch.rules : null;
    if (patch.detector !== undefined) label.detector = patch.detector;
    if (patch.learnSenders !== undefined) label.learnSenders = patch.learnSenders;
    if (patch.classifier !== undefined) label.classifier = patch.classifier;
    if (patch.auto !== undefined) label.auto = patch.auto;
    if (patch.previousDescription === null) label.previousDescription = null;
    for (const entry of this.log) if (entry.labelId === id) entry.name = label.name;
    this.changed(false);
  }

  deleteLabel(id: string) {
    const label = this.labels.find((entry) => entry.id === id);
    if (!label) throw new AssistError("notFound", "No such label.");
    if (label.notForAI) throw new AssistError("forbidden", "Not for AI can't be deleted.");
    this.labels = this.labels.filter((entry) => entry.id !== id);
    this.log = this.log.filter((entry) => entry.labelId !== id);
    for (const message of this.messages()) {
      if (message.keywords?.includes(label.keyword)) {
        message.keywords = message.keywords.filter((keyword) => keyword !== label.keyword);
      }
    }
    this.changed(true);
  }

  /** A deleted base label made again; the existing one when it is there. */
  restoreBaseLabel(base: LabelBase, auto?: boolean): AssistLabel {
    const existing = this.byBase(base);
    if (existing) return structuredClone(existing);
    const label = { ...this.baseLabel(base), auto: auto ?? true };
    // In the server's order, among the other base labels.
    const at = this.labels.findIndex(
      (entry) => !entry.base || LABEL_BASES.indexOf(entry.base) > LABEL_BASES.indexOf(base),
    );
    this.labels.splice(at === -1 ? this.labels.length : at, 0, label);
    this.changed(false);
    return structuredClone(label);
  }

  /** `AssistLabel/checkOverlap`, roughly: the same name, a base label's word in it, or shared words. */
  checkOverlap(name: string, description: string, except?: string): LabelOverlap[] {
    return demoOverlaps(
      name,
      description,
      this.labels.filter((label) => label.id !== except),
    );
  }

  labelLog(emailIds: string[] | null, limit: number): AssistLabelLogEntry[] {
    const wanted = emailIds ? new Set(emailIds) : null;
    return structuredClone(
      this.log.filter((entry) => !wanted || wanted.has(entry.emailId)).slice(0, Math.min(500, limit)),
    );
  }

  undo(logIds: string[]) {
    for (const entry of this.log) {
      if (!logIds.includes(entry.id) || entry.undone) continue;
      entry.undone = true;
      const message = this.messages().find((item) => item.id === entry.emailId);
      if (message?.keywords) message.keywords = message.keywords.filter((keyword) => keyword !== entry.keyword);
    }
    this.changed(true);
  }

  /**
   * Keywords set or taken off by hand: a label the model set and the person took off counts as
   * undone, and a label put on is one more example for its classifier.
   */
  keywordsChanged(emailIds: string[], keywords: Record<string, boolean>) {
    for (const label of this.labels) {
      if (keywords[label.keyword] === true) label.examples += emailIds.length;
    }
    const removed = new Set(Object.keys(keywords).filter((keyword) => !keywords[keyword]));
    if (removed.size === 0) return;
    for (const entry of this.log) {
      if (emailIds.includes(entry.emailId) && removed.has(entry.keyword)) entry.undone = true;
    }
    this.changed(false);
  }

  /** Whether a label "fits" a mail: words of its name or description are in the mail. */
  private fits(message: Message, label: { name: string; description: string }): boolean {
    const text = `${message.subject} ${this.text(message)}`.toLowerCase();
    return words(label).some((word) => text.includes(word));
  }

  /**
   * "Label again" for one mail: a verdict per label, and a new label when none fits. `via` answers
   * instead of this device's providers (its UwUMail server, for other mailboxes).
   */
  async suggest(emailId: string, suggestNew = true, via: DemoAssist = this): Promise<AssistLabelSuggestion> {
    const message = this.message(emailId);
    if (!via.effective("autoLabels")) throw new AssistError("assistUnavailable", "No provider may label mail.");
    await thinking(700);
    const de = this.lang === "de";
    const verdicts = this.labels.map((label) => {
      const fits = this.fits(message, label);
      return {
        labelId: label.id,
        name: label.name,
        reason: fits
          ? de
            ? `Die Mail passt zu „${label.description || label.name}“.`
            : `The mail matches "${label.description || label.name}".`
          : de
            ? `Mit „${label.name}“ hat die Mail nichts zu tun.`
            : `The mail has nothing to do with "${label.name}".`,
        fits,
        isSet: message.keywords?.includes(label.keyword) === true,
      };
    });
    const word = plainSubject(message.subject)
      .split(/[^\p{L}\p{N}]+/u)
      .find((part) => part.length > 3 && !this.labels.some((label) => label.name.toLowerCase() === part.toLowerCase()));
    const newLabels =
      suggestNew && !verdicts.some((verdict) => verdict.fits) && word
        ? [
            {
              name: word.charAt(0).toUpperCase() + word.slice(1),
              description: de ? `Mails rund um ${word}` : `Mail about ${word}`,
              color: "#14b8a6",
              reason: de
                ? "Keins deiner Labels passt; ein eigenes für solche Mails hilft beim Wiederfinden."
                : "None of your labels fits; one for mail like this makes it easier to find.",
            },
          ]
        : [];
    const answer = via.answer("autoLabels", `${message.subject} ${this.text(message)}`, JSON.stringify(verdicts));
    return { ...answer, emailId, verdicts, newLabels };
  }

  async apply(emailIds: string[]): Promise<Record<string, string[]>> {
    if (!this.effective("autoLabels")) throw new AssistError("assistUnavailable", "No provider may label mail.");
    await thinking(600);
    const labeled: Record<string, string[]> = {};
    for (const id of emailIds.slice(0, 20)) {
      const message = this.messages().find((item) => item.id === id);
      if (!message) continue;
      const text = `${message.subject} ${this.text(message)}`.toLowerCase();
      // At most a main label and a second one, and none that may only be put on by hand.
      const fits = this.labels
        .filter((label) => label.auto && words(label).some((word) => text.includes(word)))
        .slice(0, 2);
      for (const label of fits) {
        if (message.keywords?.includes(label.keyword)) continue;
        this.label(
          message,
          label,
          this.lang === "de"
            ? `Die Mail passt zur Beschreibung „${label.description}“.`
            : `The mail fits the description "${label.description}".`,
        );
      }
      labeled[id] = fits.map((label) => label.id);
      this.answer("autoLabels", text, "{}");
    }
    this.changed(true);
    return labeled;
  }
}

/**
 * The telling words of a label: those of its name and description longer than four letters; of a
 * base label's definition only what belongs in it, not what it names as "Not:".
 */
function words(label: Pick<AssistLabel, "name" | "description">): string[] {
  const [what = ""] = label.description.split(/\b(?:Nicht|Not):/);
  return wordsOf(`${label.name} ${what}`);
}

function wordsOf(text: string): string[] {
  return text
    .toLowerCase()
    .split(/[^\p{L}\p{N}]+/u)
    .filter((word) => word.length > 4);
}

/** The base labels as the demo makes them: names and definitions in German and English. */
export const DEMO_BASE_LABELS: Record<
  LabelBase,
  { de: string; en: string; color: string; deDescription: string; enDescription: string; stems: string[] }
> = {
  invoice: {
    de: "Rechnung",
    en: "Invoice",
    color: "#f59e0b",
    stems: ["rechnung", "quittung", "invoice", "receipt", "zahlung", "payment"],
    deDescription:
      "Ein Beleg über Geld, das du schuldest oder bezahlt hast: Rechnung, Quittung, Zahlungsbestätigung, Mahnung, Gutschrift, Kontoabbuchung mit Betrag. Nicht: Bestellbestätigungen ohne Rechnung (Versand), Werbung mit Preisen (Werbung).",
    enDescription:
      "A document about money you owe or paid: invoice, receipt, payment confirmation, payment reminder, credit note, a debit with its amount. Not: order confirmations without an invoice (Shipping), ads with prices (Promotions).",
  },
  shipping: {
    de: "Versand",
    en: "Shipping",
    color: "#0ea5e9",
    stems: ["versand", "paket", "lieferung", "bestellung", "shipping", "parcel", "delivery", "order"],
    deDescription:
      "Bestellte Waren und ihr Weg zu dir: Bestellbestätigung, versandt, Sendungsverfolgung, Zustellung, Abholung, Rücksendung. Nicht: die Rechnung oder der Beleg zur Bestellung (Rechnung), Bestellungen ohne Versand wie Abos und digitale Käufe (Rechnung oder Konto & Sicherheit), Werbung über kostenlosen Versand (Werbung).",
    enDescription:
      "Ordered goods and their way to you: order confirmation, shipped, tracking, delivery, pickup, returns. Not: the invoice or receipt for the order (Invoice), orders with nothing to ship like subscriptions and digital purchases (Invoice or Account & security), ads about free shipping (Promotions).",
  },
  appointment: {
    de: "Termin",
    en: "Appointment",
    color: "#8b5cf6",
    stems: ["termin", "einladung", "reservierung", "appointment", "meeting", "invitation", "reservation"],
    deDescription:
      "Ein fester Termin, zu dem du gehst oder an dem du teilnimmst: Termin, Einladung, Besprechung, Reservierung, Ticket; auch Bestätigung, Erinnerung, Verschiebung, Absage. Nicht: Liefertermine (Versand), Zahlungsfristen (Rechnung), beworbene Veranstaltungen und Webinare (Werbung).",
    enDescription:
      "A fixed date you go to or take part in: appointment, invitation, meeting, reservation, ticket; also its confirmation, reminder, rescheduling or cancellation. Not: delivery dates (Shipping), payment deadlines (Invoice), advertised events and webinars (Promotions).",
  },
  newsletter: {
    de: "Newsletter",
    en: "Newsletter",
    color: "#64748b",
    stems: ["newsletter", "rundbrief", "digest"],
    deDescription:
      "Regelmäßige Ausgaben mit Inhalten, die du abonniert hast: Nachrichten, Wochenrückblick, Blog, Neuigkeiten eines Projekts oder Vereins, Job-Alerts. Nicht: Mails, die vor allem verkaufen wollen (Werbung), Mitteilungen zu deinem Konto oder deinen Bestellungen.",
    enDescription:
      "Regular issues with content you subscribed to: news, weekly digests, blog posts, updates of a project or club, job alerts. Not: mail mainly selling something (Promotions), messages about your account or your orders.",
  },
  account: {
    de: "Konto & Sicherheit",
    en: "Account & security",
    color: "#ef4444",
    stems: ["konto", "passwort", "anmeldung", "sicherheit", "account", "password", "login", "security"],
    deDescription:
      "Dein eigenes Konto bei einem Dienst: Registrierung und Willkommen, E-Mail bestätigen, Anmeldecode, Passwort zurücksetzen, neue Anmeldung, Sicherheitswarnung, Änderungen an Konto, Tarif, AGB oder Datenschutz. Nicht: Werbung desselben Dienstes (Werbung), Rechnungen (Rechnung).",
    enDescription:
      "Your own account at a service: sign-up and welcome, confirming your e-mail, login codes, password reset, new sign-in, security alerts, changes to the account, plan, terms or privacy policy. Not: the same service's ads (Promotions), invoices (Invoice).",
  },
  personal: {
    de: "Persönlich",
    en: "Personal",
    color: "#ec4899",
    stems: ["persönlich", "privat", "familie", "freunde", "personal", "private", "family", "friends"],
    deDescription:
      "Von einem privaten Menschen an dich persönlich geschrieben: Freunde, Familie, Bekannte. Nicht massenhaft, nicht von einer Firma oder einem System. Nicht: Mails von Firmen mit deinem Namen in der Anrede, Benachrichtigungen, Kolleginnen und Geschäftliches (Arbeit/Geschäftlich).",
    enDescription:
      "Written to you personally by a private person: friends, family, acquaintances. Not sent in bulk, not by a company or a system. Not: company mail that greets you by name, notifications, colleagues and business (Work & business).",
  },
  work: {
    de: "Arbeit/Geschäftlich",
    en: "Work & business",
    color: "#10b981",
    stems: ["arbeit", "geschäft", "beruf", "kunde", "work", "business", "office", "customer"],
    deDescription:
      "Von einem Menschen beruflich an dich geschrieben: Kolleginnen, Kundschaft, Geschäftspartner, Bewerbungen, Angebote, die du angefragt hast, Behörden. Nicht: automatische Benachrichtigungen, Newsletter, Privates (Persönlich).",
    enDescription:
      "Written to you by a person in a professional context: colleagues, customers, business partners, job applications, quotes you asked for, authorities. Not: automated notifications, newsletters, private mail (Personal).",
  },
  advertising: {
    de: "Werbung",
    en: "Promotions",
    color: "#a3a3a3",
    stems: ["werbung", "angebot", "rabatt", "gutschein", "promotion", "advert", "discount", "coupon", "sale"],
    deDescription:
      "Mails, die vor allem etwas verkaufen wollen: Angebote, Rabatte, Sale, Gutscheine, Produktwerbung, Bitten um Bewertungen. Nicht: abonnierte Inhalte ohne Verkaufsabsicht (Newsletter), Bestellung, Versand oder Rechnung eines echten Kaufs.",
    enDescription:
      "Mail mainly meant to sell something: offers, discounts, sales, coupons, product promotion, requests for reviews. Not: subscribed content without a sales pitch (Newsletter), the order, shipping or invoice of a real purchase.",
  },
};

/**
 * The demo's overlap check, a simple stand-in for the server's: the same name as a label (or as a
 * base label in either language), a base label's word in the name ("Handyrechnungen" means
 * Rechnung), or at least half of the words shared with an own label.
 */
export function demoOverlaps(
  name: string,
  description: string,
  labels: readonly Pick<AssistLabel, "id" | "name" | "description" | "base">[],
): LabelOverlap[] {
  const wanted = name.trim().toLowerCase();
  if (!wanted) return [];
  const own = new Set(wordsOf(`${name} ${description}`));
  const found: LabelOverlap[] = [];
  for (const label of labels) {
    const entry = { id: label.id, name: label.name, base: label.base };
    const text = label.base ? DEMO_BASE_LABELS[label.base] : null;
    const names = [label.name, ...(text ? [text.de, text.en] : [])].map((each) => each.trim().toLowerCase());
    if (names.includes(wanted)) {
      found.push({ ...entry, kind: "name", words: [] });
    } else if (text) {
      if (text.stems.some((stem) => wanted.includes(stem))) found.push({ ...entry, kind: "meaning", words: [] });
    } else {
      const theirs = new Set(wordsOf(`${label.name} ${label.description}`));
      const shared = [...own].filter((word) => theirs.has(word));
      if (shared.length > 0 && shared.length * 2 >= Math.min(own.size, theirs.size)) {
        found.push({ ...entry, kind: "words", words: shared });
      }
    }
  }
  return found;
}
