import { useQueryClient } from "@tanstack/react-query";
import { backend } from "@/backend/backend";
import type { Message } from "@/backend/types";
import { translate } from "@/i18n";
import { messagesOfThreads, useMessageActions, withMail } from "@/lib/queries";
import { toast } from "@/state/toasts";
import { moveBack, rememberUndo } from "@/state/undo";
import { useUi } from "@/state/ui";
import { requestSnooze, useSnooze } from "./snooze";

const ids = (messages: Message[]) => messages.map((message) => message.id);

/** Opens "Move to…" for these messages; `onMoved` runs once they moved. */
export function requestMove(messages: Message[], onMoved?: () => void) {
  if (messages.length === 0) return;
  useUi.getState().openMove({
    messageIds: ids(messages),
    accountIds: [...new Set(messages.map((message) => message.accountId))],
    onMoved,
  });
}

/** Blocks an address or @domain, on the account's UwUMail server where there is one, and puts these messages into junk, with undo. */
export async function blockSender(entry: string, accountId: string, messageIds: string[], refresh: () => unknown) {
  try {
    const blocked = await backend().blockSender(entry, accountId);
    const moved = await backend().markSpam(messageIds, true);
    const undo = () => {
      void backend()
        .unblockSender(blocked)
        .then(() => moveBack(moved))
        .then(() => toast(translate("toast.unblocked", { entry: blocked.entry })))
        .catch((error: unknown) => toast(error instanceof Error ? error.message : String(error), "error"))
        .finally(() => void refresh());
    };
    rememberUndo(undo);
    const text = blocked.serverId ? "toast.blockedOnServer" : "toast.blocked";
    toast(translate(text, { entry: blocked.entry }), "success", undefined, {
      duration: 8000,
      action: { label: translate("toast.undo"), run: undo },
    });
  } catch (error) {
    toast(error instanceof Error ? error.message : String(error), "error");
  } finally {
    await refresh();
  }
}

/** Actions on several conversations of the list at once. */
export function useSelectionActions() {
  const client = useQueryClient();
  const actions = useMessageActions();
  const snoozing = useSnooze();

  const messagesOf = (threadIds: string[]) => messagesOfThreads(client, threadIds);
  const withMessages = <T>(threadIds: string[], act: (messages: Message[]) => T) =>
    withMail(client, messagesOf(threadIds), act);

  return {
    /** Throws when they can't be loaded; the actions below say so themselves. */
    messagesOf,
    archive: (threadIds: string[]) => withMessages(threadIds, (messages) => actions.archive(ids(messages))),
    trash: (threadIds: string[]) => actions.trash(messagesOf(threadIds), { threadIds }),
    spam: (threadIds: string[], spam: boolean) =>
      withMessages(threadIds, (messages) => actions.spam(ids(messages), spam)),
    read: (threadIds: string[], seen: boolean) =>
      withMessages(threadIds, (messages) => actions.setFlags(ids(messages), { seen })),
    flag: (threadIds: string[], flagged: boolean) =>
      withMessages(threadIds, (messages) => actions.setFlags(ids(messages), { flagged })),
    move: (threadIds: string[], onMoved?: () => void) =>
      withMessages(threadIds, (messages) => requestMove(messages, onMoved)),
    snooze: (threadIds: string[], onSnoozed?: () => void) =>
      withMessages(threadIds, (messages) => requestSnooze(messages, onSnoozed)),
    unsnooze: (threadIds: string[]) => withMessages(threadIds, (messages) => snoozing.unsnooze(messages, threadIds)),
  };
}
