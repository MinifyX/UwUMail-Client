import { useQueryClient } from "@tanstack/react-query";
import type { Message, ThreadSummary } from "@/backend/types";
import { messagesOfThreads, useMessageActions, withMail } from "@/lib/queries";
import type { SwipeAction } from "@/state/settings";
import { requestSnooze } from "../mail/snooze";

/** Swipe and selection actions work on whole conversations, so they first look up the messages. */
export function useThreadActions() {
  const client = useQueryClient();
  const actions = useMessageActions();

  const act = async (
    action: Exclude<SwipeAction, "none" | "trash">,
    threads: ThreadSummary[],
    messages: Message[],
    inJunk: boolean,
  ) => {
    const ids = messages.map((message) => message.id);
    switch (action) {
      case "read": {
        const anyUnread = threads.some((thread) => thread.unreadCount > 0);
        if (anyUnread) return actions.setFlags(ids, { seen: true });
        // Marking unread only needs the newest message of each conversation.
        // Asked per row (from the cache): a row's id isn't its messages' threadId without conversations.
        const each = await Promise.all(threads.map((thread) => messagesOfThreads(client, [thread.id])));
        return actions.setFlags(
          each.flatMap((list) => list.slice(-1).map((message) => message.id)),
          { seen: false },
        );
      }
      case "flag": {
        const allFlagged = threads.every((thread) => thread.flagged);
        return actions.setFlags(ids, { flagged: !allFlagged });
      }
      case "archive":
        return actions.archive(ids);
      case "spam":
        return actions.spam(ids, !inJunk);
      case "snooze":
        return requestSnooze(messages);
    }
  };

  /** `inJunk`: the threads lie in junk, so "spam" takes them back out. */
  const run = (action: Exclude<SwipeAction, "none">, threads: ThreadSummary[], inJunk = false) => {
    // The rows leave at once; their messages load behind it.
    const threadIds = threads.map((thread) => thread.id);
    const loading = messagesOfThreads(client, threadIds);
    if (action === "trash") return actions.trash(loading, { threadIds });
    return withMail(client, loading, (messages) => act(action, threads, messages, inJunk));
  };

  return { run };
}
