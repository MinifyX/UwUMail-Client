import { describe, expect, it } from "vitest";
import { matchesRules } from "@/lib/newsRules";
import { DemoNews, demoNewsPicture } from "./demo-news";

const letter = {
  id: "m1",
  subject: "Neues aus der Backstube",
  from: "hallo@kaffeekuchen.example",
  snippet: "",
  date: "2026-12-01T08:00:00Z",
};
const noMail = () => null;
/** One call's answer. */
const ask = (news: DemoNews, name: string, args: Record<string, unknown> = {}) => news.call([[name, args]], noMail)[0]!;

describe("collection rules", () => {
  const rules = { any: [], all: [], exclude: [], searchIn: "titleAndContent" as const };
  it("ignore case and accents, and exclude wins", () => {
    const item = { title: "Café-Tipps für Linux", summary: "Rust inside" };
    expect(matchesRules(item, { ...rules, any: ["cafe"] })).toBe(true);
    expect(matchesRules(item, { ...rules, all: ["linux", "RUST"] })).toBe(true);
    expect(matchesRules(item, { ...rules, any: ["linux"], exclude: ["tipps"] })).toBe(false);
    expect(matchesRules(item, { ...rules, any: ["rust"], searchIn: "title" })).toBe(false);
    expect(matchesRules(item, rules)).toBe(true);
  });
});

describe("DemoNews", () => {
  it("answers query, get and markAllRead like a server, with ids to undo", () => {
    const news = new DemoNews("a1", letter);
    const [, query] = ask(news, "NewsItem/query", { filter: { isUnread: true } });
    const ids = query.ids as string[];
    expect(ids.length).toBeGreaterThan(0);
    const [, marked] = ask(news, "NewsItem/markAllRead", {});
    expect((marked.markedIds as string[]).sort()).toEqual([...ids].sort());
    const [, after] = ask(news, "NewsItem/query", { filter: { isUnread: true } });
    expect(after.ids).toEqual([]);
  });

  it("keeps HTML out of the list unless asked for, and has a newsletter item", () => {
    const news = new DemoNews("a1", letter);
    const [, got] = ask(news, "NewsItem/get", { ids: ["ni1", "ni99"] });
    const list = got.list as { contentHtml?: string; emailId: string | null }[];
    expect(list.every((item) => item.contentHtml === undefined)).toBe(true);
    expect(list.some((item) => item.emailId === "m1")).toBe(true);
  });

  it("offers several feeds of a page, refuses doubles and refuses other methods", () => {
    const news = new DemoNews("a1", null);
    const [, page] = ask(news, "NewsSource/set", { create: { k: { url: "https://cats.blog.example/" } } });
    expect((page.notCreated as Record<string, { type: string }>).k?.type).toBe("multipleFeeds");
    const [, twice] = ask(news, "NewsSource/set", { create: { k: { url: "https://tech.example.com/feed.xml" } } });
    expect((twice.notCreated as Record<string, { type: string }>).k?.type).toBe("alreadyExists");
    expect(ask(news, "Email/get")[0]).toBe("error");
  });

  it("works out collections when asked", () => {
    const news = new DemoNews("a1", null);
    const [, query] = ask(news, "NewsItem/query", { filter: { collectionId: "nc1" }, calculateTotal: true });
    expect(query.total).toBeGreaterThan(0);
    // Like the server: no total unless asked for.
    expect(ask(news, "NewsItem/query", { filter: { collectionId: "nc1" } })[1].total).toBeUndefined();
  });

  it("draws pictures instead of loading them", () => {
    expect(demoNewsPicture("/jmap/image/a1?url=https%3A%2F%2Fcats.example.net%2Ffavicon.ico")).toMatch(
      /^data:image\/svg\+xml;base64,/,
    );
  });
});
