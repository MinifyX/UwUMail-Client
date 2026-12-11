import { useQueries, useQuery, useQueryClient, type QueryClient } from "@tanstack/react-query";
import { useMemo } from "react";
import { create } from "zustand";
import { backend } from "@/backend/backend";
import type {
  NewsCollection,
  NewsInvocation,
  NewsItem,
  NewsItemFilter,
  NewsMatcher,
  NewsSource,
} from "@/backend/types";
import { translate } from "@/i18n";
import { queryKeys } from "@/lib/queries";
import { toast } from "@/state/toasts";
import { useUi } from "@/state/ui";
import {
  checkDestroyed,
  checkUpdated,
  createdId,
  newsCall,
  NewsError,
  newsErrorType,
  newsOne,
  proxiedPictures,
  viewFilter,
  type NewsView,
} from "./news";

/** List items carry no HTML; the reader asks for it. */
const LIST_PROPERTIES = [
  "sourceId",
  "emailId",
  "title",
  "link",
  "author",
  "publishedAt",
  "receivedAt",
  "summary",
  "imageUrl",
  "hasFullText",
  "isRead",
  "isStarred",
  "starredAt",
];
// shortcut: one page of the newest items per view; page with `position` once someone keeps thousands.
const PAGE = 300;
/** Method calls the client sends in one News request at most (the server takes 16). */
const MAX_CALLS = 16;
/** Objects one `/set` may change at most (the server's `maxObjectsInSet`). */
const MAX_SET = 500;

const keys = {
  accounts: [...queryKeys.news, "accounts"] as const,
  sources: (accountId: string) => [...queryKeys.news, accountId, "sources"] as const,
  collections: (accountId: string) => [...queryKeys.news, accountId, "collections"] as const,
  items: (accountId: string) => [...queryKeys.news, accountId, "items"] as const,
  list: (accountId: string, view: NewsView) => [...queryKeys.news, accountId, "items", "list", view] as const,
  item: (accountId: string, id: string) => [...queryKeys.news, accountId, "items", "one", id] as const,
  retention: (accountId: string) => [...queryKeys.news, accountId, "retention"] as const,
};
export const newsKeys = keys;

/** Where News is: the mailbox, the list's view and the open item. */
export const useNewsUi = create<{
  accountId: string | null;
  view: NewsView;
  itemId: string | null;
  /** The list is shown on a phone (the second level); else the sources. */
  listOpen: boolean;
  setAccount: (accountId: string) => void;
  setView: (view: NewsView) => void;
  openItem: (itemId: string | null) => void;
  setListOpen: (open: boolean) => void;
}>()((set) => ({
  accountId: null,
  view: { kind: "unread" },
  itemId: null,
  listOpen: false,
  setAccount: (accountId) => set({ accountId, view: { kind: "unread" }, itemId: null }),
  setView: (view) => set({ view, itemId: null, listOpen: true }),
  openItem: (itemId) => set({ itemId }),
  setListOpen: (listOpen) => set({ listOpen }),
}));

export function useNewsAccounts() {
  return useQuery({ queryKey: keys.accounts, queryFn: () => backend().newsAccounts() });
}

/** Whether a mailbox has News; undefined until known. */
export function useNewsAvailable(): boolean | undefined {
  const { data } = useNewsAccounts();
  return data && data.length > 0;
}

/** Whether this mailbox has News (for actions on its mail). */
export function useHasNews(accountId: string): boolean {
  const { data = [] } = useNewsAccounts();
  return data.some((account) => account.accountId === accountId);
}

/** The mailbox News shows: the chosen one while it has News, else the first. */
export function useNewsAccount(): string | null {
  const { data = [] } = useNewsAccounts();
  const chosen = useNewsUi((s) => s.accountId);
  return data.find((a) => a.accountId === chosen)?.accountId ?? data[0]?.accountId ?? null;
}

export function useNewsSources(accountId: string | null) {
  return useQuery({
    queryKey: keys.sources(accountId ?? ""),
    enabled: !!accountId,
    queryFn: async () =>
      ((await newsOne(accountId!, "NewsSource/get", { ids: null })).list as NewsSource[]).sort(
        (a, b) => a.position - b.position,
      ),
  });
}

export function useNewsCollections(accountId: string | null) {
  return useQuery({
    queryKey: keys.collections(accountId ?? ""),
    enabled: !!accountId,
    queryFn: async () =>
      ((await newsOne(accountId!, "NewsCollection/get", { ids: null })).list as NewsCollection[]).sort(
        (a, b) => a.position - b.position,
      ),
  });
}

/** The items of a view, newest first, without their HTML. */
export async function fetchItems(accountId: string, view: NewsView): Promise<NewsItem[]> {
  const query = await newsOne(accountId, "NewsItem/query", { filter: viewFilter(view), limit: PAGE });
  const ids = query.ids as string[];
  if (ids.length === 0) return [];
  const got = await newsOne(accountId, "NewsItem/get", { ids, properties: LIST_PROPERTIES });
  const byId = new Map((got.list as NewsItem[]).map((item) => [item.id, item]));
  return ids.map((id) => byId.get(id)).filter((item): item is NewsItem => !!item);
}

export function useNewsItems(accountId: string | null, view: NewsView) {
  const client = useQueryClient();
  const key = keys.list(accountId ?? "", view);
  return useQuery({
    queryKey: key,
    enabled: !!accountId,
    queryFn: async () => {
      const items = await fetchItems(accountId!, view);
      // The open item stays where it was though it was just read (Unread) or unstarred (Starred).
      const open = useNewsUi.getState().itemId;
      const kept = client.getQueryData<NewsItem[]>(key)?.find((item) => item.id === open);
      if (!kept || items.some((item) => item.id === open)) return items;
      const at = client.getQueryData<NewsItem[]>(key)!.indexOf(kept);
      return [...items.slice(0, at), kept, ...items.slice(at)];
    },
  });
}

/** Unread counts of the sidebar: every source's and collection's, and all of them. */
export function useNewsUnread(accountId: string | null) {
  const { data: sources = [] } = useNewsSources(accountId);
  const { data: collections = [] } = useNewsCollections(accountId);
  const filters: NewsItemFilter[] = [
    { isUnread: true },
    ...sources.map((source) => ({ sourceId: source.id, isUnread: true })),
    ...collections.map((collection) => ({ collectionId: collection.id, isUnread: true })),
  ];
  const { data: totals = [] } = useQuery({
    queryKey: [...keys.items(accountId ?? ""), "counts", filters.map((f) => f.sourceId ?? f.collectionId).join()],
    enabled: !!accountId,
    queryFn: async () => {
      const out: number[] = [];
      for (let at = 0; at < filters.length; at += MAX_CALLS) {
        const calls = filters
          .slice(at, at + MAX_CALLS)
          .map((filter): NewsInvocation => ["NewsItem/query", { filter, limit: 0, calculateTotal: true }]);
        out.push(...(await newsCall(accountId!, calls)).map((response) => Number(response.total ?? 0)));
      }
      return out;
    },
  });
  const count = (index: number) => totals[index] ?? 0;
  return {
    all: count(0),
    bySource: new Map(sources.map((source, index) => [source.id, count(1 + index)])),
    byCollection: new Map(collections.map((c, index) => [c.id, count(1 + sources.length + index)])),
  };
}

/** One item with its HTML. */
export function useNewsItem(accountId: string | null, itemId: string | null) {
  return useQuery({
    queryKey: keys.item(accountId ?? "", itemId ?? ""),
    enabled: !!accountId && !!itemId,
    queryFn: async () => {
      const got = await newsOne(accountId!, "NewsItem/get", {
        ids: [itemId],
        properties: [...LIST_PROPERTIES, "contentHtml", "fullTextHtml"],
      });
      const item = (got.list as NewsItem[])[0];
      if (!item) throw new NewsError("notFound");
      return item;
    },
  });
}

/** A proxied picture as a `data:` URL; null while it loads or when it can't be had. */
export function useNewsImage(accountId: string | null, url: string | null) {
  const { data } = useQuery({
    queryKey: [...queryKeys.news, "image", accountId, url],
    enabled: !!accountId && !!url?.startsWith("/jmap/image/"),
    staleTime: Infinity,
    gcTime: 10 * 60_000,
    retry: false,
    queryFn: () => backend().newsImage(accountId!, url!),
  });
  return data ?? null;
}

/** Every proxied picture of some HTML, loaded; `ready` once each one loaded or failed. */
export function useNewsPictures(accountId: string | null, html: string) {
  const urls = html ? [...new Set(proxiedPictures(html))].slice(0, 40) : [];
  const results = useQueries({
    queries: urls.map((url) => ({
      queryKey: [...queryKeys.news, "image", accountId, url],
      enabled: !!accountId,
      staleTime: Infinity,
      gcTime: 10 * 60_000,
      retry: false,
      queryFn: () => backend().newsImage(accountId!, url),
    })),
  });
  const signature = urls.map((url, index) => `${url} ${results[index]?.data ?? ""}`).join("\n");
  // The same map while nothing changed, so the reader doesn't build its frame anew on every render.
  const loaded = useMemo(
    () =>
      new Map(
        signature
          .split("\n")
          .map((line) => line.split(" ") as [string, string])
          .filter(([, data]) => data),
      ),
    [signature],
  );
  return { loaded, ready: results.every((result) => !result.isPending) };
}

/** The mail of a newsletter item here, once it is synced. */
export function useNewsEmail(accountId: string | null, emailId: string | null) {
  return useQuery({
    queryKey: [...queryKeys.news, accountId, "email", emailId],
    enabled: !!accountId && !!emailId,
    queryFn: () => backend().newsEmail(accountId!, emailId!),
  });
}

export function useNewsRetention(accountId: string) {
  return useQuery({ queryKey: keys.retention(accountId), queryFn: () => backend().newsRetention(accountId) });
}

/** What went wrong, in the reader's language. */
export function newsErrorText(error: unknown): string {
  const type = newsErrorType(error);
  const known = ["feedNotFound", "alreadyExists", "overQuota", "notFound", "connection_failed", "invalidProperties"];
  return translate(known.includes(type) ? `news.error.${type}` : "news.error.generic");
}

/** Read and starred marks at once in every list and item shown, before the server answers. */
function patchItems(client: QueryClient, accountId: string, ids: string[], patch: Partial<NewsItem>) {
  const touch = (item: NewsItem) => (ids.includes(item.id) ? { ...item, ...patch } : item);
  client.setQueriesData<NewsItem[] | NewsItem | number>({ queryKey: keys.items(accountId) }, (data) =>
    Array.isArray(data) ? data.map(touch) : data && typeof data === "object" ? touch(data) : data,
  );
}

export function useNewsActions(accountId: string | null) {
  const client = useQueryClient();
  const refresh = () => client.invalidateQueries({ queryKey: [...queryKeys.news, accountId] });
  const run = async <T>(work: (accountId: string) => Promise<T>): Promise<T | undefined> => {
    if (!accountId) return undefined;
    try {
      return await work(accountId);
    } catch (error) {
      toast(newsErrorText(error), "error");
      return undefined;
    } finally {
      void refresh();
    }
  };
  const setItems = (ids: string[], patch: Pick<Partial<NewsItem>, "isRead" | "isStarred">) => {
    if (!accountId || ids.length === 0) return Promise.resolve(undefined);
    patchItems(client, accountId, ids, patch);
    return run(async (account) => {
      const calls: NewsInvocation[] = [];
      for (let at = 0; at < ids.length; at += MAX_SET) {
        const chunk = ids.slice(at, at + MAX_SET);
        calls.push(["NewsItem/set", { update: Object.fromEntries(chunk.map((id) => [id, patch])) }]);
      }
      // shortcut: 16 × 500 items per request; ask in more requests once someone keeps more than 8,000.
      for (let at = 0; at < calls.length; at += MAX_CALLS) {
        for (const response of await newsCall(account, calls.slice(at, at + MAX_CALLS))) checkUpdated(response);
      }
      return true;
    });
  };
  return {
    setRead: (item: NewsItem, isRead: boolean) => setItems([item.id], { isRead }),
    setStarred: (item: NewsItem, isStarred: boolean) => setItems([item.id], { isStarred }),
    /** Marks the view read; the toast takes it back. */
    markAllRead: async (view: NewsView, before: Date) => {
      const filter = viewFilter(view);
      const marked = await run(
        async (account) =>
          (
            await newsOne(account, "NewsItem/markAllRead", {
              ...(filter.sourceId ? { sourceId: filter.sourceId } : {}),
              ...(filter.collectionId ? { collectionId: filter.collectionId } : {}),
              // What came in after the list was loaded stays unread.
              before: before.toISOString(),
            })
          ).markedIds as string[],
      );
      if (!marked) return;
      toast(translate("news.toast.allRead", { count: marked.length }), "success", undefined, {
        action: { label: translate("news.undo"), run: () => void setItems(marked, { isRead: false }) },
      });
    },
    /** Subscribes; a page with several feeds throws `multipleFeeds` with `details.feeds`. */
    addSource: async (input: { url: string; folder?: string | null; title?: string | null }) => {
      if (!accountId) throw new NewsError("notFound");
      try {
        return createdId(await newsOne(accountId, "NewsSource/set", { create: { s: input } }), "s");
      } finally {
        void refresh();
      }
    },
    addMailSource: (matcher: NewsMatcher, title: string | null) =>
      run(async (account) =>
        createdId(await newsOne(account, "NewsSource/set", { create: { s: { kind: "mail", matcher, title } } }), "s"),
      ),
    updateSource: (id: string, patch: Partial<Pick<NewsSource, "title" | "folder" | "notify" | "fullText">>) =>
      run(async (account) => {
        checkUpdated(await newsOne(account, "NewsSource/set", { update: { [id]: patch } }));
        return true;
      }),
    removeSource: (id: string) =>
      run(async (account) => {
        checkDestroyed(await newsOne(account, "NewsSource/set", { destroy: [id] }));
        const ui = useNewsUi.getState();
        if (ui.view.kind === "source" && ui.view.id === id) ui.setView({ kind: "all" });
        return true;
      }),
    saveCollection: (collection: Omit<NewsCollection, "id" | "position" | "symbol" | "color"> & { id?: string }) =>
      run(async (account) => {
        const { id, ...fields } = collection;
        if (id) {
          checkUpdated(await newsOne(account, "NewsCollection/set", { update: { [id]: fields } }));
          return id;
        }
        return createdId(await newsOne(account, "NewsCollection/set", { create: { c: fields } }), "c");
      }),
    removeCollection: (id: string) =>
      run(async (account) => {
        checkDestroyed(await newsOne(account, "NewsCollection/set", { destroy: [id] }));
        const ui = useNewsUi.getState();
        if (ui.view.kind === "collection" && ui.view.id === id) ui.setView({ kind: "all" });
        return true;
      }),
  };
}

/** The ways a mail could become a News source, narrowest first. */
export async function suggestMailSources(accountId: string, emailId: string) {
  const response = await newsOne(accountId, "NewsSource/suggest", { emailId });
  return response.matchers as (NewsMatcher & { sourceId: string | null })[];
}

/** Opens what a News notification is about: one item, or the list of its source or collection. */
export function openNewsTarget(target: {
  accountId: string;
  itemId?: string;
  sourceId?: string;
  collectionId?: string;
}) {
  const news = useNewsUi.getState();
  const ui = useUi.getState();
  ui.closeSettings();
  ui.setSection("news");
  news.setAccount(target.accountId);
  if (target.collectionId) news.setView({ kind: "collection", id: target.collectionId });
  else if (target.sourceId) news.setView({ kind: "source", id: target.sourceId });
  else news.setView({ kind: "unread" });
  if (target.itemId) news.openItem(target.itemId);
}

/** Saves the retention; the query takes the new value. */
export async function saveNewsRetention(client: QueryClient, accountId: string, days: number) {
  await backend().setNewsRetention(accountId, days);
  client.setQueryData(keys.retention(accountId), days);
}
