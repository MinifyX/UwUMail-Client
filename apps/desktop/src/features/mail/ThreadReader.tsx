import clsx from "clsx";
import { Button, EmptyState, IconButton, ICONS } from "@uwusuite/design";
import { useEffect, useMemo, useState } from "react";
import type { Message } from "@/backend/types";
import { SiaoUScene } from "@/components/siaou/scenes";
import { useT } from "@/i18n";
import { inTrash, useAccounts, useFolders, useMessageActions, useThread } from "@/lib/queries";
import { isLocalAccount } from "@/lib/localAccount";
import { isReadOnly } from "@/state/sharedMailboxes";
import { useUi } from "@/state/ui";
import { ThreadAssistButton, ThreadSummary } from "../assist/ReaderAssist";
import { AssistForAccount } from "../assist/useAssist";
import { MessageView } from "./MessageView";
import { requestMove } from "./selection";
import { requestSnooze, someSnoozed, useSnooze } from "./snooze";
import { useVerificationCodes } from "../verification/useVerificationCodes";
import { ReaderCodeHint } from "../verification/VerificationCodeBar";
import { useSiaoUOnOpen } from "./siaouOnOpen";

interface ThreadReaderProps {
  variant: "simple" | "pro";
  className?: string;
}

/** Messages that start expanded: the newest one plus every unread one. */
function initiallyExpanded(messages: Message[]) {
  const ids = new Set(messages.filter((m) => !m.flags.seen).map((m) => m.id));
  const last = messages[messages.length - 1];
  if (last) ids.add(last.id);
  return ids;
}

export function ThreadReader({ variant, className }: ThreadReaderProps) {
  const { t } = useT();
  const threadId = useUi((s) => s.selectedThreadId);
  const selectThread = useUi((s) => s.selectThread);
  const openCompose = useUi((s) => s.openCompose);
  const { data, isPending, isError, refetch, isRefetching } = useThread(threadId);
  const { data: accounts = [] } = useAccounts();
  const { data: folders = [] } = useFolders();
  const actions = useMessageActions();
  const { unsnooze } = useSnooze();
  const messages = data?.messages;
  const codes = useVerificationCodes();
  const loadedThreadId = data?.thread.id;
  useSiaoUOnOpen(data);

  // Snapshot per thread: marking messages as read must not collapse them again.
  const initial = useMemo(
    () => (messages ? initiallyExpanded(messages) : new Set<string>()),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [loadedThreadId],
  );
  const [opened, setOpened] = useState<{ threadId: string; ids: Set<string> } | null>(null);
  const expanded = opened && opened.threadId === loadedThreadId ? opened.ids : initial;
  const expand = (ids: string[]) => {
    if (loadedThreadId) setOpened({ threadId: loadedThreadId, ids: new Set([...expanded, ...ids]) });
  };
  // Whether every mail of the conversation is open, for the all-or-nothing toggle.
  const allExpanded = messages !== undefined && messages.length > 0 && messages.every((m) => expanded.has(m.id));
  const toggleAll = () => {
    if (!loadedThreadId || !messages || messages.length === 0) return;
    const ids = allExpanded
      ? // Fold everything but the newest, so the conversation never looks empty.
        new Set([messages[messages.length - 1]!.id])
      : new Set(messages.map((message) => message.id));
    setOpened({ threadId: loadedThreadId, ids });
  };

  /** Puts mail back into its one-line form; the conversation keeps at least one open. */
  const collapse = (ids: string[]) => {
    if (!loadedThreadId) return;
    const next = new Set(expanded);
    for (const id of ids) next.delete(id);
    if (next.size === 0 && messages?.[0]) next.add(messages[messages.length - 1]!.id);
    setOpened({ threadId: loadedThreadId, ids: next });
  };

  useEffect(() => {
    if (!messages) return;
    // A read-only shared mailbox keeps its own read state.
    const unseen = messages.filter((m) => !m.flags.seen && !isReadOnly(accounts, m.accountId)).map((m) => m.id);
    if (unseen.length > 0) void actions.setFlags(unseen, { seen: true });
    // Only when a different thread finished loading, not on every refetch.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [loadedThreadId]);

  if (!threadId) {
    return (
      <section className={clsx("flex h-full items-center justify-center bg-canvas", className)}>
        <EmptyState
          art={<SiaoUScene name="pick" />}
          compact={variant === "pro"}
          title={t("reader.empty.title")}
          body={t("reader.empty.body")}
        />
      </section>
    );
  }

  if (isError && !data) {
    return (
      <section className={clsx("flex h-full items-center justify-center bg-canvas", className)}>
        <EmptyState
          art={<SiaoUScene name="loadError" />}
          compact={variant === "pro"}
          title={t("reader.error.title")}
          body={t("reader.error.body")}
          action={
            <Button icon={ICONS.refresh} busy={isRefetching} onClick={() => void refetch()}>
              {t("reader.error.retry")}
            </Button>
          }
        />
      </section>
    );
  }

  if (isPending || !data) {
    return (
      <section className={clsx("flex h-full items-center justify-center bg-canvas text-[13px] text-muted", className)}>
        {t("reader.loading")}
      </section>
    );
  }

  const all = data.messages;
  const latest = all[all.length - 1]!;
  const ids = all.map((m) => m.id);
  const flagged = data.thread.flagged;
  const hiddenCount = all.filter((m) => !expanded.has(m.id)).length;
  const inJunk = all.every((m) => folders.find((f) => f.id === m.folderId)?.role === "junk");
  const trashed = inTrash(all, folders);
  const readOnly = isReadOnly(accounts, latest.accountId);
  const snoozed = someSnoozed(all, folders);
  const code = codes.find((each) => each.threadId === data.thread.id || ids.includes(each.emailId));

  return (
    <section
      data-reader
      className={clsx("flex h-full min-w-0 flex-col bg-canvas", className)}
      aria-label={data.thread.subject}
    >
      <header className="flex flex-wrap items-center gap-1 border-b border-hairline bg-surface px-3 py-2">
        {variant === "simple" && (
          <IconButton icon={ICONS.back} label={t("reader.back")} onClick={() => selectThread(null)} className="mr-1" />
        )}
        <Button
          size="sm"
          variant="secondary"
          icon={ICONS.reply}
          onClick={() => openCompose({ mode: "reply", source: latest })}
        >
          {t("reader.reply")}
        </Button>
        <Button
          size="sm"
          variant="ghost"
          icon={ICONS.replyAll}
          aria-label={t("reader.replyAll")}
          title={t("reader.replyAll")}
          onClick={() => openCompose({ mode: "replyAll", source: latest })}
        >
          {t("reader.replyAllShort")}
        </Button>
        <Button
          size="sm"
          variant="ghost"
          icon={ICONS.forward}
          onClick={() => openCompose({ mode: "forward", source: latest })}
        >
          {t("reader.forward")}
        </Button>
        <span className="mx-1.5 h-5 w-px bg-line" aria-hidden />
        {!readOnly && (
          <>
            <IconButton
              icon={ICONS.archive}
              label={t("reader.archive")}
              onClick={() => void actions.archive(ids).then(() => selectThread(null))}
            />
            <IconButton
              icon={ICONS.delete}
              label={trashed ? t("reader.deleteForever") : t("reader.trash")}
              onClick={() => void actions.trash(all).then((gone) => gone && selectThread(null))}
            />
            <IconButton
              icon={ICONS.move}
              label={t("reader.move")}
              onClick={() => requestMove(all, () => selectThread(null))}
            />
            {!isLocalAccount(latest.accountId) && (
              <IconButton
                icon={ICONS.reminder}
                label={t("snooze.action")}
                onClick={() => requestSnooze(all, () => selectThread(null))}
              />
            )}
            {snoozed && (
              <IconButton
                icon={ICONS.inbox}
                label={t("snooze.unsnooze")}
                onClick={() => void unsnooze(all, [data.thread.id]).then(() => selectThread(null))}
              />
            )}
            <IconButton
              icon={inJunk ? ICONS.notSpam : ICONS.spam}
              label={inJunk ? t("reader.notSpam") : t("reader.spam")}
              onClick={() => void actions.spam(ids, !inJunk).then(() => selectThread(null))}
            />
            <IconButton
              icon={ICONS.favorite}
              label={flagged ? t("reader.unflag") : t("reader.flag")}
              active={flagged}
              onClick={() => void actions.setFlags(flagged ? ids : [latest.id], { flagged: !flagged })}
            />
            <IconButton
              icon={ICONS.unread}
              label={t("reader.markUnread")}
              onClick={() => void actions.setFlags([latest.id], { seen: false }).then(() => selectThread(null))}
            />
          </>
        )}
        <AssistForAccount accountId={latest.accountId}>
          <ThreadAssistButton
            threadId={latest.threadId}
            messages={all}
            own
            mine={new Set(accounts.map((account) => account.email.toLowerCase()))}
          />
        </AssistForAccount>
      </header>

      <div data-reader-scroll className="min-h-0 flex-1 overflow-y-auto">
        {/* The mail fills the pane; only very wide windows get a cap, so lines stay readable. */}
        <div className={clsx("mx-auto flex w-full max-w-[1400px] flex-col gap-3", variant === "pro" ? "p-4" : "p-3")}>
          <div className="flex items-start gap-3 px-1 pt-1 pb-2">
            <h2 className="selectable min-w-0 flex-1 text-[22px] leading-tight font-extrabold tracking-[-0.01em]">
              {data.thread.subject || t("reader.noSubject")}
            </h2>
            {all.length > 1 && (
              <Button
                size="sm"
                variant="ghost"
                icon={allExpanded ? ICONS.collapseAll : ICONS.expand}
                onClick={toggleAll}
                className="mt-1 shrink-0"
              >
                {allExpanded ? t("reader.collapseAll") : t("reader.expandAll")}
              </Button>
            )}
          </div>
          {code && <ReaderCodeHint code={code} />}
          <AssistForAccount accountId={latest.accountId}>
            <ThreadSummary threadId={latest.threadId} count={all.length} />
          </AssistForAccount>
          {hiddenCount > 1 && (
            <button
              type="button"
              onClick={() => expand(ids)}
              className="self-start rounded-full bg-pink-tint px-3 py-1 text-[12.5px] font-semibold text-pink-ink hover:bg-pink-tint-strong"
            >
              {t("reader.earlier", { count: hiddenCount })}
            </button>
          )}
          {all.map((message) => (
            <MessageView
              key={message.id}
              message={message}
              accounts={accounts}
              collapsed={!expanded.has(message.id)}
              onExpand={() => expand([message.id])}
              onCollapse={() => collapse([message.id])}
            />
          ))}
        </div>
      </div>
    </section>
  );
}
