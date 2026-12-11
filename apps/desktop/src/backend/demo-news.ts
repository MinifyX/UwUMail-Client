import { matchesRules } from "@/lib/newsRules";
import type { NewsCollection, NewsInvocation, NewsItem, NewsSource } from "./types";

const HOUR = 60 * 60 * 1000;

type Response = [string, Record<string, unknown>];

/** A picture as the server hands it out: through its proxy, relative to the server. */
const proxied = (accountId: string, url: string) => `/jmap/image/${accountId}?url=${encodeURIComponent(url)}`;

const COLORS = ["#e0457b", "#5b7cfa", "#2fa36b", "#f0a020", "#8a5cf6", "#1aa3b8"];

/** The demo's stand-in for a proxied picture: a colored card with the picture's initial, no hotlink. */
export function demoNewsPicture(url: string): string {
  const inner = decodeURIComponent(url.split("url=")[1] ?? url);
  let hash = 0;
  for (const char of inner) hash = (hash * 31 + char.charCodeAt(0)) >>> 0;
  const color = COLORS[hash % COLORS.length];
  const letter = (inner.replace(/^https?:\/\/(www\.)?/, "")[0] ?? "N").toUpperCase();
  const icon = /icon|favicon/.test(inner);
  const [w, h] = icon ? [64, 64] : [640, 320];
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}"><rect width="${w}" height="${h}" rx="${icon ? 14 : 0}" fill="${color}"/><text x="50%" y="54%" dominant-baseline="middle" text-anchor="middle" font-family="sans-serif" font-weight="700" font-size="${h / 2.4}" fill="#fff">${letter}</text></svg>`;
  return `data:image/svg+xml;base64,${btoa(svg)}`;
}

interface Seed {
  source: string;
  title: string;
  hours: number;
  summary: string;
  picture?: boolean;
  read?: boolean;
  starred?: boolean;
}

/**
 * News for the demo: a JMAP News server in memory, answering the same methods the app sends a
 * UwUMail server, so the views can't tell the difference.
 */
export class DemoNews {
  private sources: NewsSource[];
  private collections: NewsCollection[];
  private items: NewsItem[];
  private next = 100;
  retention = 90;

  constructor(
    readonly accountId: string,
    /** A newsletter mail of the demo, for the item that is one. */
    newsletter: { id: string; subject: string; from: string; snippet: string; date: string } | null,
    now: Date = new Date(),
  ) {
    const at = (hours: number) => new Date(now.getTime() - hours * HOUR).toISOString();
    const source = (
      id: string,
      url: string,
      feedTitle: string,
      folder: string | null,
      extra: Partial<NewsSource> = {},
    ): NewsSource => ({
      id,
      kind: "feed",
      matcher: null,
      url,
      title: null,
      feedTitle,
      siteUrl: new URL(url).origin + "/",
      iconUrl: proxied(accountId, `${new URL(url).origin}/favicon.ico`),
      notify: false,
      fullText: false,
      position: 0,
      folder,
      lastFetchAt: at(0.3),
      lastError: null,
      failures: 0,
      created: at(24 * 40),
      ...extra,
    });
    this.sources = [
      source("ns1", "https://tech.example.com/feed.xml", "Tech Daily", "Technik", { notify: true }),
      source("ns2", "https://open.example.org/atom.xml", "Open Source Weekly", "Technik", { fullText: true }),
      source("ns3", "https://cats.example.net/rss", "Katzen-Blog", null),
      source("ns4", "https://stadt.example.com/news.json", "Stadtnachrichten", null, {
        lastError: "HTTP 503",
        failures: 3,
      }),
    ];
    if (newsletter) {
      const domain = newsletter.from.split("@")[1] ?? "";
      this.sources.push({
        ...source("ns5", `https://${domain || "shop.example.com"}/`, newsletter.from, "Newsletter"),
        kind: "mail",
        matcher: { type: "domain", value: domain },
        url: null,
        title: null,
        feedTitle: newsletter.from,
        iconUrl: null,
      });
    }
    this.sources.forEach((s, index) => (s.position = index));
    this.collections = [
      {
        id: "nc1",
        name: "Rust & Linux",
        symbol: null,
        color: null,
        sourceIds: null,
        rules: { any: ["rust", "linux"], all: [], exclude: [], searchIn: "titleAndContent" },
        notify: true,
        position: 0,
      },
    ];
    const seeds: Seed[] = [
      {
        source: "ns1",
        title: "Neue Laptops mit 20 Stunden Akku im Test",
        hours: 1,
        summary: "Wir haben drei Geräte eine Woche lang im Alltag benutzt.",
        picture: true,
      },
      {
        source: "ns1",
        title: "Rust 1.99 bringt schnellere Builds",
        hours: 3,
        summary: "Der Compiler arbeitet jetzt parallel und linkt schneller.",
        starred: true,
      },
      {
        source: "ns1",
        title: "Warum dein WLAN abends langsamer ist",
        hours: 7,
        summary: "Kanäle, Nachbarn und ein Router, der zu viel will.",
        read: true,
      },
      {
        source: "ns1",
        title: "E-Reader im Vergleich",
        hours: 30,
        summary: "Sechs Geräte, ein Favorit und eine Überraschung.",
        read: true,
        picture: true,
      },
      {
        source: "ns2",
        title: "Linux 7.2 ist da",
        hours: 2,
        summary: "Neue Treiber, besserer Energiesparmodus und ein Abschied.",
        picture: true,
      },
      {
        source: "ns2",
        title: "Ein Jahr Mail-Server selbst betreiben",
        hours: 20,
        summary: "Was gut lief, was nicht und was wir anders machen würden.",
      },
      {
        source: "ns3",
        title: "Warum Katzen Kartons lieben",
        hours: 5,
        summary: "Enge Räume geben Sicherheit, sagt die Forschung.",
        picture: true,
      },
      {
        source: "ns3",
        title: "Fünf Spiele für Wohnungskatzen",
        hours: 50,
        summary: "Ohne viel Aufwand und mit Dingen aus dem Haushalt.",
        read: true,
      },
      {
        source: "ns4",
        title: "Wochenmarkt zieht um",
        hours: 26,
        summary: "Ab nächster Woche auf dem Rathausplatz, samstags ab 8 Uhr.",
      },
    ];
    this.items = seeds.map((seed, index) => {
      const url = this.sources.find((s) => s.id === seed.source)!.siteUrl!;
      const link = `${url}artikel/${index + 1}`;
      const picture = seed.picture ? proxied(accountId, `${url}bilder/${index + 1}.jpg`) : null;
      return {
        id: `ni${index + 1}`,
        sourceId: seed.source,
        emailId: null,
        title: seed.title,
        link,
        author: index % 2 ? "Redaktion" : null,
        publishedAt: at(seed.hours),
        receivedAt: at(seed.hours),
        summary: seed.summary,
        imageUrl: picture,
        hasFullText: seed.source === "ns2",
        isRead: seed.read ?? false,
        isStarred: seed.starred ?? false,
        starredAt: seed.starred ? at(seed.hours - 0.5) : null,
        contentHtml: `${picture ? `<p><img src="${picture}" alt=""></p>` : ""}<p>${seed.summary}</p><p>Mehr dazu im <a href="${link}">ganzen Artikel</a>.</p>`,
        fullTextHtml:
          seed.source === "ns2"
            ? `<h2>${seed.title}</h2><p>${seed.summary}</p><p>Der ganze Text, wie ihn die Leseansicht vom Artikel holt: ohne Werbung, ohne Menü.</p>`
            : null,
      };
    });
    if (newsletter) {
      this.items.push({
        id: "ni99",
        sourceId: "ns5",
        emailId: newsletter.id,
        title: newsletter.subject,
        link: null,
        author: newsletter.from,
        publishedAt: newsletter.date,
        receivedAt: newsletter.date,
        summary: newsletter.snippet,
        imageUrl: null,
        hasFullText: false,
        isRead: false,
        isStarred: false,
        starredAt: null,
        contentHtml: "",
        fullTextHtml: null,
      });
    }
  }

  private id(prefix: string) {
    return `${prefix}${this.next++}`;
  }

  /** The items of a filter, newest first. */
  private query(filter: Record<string, unknown> = {}): NewsItem[] {
    const collection = this.collections.find((c) => c.id === filter.collectionId);
    return this.items
      .filter(
        (item) =>
          (!filter.sourceId || item.sourceId === filter.sourceId) &&
          (!filter.collectionId ||
            (collection !== undefined &&
              (collection.sourceIds === null || collection.sourceIds.includes(item.sourceId)) &&
              matchesRules(item, collection.rules))) &&
          (!filter.isUnread || !item.isRead) &&
          (!filter.isStarred || item.isStarred) &&
          (!filter.text ||
            matchesRules(item, { any: [String(filter.text)], all: [], exclude: [], searchIn: "titleAndContent" })) &&
          (!filter.before || Date.parse(item.publishedAt ?? item.receivedAt) <= Date.parse(String(filter.before))),
      )
      .sort((a, b) => Date.parse(b.publishedAt ?? b.receivedAt) - Date.parse(a.publishedAt ?? a.receivedAt));
  }

  /** One request: every call in turn, as a server would. */
  call(
    calls: NewsInvocation[],
    suggest: (emailId: string) => { from: string; listId: string | null } | null,
  ): Response[] {
    return calls.map(([name, args]) => {
      if (!/^(NewsSource|NewsCollection|NewsItem)\//.test(name)) return ["error", { type: "unknownMethod" }];
      try {
        return [name, { accountId: this.accountId, ...this.run(name, args, suggest) }];
      } catch (error) {
        return ["error", { type: error instanceof Error ? error.message : "serverFail" }];
      }
    });
  }

  private run(
    name: string,
    args: Record<string, unknown>,
    suggest: (emailId: string) => { from: string; listId: string | null } | null,
  ): Record<string, unknown> {
    const ids = args.ids as string[] | null | undefined;
    const pick = <T extends { id: string }>(list: T[]) => (ids ? list.filter((x) => ids.includes(x.id)) : list);
    switch (name) {
      case "NewsSource/get":
        return { list: structuredClone(pick(this.sources)), state: String(this.next), notFound: [] };
      case "NewsCollection/get":
        return { list: structuredClone(pick(this.collections)), state: String(this.next), notFound: [] };
      case "NewsItem/get": {
        if (!ids) throw new Error("requestTooLarge");
        const props = args.properties as string[] | undefined;
        const list = this.items
          .filter((item) => ids.includes(item.id))
          .map((item) => {
            const copy: Partial<NewsItem> = { ...item };
            if (!props?.includes("contentHtml")) delete copy.contentHtml;
            if (!props?.includes("fullTextHtml")) delete copy.fullTextHtml;
            return copy;
          });
        return { list, notFound: ids.filter((id) => !this.items.some((item) => item.id === id)) };
      }
      case "NewsItem/query": {
        const found = this.query(args.filter as Record<string, unknown>);
        const position = Number(args.position ?? 0);
        const limit = Number(args.limit ?? 50);
        return {
          ids: found.slice(position, position + limit).map((item) => item.id),
          position,
          ...(args.calculateTotal ? { total: found.length } : {}),
        };
      }
      case "NewsItem/set": {
        const updated: Record<string, null> = {};
        for (const [id, patch] of Object.entries((args.update ?? {}) as Record<string, Partial<NewsItem>>)) {
          const item = this.items.find((i) => i.id === id);
          if (!item) continue;
          if (patch.isRead !== undefined) item.isRead = patch.isRead;
          if (patch.isStarred !== undefined) {
            item.isStarred = patch.isStarred;
            item.starredAt = patch.isStarred ? new Date().toISOString() : null;
          }
          updated[id] = null;
        }
        return { updated };
      }
      case "NewsItem/markAllRead": {
        const marked = this.query({ ...args, isUnread: true });
        for (const item of marked) item.isRead = true;
        return { markedIds: marked.map((item) => item.id) };
      }
      case "NewsSource/suggest": {
        const mail = suggest(String(args.emailId));
        if (!mail) throw new Error("notFound");
        const domain = mail.from.split("@")[1] ?? "";
        const matchers = [
          ...(mail.listId ? [{ type: "listId", value: mail.listId }] : []),
          { type: "sender", value: mail.from.toLowerCase() },
          { type: "domain", value: domain.toLowerCase() },
        ].map((m) => ({
          ...m,
          sourceId: this.sources.find((s) => s.matcher?.type === m.type && s.matcher.value === m.value)?.id ?? null,
        }));
        return { emailId: args.emailId, matchers };
      }
      case "NewsSource/set":
        return this.setSources(args);
      case "NewsCollection/set":
        return this.setCollections(args);
      default:
        throw new Error("unknownMethod");
    }
  }

  private setSources(args: Record<string, unknown>) {
    const created: Record<string, { id: string }> = {};
    const notCreated: Record<string, Record<string, unknown>> = {};
    for (const [key, input] of Object.entries((args.create ?? {}) as Record<string, Partial<NewsSource>>)) {
      if (input.kind === "mail") {
        if (
          this.sources.some((s) => s.matcher?.type === input.matcher?.type && s.matcher?.value === input.matcher?.value)
        ) {
          notCreated[key] = { type: "alreadyExists" };
          continue;
        }
        const id = this.id("ns");
        this.sources.push({
          ...this.blankSource(id),
          kind: "mail",
          matcher: input.matcher ?? null,
          title: input.title ?? null,
          feedTitle: input.matcher?.value ?? null,
          folder: input.folder ?? null,
        });
        created[key] = { id };
        continue;
      }
      let url: URL;
      try {
        url = new URL(/^https?:\/\//.test(input.url ?? "") ? input.url! : `https://${input.url}`);
      } catch {
        notCreated[key] = { type: "feedNotFound", description: "That is no web address." };
        continue;
      }
      // A page naming two feeds, to show the choice.
      if (url.pathname === "/" && /blog/.test(url.hostname)) {
        notCreated[key] = {
          type: "multipleFeeds",
          properties: ["url"],
          feeds: [
            { url: `${url.origin}/rss.xml`, title: `${url.hostname} (RSS)`, siteUrl: `${url.origin}/` },
            { url: `${url.origin}/atom.xml`, title: `${url.hostname} (Atom)`, siteUrl: null },
          ],
        };
        continue;
      }
      if (/\.invalid$/.test(url.hostname)) {
        notCreated[key] = { type: "feedNotFound", description: "No feed found there." };
        continue;
      }
      if (this.sources.some((s) => s.url === url.href)) {
        notCreated[key] = { type: "alreadyExists" };
        continue;
      }
      const id = this.id("ns");
      this.sources.push({
        ...this.blankSource(id),
        url: url.href,
        siteUrl: `${url.origin}/`,
        feedTitle: url.hostname,
        iconUrl: proxied(this.accountId, `${url.origin}/favicon.ico`),
        title: input.title ?? null,
        folder: input.folder ?? null,
        notify: input.notify ?? false,
        fullText: input.fullText ?? false,
      });
      this.items.push({
        id: this.id("ni"),
        sourceId: id,
        emailId: null,
        title: `Willkommen bei ${url.hostname}`,
        link: url.href,
        author: null,
        publishedAt: new Date().toISOString(),
        receivedAt: new Date().toISOString(),
        summary: "Der erste Artikel der neuen Quelle.",
        imageUrl: null,
        hasFullText: false,
        isRead: false,
        isStarred: false,
        starredAt: null,
        contentHtml: "<p>Der erste Artikel der neuen Quelle.</p>",
        fullTextHtml: null,
      });
      created[key] = { id };
    }
    const updated: Record<string, null> = {};
    for (const [id, patch] of Object.entries((args.update ?? {}) as Record<string, Partial<NewsSource>>)) {
      const source = this.sources.find((s) => s.id === id);
      if (!source) continue;
      for (const field of ["title", "notify", "fullText", "position", "folder"] as const) {
        if (field in patch) Object.assign(source, { [field]: patch[field] });
      }
      updated[id] = null;
    }
    const destroyed = ((args.destroy ?? []) as string[]).filter((id) => this.sources.some((s) => s.id === id));
    this.sources = this.sources.filter((s) => !destroyed.includes(s.id));
    this.items = this.items.filter((i) => !destroyed.includes(i.sourceId));
    return { created, notCreated, updated, destroyed };
  }

  private setCollections(args: Record<string, unknown>) {
    const created: Record<string, { id: string }> = {};
    for (const [key, input] of Object.entries((args.create ?? {}) as Record<string, Partial<NewsCollection>>)) {
      const id = this.id("nc");
      this.collections.push({
        id,
        name: input.name ?? "",
        symbol: null,
        color: null,
        sourceIds: input.sourceIds ?? null,
        rules: input.rules ?? { any: [], all: [], exclude: [], searchIn: "titleAndContent" },
        notify: input.notify ?? false,
        position: this.collections.length,
      });
      created[key] = { id };
    }
    const updated: Record<string, null> = {};
    for (const [id, patch] of Object.entries((args.update ?? {}) as Record<string, Partial<NewsCollection>>)) {
      const collection = this.collections.find((c) => c.id === id);
      if (!collection) continue;
      Object.assign(collection, patch, { id });
      updated[id] = null;
    }
    const destroyed = ((args.destroy ?? []) as string[]).filter((id) => this.collections.some((c) => c.id === id));
    this.collections = this.collections.filter((c) => !destroyed.includes(c.id));
    return { created, notCreated: {}, updated, destroyed };
  }

  private blankSource(id: string): NewsSource {
    return {
      id,
      kind: "feed",
      matcher: null,
      url: null,
      title: null,
      feedTitle: null,
      siteUrl: null,
      iconUrl: null,
      notify: false,
      fullText: false,
      position: this.sources.length,
      folder: null,
      lastFetchAt: null,
      lastError: null,
      failures: 0,
      created: new Date().toISOString(),
    };
  }

  /** Two sources, as from a file of another reader. */
  importOpml(): { created: number; failed: number } {
    const result = this.setSources({
      create: {
        a: { url: "https://podcast.example.org/feed.xml", folder: "Import" },
        b: { url: "https://tech.example.com/feed.xml" },
      },
    });
    return { created: Object.keys(result.created).length, failed: Object.keys(result.notCreated).length };
  }
}
