import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useMemo, useState } from "react";
import { backend } from "@/backend/backend";
import type { FeedAccount, FeedArticle, FeedEntriesQuery, FeedEntry, FeedTree } from "@/backend/types";
import { translate } from "@/i18n";
import { queryKeys } from "@/lib/queries";
import { toast } from "@/state/toasts";
import type { FeedView } from "@/state/ui";

/** The Miniflux server this device reads from, if one is connected. */
export function useFeedAccount() {
  const { data, isPending } = useQuery({ queryKey: queryKeys.feedAccounts, queryFn: () => backend().feedAccounts() });
  return { account: data?.[0] as FeedAccount | undefined, loading: isPending };
}

/** Categories, feeds and unread counts of the sidebar. */
export function useFeedTree(accountId: string | undefined) {
  return useQuery({
    queryKey: queryKeys.feedTree(accountId ?? ""),
    queryFn: () => backend().feedTree(accountId ?? ""),
    enabled: Boolean(accountId),
    // The tree only changes when something is marked; a minute of reuse saves a round trip on
    // every view switch.
    staleTime: 60_000,
  });
}

/** The articles of one view, filtered and ordered by the two switches above the list. */
export function useFeedEntries(
  accountId: string | undefined,
  view: FeedView,
  options: { search: string; unreadOnly: boolean; oldestFirst: boolean; limit?: number },
) {
  const query: FeedEntriesQuery = {
    // Bookmarks are a list of their own: the unread switch would hide half of them.
    read: view.kind === "starred" || !options.unreadOnly ? undefined : "unread",
    sort: options.oldestFirst ? "oldest" : "newest",
    starred: view.kind === "starred",
    feedId: view.kind === "feed" ? view.id : undefined,
    categoryId: view.kind === "category" ? view.id : undefined,
    search: options.search.trim() || undefined,
    limit: options.limit ?? 200,
  };
  return useQuery({
    queryKey: queryKeys.feedEntries(accountId ?? "", query),
    queryFn: () => backend().feedEntries(accountId ?? "", query),
    enabled: Boolean(accountId),
    // The list is a background refresh: a server that can't be reached keeps what is here and
    // must not throw a toast over the article being read.
    retry: false,
    throwOnError: false,
    meta: { silent: true },
  });
}

/**
 * A view's articles with the pages fetched so far. Paging uses a cursor (the last article shown),
 * so the tenth page costs what the first did — the old growing LIMIT stopped at 500.
 */
export function useFeedPages(
  accountId: string | undefined,
  view: FeedView,
  options: { search: string; unreadOnly: boolean; oldestFirst: boolean },
) {
  const base = useFeedEntries(accountId, view, { ...options, limit: 100 });
  const key = `${accountId}|${view.kind}|${"id" in view ? view.id : ""}|${options.search}|${options.unreadOnly}|${options.oldestFirst}`;
  // The pages fetched beyond the first, tagged with the view they belong to: another view (or
  // another filter) simply doesn't match, so it starts at its own first page without an effect.
  const [pages, setPages] = useState<{ key: string; items: FeedEntry[]; exhausted: boolean }>({
    key,
    items: [],
    exhausted: false,
  });
  const extra = pages.key === key ? pages.items : [];
  const exhausted = pages.key === key && pages.exhausted;
  const entries = useMemo(() => [...(base.data?.entries ?? []), ...extra], [base.data, extra]);
  const [loading, setLoading] = useState(false);

  const more = async () => {
    const last = entries[entries.length - 1];
    if (!accountId || loading || exhausted || !last) return;
    setLoading(true);
    try {
      const page = await backend().feedEntries(accountId, {
        read: view.kind === "starred" || !options.unreadOnly ? undefined : "unread",
        sort: options.oldestFirst ? "oldest" : "newest",
        starred: view.kind === "starred",
        feedId: view.kind === "feed" ? view.id : undefined,
        categoryId: view.kind === "category" ? view.id : undefined,
        search: options.search.trim() || undefined,
        before: { publishedAt: last.publishedAt, id: last.id },
        limit: 100,
      });
      const known = new Set(entries.map((entry) => entry.id));
      const fresh = page.entries.filter((entry) => !known.has(entry.id));
      setPages({ key, items: [...extra, ...fresh], exhausted: fresh.length === 0 });
    } finally {
      setLoading(false);
    }
  };

  return { ...base, entries, loaded: entries.length, more, loadingMore: loading, exhausted };
}

/** One article's body, fetched the first time it is read. */
export function useFeedArticle(accountId: string | undefined, entryId: number | null) {
  return useQuery({
    queryKey: queryKeys.feedArticle(accountId ?? "", entryId ?? 0),
    queryFn: () => backend().feedOpen(accountId ?? "", entryId ?? 0),
    enabled: Boolean(accountId) && entryId !== null,
    staleTime: Number.POSITIVE_INFINITY,
  });
}

/** Everything that changes feeds on the server, with the cache kept in step. */
export function useFeedActions() {
  const client = useQueryClient();
  const refresh = () => {
    void client.invalidateQueries({ queryKey: queryKeys.feedAccounts });
    void client.invalidateQueries({ queryKey: ["feedTree"] });
    void client.invalidateQueries({ queryKey: ["feedEntries"] });
    // The counts came from the server a moment ago: ask again rather than trust the cache.
    void client.refetchQueries({ queryKey: ["feedTree"], type: "active" });
  };
  const sync = useMutation({
    mutationFn: (accountId: string) => backend().feedSync(accountId),
    onSuccess: (tree: FeedTree) => {
      client.setQueryData(queryKeys.feedTree(tree.account.id), tree);
      refresh();
    },
    onError: (error: Error) => toast(error.message, "error"),
  });
  const mark = useMutation({
    mutationFn: (change: { ids: number[]; read?: boolean; starred?: boolean; accountId: string }) =>
      backend().feedMark(change.accountId, change.ids, { read: change.read, starred: change.starred }),
    // What was read stays where it is, only greyed: the list is not fetched again, the way the
    // reader people know it works. Only the counts beside it follow.
    onSuccess: (_answer, change) => {
      const ids = new Set(change.ids);
      client.setQueriesData<{ total: number; entries: { id: number; seen: boolean; starred: boolean }[] }>(
        { queryKey: ["feedEntries"] },
        (current) => {
          if (!current) return current;
          return {
            ...current,
            entries: current.entries.map((entry) => {
              if (!ids.has(entry.id)) return entry;
              return {
                ...entry,
                seen: change.read ?? entry.seen,
                starred: change.starred ?? entry.starred,
              };
            }),
          };
        },
      );
      // One article is what opening it does; saying "1 article marked read" every time is noise.
      if (change.read && change.ids.length > 1) {
        toast(translate("feeds.markedRead", { count: change.ids.length }), "success");
      }
      if (change.starred !== undefined) {
        // The open article has its own cache entry and is not refetched; without this the star
        // would keep the state it had when the article was opened.
        client.setQueriesData<{ id: number; starred: boolean }>({ queryKey: ["feedArticle"] }, (current) =>
          current && ids.has(current.id) ? { ...current, starred: change.starred! } : current,
        );
      }
      void client.refetchQueries({ queryKey: ["feedTree"], type: "active" });
      void client.invalidateQueries({ queryKey: queryKeys.feedAccounts });
    },
    // The server refused it: take the change back, or this device would keep a mark the server
    // doesn't have.
    onError: (error: Error, change) => {
      const ids = new Set(change.ids);
      client.setQueriesData<{ total: number; entries: { id: number; seen: boolean; starred: boolean }[] }>(
        { queryKey: ["feedEntries"] },
        (current) => {
          if (!current) return current;
          return {
            ...current,
            entries: current.entries.map((entry) =>
              ids.has(entry.id)
                ? {
                    ...entry,
                    seen: change.read === undefined ? entry.seen : !change.read,
                    starred: change.starred === undefined ? entry.starred : !change.starred,
                  }
                : entry,
            ),
          };
        },
      );
      toast(error.message, "error");
    },
  });
  const markAll = useMutation({
    mutationFn: (scope: { accountId: string; feedId?: number; categoryId?: number }) =>
      backend().feedMarkAll(scope.accountId, { feedId: scope.feedId, categoryId: scope.categoryId }),
    onSuccess: (count: number) => {
      toast(translate("feeds.markedAllRead", { count }), "success");
      refresh();
    },
    onError: (error: Error) => toast(error.message, "error"),
  });
  const refreshFeeds = useMutation({
    mutationFn: (accountId: string) => backend().feedRefresh(accountId),
    onSuccess: () => toast(translate("feeds.refreshing"), "success"),
    onError: (error: Error) => toast(error.message, "error"),
  });
  const connect = useMutation({
    mutationFn: (input: { baseUrl: string; token: string }) => backend().feedAddAccount(input.baseUrl, input.token),
    onSuccess: () => refresh(),
    onError: (error: Error) => toast(error.message, "error"),
  });
  const rename = useMutation({
    mutationFn: (change: { accountId: string; name: string }) =>
      backend().feedRenameAccount(change.accountId, change.name),
    onSuccess: refresh,
    onError: (error: Error) => toast(error.message, "error"),
  });
  const forget = useMutation({
    mutationFn: (accountId: string) => backend().feedRemoveAccount(accountId),
    onSuccess: () => refresh(),
    onError: (error: Error) => toast(error.message, "error"),
  });
  return { sync, mark, markAll, refreshFeeds, connect, forget, rename, refresh };
}

/** What the header of the list calls the view it shows. */
export function feedViewTitle(view: FeedView): string {
  switch (view.kind) {
    case "unread":
      return "feeds.unread";
    case "starred":
      return "feeds.starred";
    case "all":
      return "feeds.all";
    default:
      return view.title;
  }
}

/** The title of an article, or what a just-deleted one leaves behind. */
export function articleTitle(article: FeedArticle | undefined): string {
  return article?.title ?? "";
}

// The lists here read from the local cache first: the engine fetches a page for the opened view
// when it holds fewer articles than the server counts.

// Release 26.12.39: the desktop build has to run on this commit for the release
// workflow to find it (it only accepts a push build of the same sha).
