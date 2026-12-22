import type { InfiniteData, QueryClient } from "@tanstack/react-query";
import type { FlagChange, Folder, Message, ThreadDetail, ThreadPage, ThreadSummary } from "@/backend/types";

// Instant feedback: the lists change in the query cache right away and the action runs behind it.
// Whatever happens, the caller refetches afterwards, which puts back a row whose action failed.

const THREADS = ["threads"] as const;
const THREAD = ["thread"] as const;
const FOLDERS = ["folders"] as const;

type Lists = InfiniteData<ThreadPage> | undefined;

function patchLists(client: QueryClient, patch: (thread: ThreadSummary) => ThreadSummary | null) {
  // A list that's loading now would bring the row back from before the action.
  void client.cancelQueries({ queryKey: THREADS });
  client.setQueriesData<Lists>({ queryKey: THREADS }, (data) =>
    data
      ? {
          ...data,
          pages: data.pages.map((page) => ({
            ...page,
            threads: page.threads.flatMap((thread) => {
              const next = patch(thread);
              return next ? [next] : [];
            }),
          })),
        }
      : data,
  );
}

/** Message id → its thread id, from the conversations the app has open or loaded. */
function threadsOf(client: QueryClient, ids: string[]): Map<string, number> {
  const wanted = new Set(ids);
  const counts = new Map<string, number>();
  const seen = new Set<string>();
  for (const [, detail] of client.getQueriesData<ThreadDetail>({ queryKey: THREAD })) {
    for (const message of detail?.messages ?? []) {
      if (!wanted.has(message.id) || seen.has(message.id)) continue;
      seen.add(message.id);
      counts.set(message.threadId, (counts.get(message.threadId) ?? 0) + 1);
    }
  }
  return counts;
}

/** Takes whole conversations out of every list at once (moved, archived, trashed, spam). */
export function hideThreads(client: QueryClient, threadIds: string[]) {
  const gone = new Set(threadIds);
  patchLists(client, (thread) => (gone.has(thread.id) ? null : thread));
}

/**
 * Messages leave their lists: a conversation goes when all of its messages go, else it counts one
 * less. Messages whose conversation the app doesn't know wait for the refetch.
 */
export function hideMessages(client: QueryClient, ids: string[]) {
  const moved = threadsOf(client, ids);
  if (moved.size === 0) return;
  patchLists(client, (thread) => {
    const count = moved.get(thread.id);
    if (!count) return thread;
    return count >= thread.messageCount ? null : { ...thread, messageCount: thread.messageCount - count };
  });
}

/** The folders count mail that leaves them at once: fewer in all, fewer unread. The refetch brings the true numbers. */
export function countOut(client: QueryClient, messages: Pick<Message, "folderId" | "flags">[]) {
  void client.cancelQueries({ queryKey: FOLDERS });
  client.setQueryData<Folder[]>(FOLDERS, (folders) =>
    folders?.map((folder) => {
      const here = messages.filter((message) => message.folderId === folder.id);
      if (here.length === 0) return folder;
      const unread = here.filter((message) => !message.flags.seen).length;
      return { ...folder, total: Math.max(0, folder.total - here.length), unread: Math.max(0, folder.unread - unread) };
    }),
  );
}

/** Read and flagged show at once, on the lists' rows and in the open conversation. */
export function applyFlags(
  client: QueryClient,
  ids: string[],
  change: FlagChange & { keywords?: Record<string, boolean> },
) {
  // The webmail's FlagChange carries keywords too (this file is the same in both apps).
  const { keywords, ...flags } = change;
  if (keywords) applyKeywords(client, ids, keywords);
  if (flags.seen === undefined && flags.flagged === undefined) return;
  const changed = new Set(ids);
  const threads = threadsOf(client, ids);
  void client.cancelQueries({ queryKey: THREAD });
  client.setQueriesData<ThreadDetail>({ queryKey: THREAD }, (detail) =>
    detail && detail.messages.some((message) => changed.has(message.id))
      ? {
          ...detail,
          messages: detail.messages.map((message) =>
            changed.has(message.id) ? { ...message, flags: { ...message.flags, ...flags } } : message,
          ),
        }
      : detail,
  );
  if (threads.size === 0) return;
  patchLists(client, (thread) => {
    const count = threads.get(thread.id);
    if (!count) return thread;
    const unreadCount =
      flags.seen === true
        ? Math.max(0, thread.unreadCount - count)
        : flags.seen === false
          ? Math.min(thread.messageCount, thread.unreadCount + count)
          : thread.unreadCount;
    return { ...thread, unreadCount, flagged: flags.flagged ?? thread.flagged };
  });
}

/** Labels (keywords) show at once on the open conversation and on the lists' rows. */
export function applyKeywords(client: QueryClient, ids: string[], changes: Record<string, boolean>) {
  const changed = new Set(ids);
  const threads = threadsOf(client, ids);
  const apply = (keywords: string[] = []) => {
    const next = new Set(keywords);
    for (const [keyword, on] of Object.entries(changes)) {
      if (on) next.add(keyword.toLowerCase());
      else next.delete(keyword.toLowerCase());
    }
    return [...next];
  };
  void client.cancelQueries({ queryKey: THREAD });
  client.setQueriesData<ThreadDetail>({ queryKey: THREAD }, (detail) =>
    detail && detail.messages.some((message) => changed.has(message.id))
      ? {
          ...detail,
          messages: detail.messages.map((message) =>
            changed.has(message.id) ? { ...message, keywords: apply(message.keywords) } : message,
          ),
        }
      : detail,
  );
  // Only additions are sure for a whole row; a removal may leave the label on another message.
  const added = Object.entries(changes).filter(([, on]) => on);
  if (threads.size === 0 || added.length === 0) return;
  patchLists(client, (thread) =>
    threads.has(thread.id)
      ? {
          ...thread,
          keywords: [...new Set([...(thread.keywords ?? []), ...added.map(([k]) => k.toLowerCase())])],
        }
      : thread,
  );
}
