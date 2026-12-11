import { backend, BackendError } from "@/backend/backend";
import type { NewsInvocation, NewsItem, NewsItemFilter, NewsSource } from "@/backend/types";

/** What the list shows: everything, unread, starred, one source or one collection. */
export type NewsView =
  | { kind: "all" }
  | { kind: "unread" }
  | { kind: "starred" }
  | { kind: "source"; id: string }
  | { kind: "collection"; id: string };

/** A JMAP error a News method answered with (`type`, e.g. `notFound`), or a refused create. */
export class NewsError extends Error {
  constructor(
    readonly type: string,
    readonly details: Record<string, unknown> = {},
  ) {
    super(typeof details.description === "string" ? details.description : type);
  }
}

/** Runs News methods in one request; an `error` answer throws. */
export async function newsCall(accountId: string, calls: NewsInvocation[]): Promise<Record<string, unknown>[]> {
  const responses = await backend().newsCall(accountId, calls);
  return responses.map(([name, args]) => {
    if (name === "error") throw new NewsError(String(args.type ?? "serverFail"), args);
    return args;
  });
}

/** One method, its answer. */
export async function newsOne(accountId: string, name: string, args: Record<string, unknown> = {}) {
  const [response] = await newsCall(accountId, [[name, args]]);
  if (!response) throw new NewsError("serverFail");
  return response;
}

/** The first `notCreated` of a `/set` answer as an error, else the id the server gave `key`. */
export function createdId(response: Record<string, unknown>, key: string): string {
  const refused = (response.notCreated as Record<string, Record<string, unknown>> | undefined)?.[key];
  if (refused) throw new NewsError(String(refused.type ?? "invalidProperties"), refused);
  const created = (response.created as Record<string, { id: string }> | undefined)?.[key];
  if (!created) throw new NewsError("serverFail");
  return created.id;
}

/** The answer's `notUpdated` as an error. */
export function checkUpdated(response: Record<string, unknown>) {
  const refused = Object.values((response.notUpdated ?? {}) as Record<string, Record<string, unknown>>)[0];
  if (refused) throw new NewsError(String(refused.type ?? "invalidProperties"), refused);
}

/** The answer's `notDestroyed` as an error. */
export function checkDestroyed(response: Record<string, unknown>) {
  const refused = Object.values((response.notDestroyed ?? {}) as Record<string, Record<string, unknown>>)[0];
  if (refused) throw new NewsError(String(refused.type ?? "notFound"), refused);
}

export function viewFilter(view: NewsView): NewsItemFilter {
  switch (view.kind) {
    case "unread":
      return { isUnread: true };
    case "starred":
      return { isStarred: true };
    case "source":
      return { sourceId: view.id };
    case "collection":
      return { collectionId: view.id };
    default:
      return {};
  }
}

export const sameView = (a: NewsView, b: NewsView) =>
  a.kind === b.kind && ("id" in a ? a.id : null) === ("id" in b ? b.id : null);

export const sourceName = (source: Pick<NewsSource, "title" | "feedTitle" | "url" | "matcher">) =>
  source.title || source.feedTitle || source.matcher?.value || source.url || "";

/** Sources without a folder first, then each folder (by name) with its sources; each in their order. */
export function groupSources(sources: NewsSource[]): { folder: string | null; sources: NewsSource[] }[] {
  const sorted = [...sources].sort((a, b) => a.position - b.position);
  const folders = [...new Set(sorted.map((s) => s.folder).filter((f): f is string => !!f))].sort((a, b) =>
    a.localeCompare(b),
  );
  const loose = sorted.filter((s) => !s.folder);
  return [
    ...(loose.length > 0 ? [{ folder: null, sources: loose }] : []),
    ...folders.map((folder) => ({ folder, sources: sorted.filter((s) => s.folder === folder) })),
  ];
}

export const itemDate = (item: Pick<NewsItem, "publishedAt" | "receivedAt">) => item.publishedAt ?? item.receivedAt;

/** Words typed with commas or new lines, as a collection keeps them. */
export const splitWords = (text: string) =>
  text
    .split(/[,\n]/)
    .map((word) => word.trim())
    .filter(Boolean);

/** Whether the error is one a News method answered with (else the app or the connection failed). */
export const newsErrorType = (error: unknown) =>
  error instanceof NewsError ? error.type : error instanceof BackendError ? error.code : "internal";

/** The `src` of every `<img>` in News HTML that the server proxies (`/jmap/image/…`). */
export function proxiedPictures(html: string): string[] {
  const doc = new DOMParser().parseFromString(html, "text/html");
  return [...doc.querySelectorAll("img")]
    .map((img) => img.getAttribute("src") ?? "")
    .filter((src) => src.startsWith("/jmap/image/"));
}

/**
 * The HTML with proxied pictures as the `data:` URLs loaded for them; pictures with any other
 * address (or not loaded) go, so nothing in it reaches out on its own.
 */
export function withPictures(html: string, loaded: ReadonlyMap<string, string>): string {
  const doc = new DOMParser().parseFromString(html, "text/html");
  for (const img of doc.querySelectorAll("img")) {
    const src = img.getAttribute("src") ?? "";
    const data = loaded.get(src);
    if (data) img.setAttribute("src", data);
    else if (!src.startsWith("data:")) img.remove();
    img.removeAttribute("srcset");
    // A wide picture would make the mail frame shrink the whole article to fit; it shrinks itself.
    img.style.maxWidth = "100%";
    img.style.height = "auto";
  }
  for (const source of doc.querySelectorAll("picture source, video, audio")) source.remove();
  return doc.body.innerHTML;
}

/** The item's link if it is a web address with a host (like open_link checks), else null: feeds pick their links. */
export function webLink(link: string | null | undefined): string | null {
  if (!link) return null;
  try {
    const url = new URL(link);
    return (url.protocol === "https:" || url.protocol === "http:") && url.hostname ? url.href : null;
  } catch {
    return null;
  }
}
