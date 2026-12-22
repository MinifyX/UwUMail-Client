import clsx from "clsx";
import { Button, EmptyState, IconButton, ICONS, Menu } from "@uwusuite/design";
import { useEffect, useMemo, useState } from "react";
import type { Message } from "@/backend/types";
import { NyuScene } from "@/components/nyu/scenes";
import { useT } from "@/i18n";
import { inTrash, useAccounts, useFolders, useMessageActions, useThread } from "@/lib/queries";
import { isReadOnly } from "@/state/sharedMailboxes";
import { useUi } from "@/state/ui";
import { ThreadAssistButton, ThreadSummary } from "../assist/ReaderAssist";
import { AssistForAccount } from "../assist/useAssist";
import { MessageView } from "./MessageView";
import { requestMove } from "./selection";
import { requestSnooze, someSnoozed, useSnooze } from "./snooze";
import { useVerificationCodes } from "../verification/useVerificationCodes";
import { ReaderCodeHint } from "../verification/VerificationCodeBar";
import { useNyuOnOpen } from "./nyuOnOpen";
import { AssignBar } from "../assign/Assign";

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
  useNyuOnOpen(data);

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
          art={<NyuScene name="pick" />}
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
          art={<NyuScene name="loadError" />}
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
      {/* One row: narrow panes drop the button labels, then move rare actions into "More". */}
      <header className="@container flex items-center gap-1 border-b border-hairline bg-surface px-3 py-2">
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
          <span className="@max-3xl:hidden">{t("reader.replyAllShort")}</span>
        </Button>
        <Button
          size="sm"
          variant="ghost"
          icon={ICONS.forward}
          aria-label={t("reader.forward")}
          title={t("reader.forward")}
          onClick={() => openCompose({ mode: "forward", source: latest })}
        >
          <span className="@max-3xl:hidden">{t("reader.forward")}</span>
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
              onClick={() =>
                void actions.trash(all, { threadIds: [threadId] }).then((gone) => gone && selectThread(null))
              }
            />
            <IconButton
              icon={ICONS.move}
              label={t("reader.move")}
              onClick={() => requestMove(all, () => selectThread(null))}
            />
            <IconButton
              icon={ICONS.reminder}
              label={t("snooze.action")}
              className="@max-3xl:hidden"
              onClick={() => requestSnooze(all, () => selectThread(null))}
            />
            {snoozed && (
              <IconButton
                icon={ICONS.inbox}
                label={t("snooze.unsnooze")}
                className="@max-3xl:hidden"
                onClick={() => void unsnooze(all, [data.thread.id]).then(() => selectThread(null))}
              />
            )}
            <IconButton
              icon={inJunk ? ICONS.notSpam : ICONS.spam}
              label={inJunk ? t("reader.notSpam") : t("reader.spam")}
              className="@max-3xl:hidden"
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
              className="@max-3xl:hidden"
              onClick={() => void actions.setFlags([latest.id], { seen: false }).then(() => selectThread(null))}
            />
            <Menu
              align="end"
              className="@3xl:hidden"
              items={[
                {
                  label: t("snooze.action"),
                  icon: ICONS.reminder,
                  onSelect: () => requestSnooze(all, () => selectThread(null)),
                },
                ...(snoozed
                  ? [
                      {
                        label: t("snooze.unsnooze"),
                        icon: ICONS.inbox,
                        onSelect: () => void unsnooze(all, [data.thread.id]).then(() => selectThread(null)),
                      },
                    ]
                  : []),
                {
                  label: inJunk ? t("reader.notSpam") : t("reader.spam"),
                  icon: inJunk ? ICONS.notSpam : ICONS.spam,
                  onSelect: () => void actions.spam(ids, !inJunk).then(() => selectThread(null)),
                },
                {
                  label: t("reader.markUnread"),
                  icon: ICONS.unread,
                  onSelect: () => void actions.setFlags([latest.id], { seen: false }).then(() => selectThread(null)),
                },
              ]}
              trigger={(menu) => (
                <IconButton
                  icon={ICONS.more}
                  label={t("reader.more")}
                  onClick={menu.toggle}
                  aria-haspopup={menu["aria-haspopup"]}
                  aria-expanded={menu["aria-expanded"]}
                  aria-controls={menu["aria-controls"]}
                />
              )}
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
          <h2 className="selectable px-1 pt-1 pb-2 text-[22px] leading-tight font-extrabold tracking-[-0.01em]">
            {data.thread.subject || t("reader.noSubject")}
          </h2>
          <AssignBar thread={data.thread} account={accounts.find((a) => a.id === latest.accountId)} />
          {code && <ReaderCodeHint code={code} />}
          <AssistForAccount accountId={latest.accountId}>
            <ThreadSummary threadId={latest.threadId} count={all.length} />
          </AssistForAccount>
          {hiddenCount > 1 && (
            <button
              type="button"
              onClick={() => expand(ids)}
              className="self-start rounded-full bg-accent-tint px-3 py-1 text-[12.5px] font-semibold text-accent-ink hover:bg-accent-tint-strong"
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
            />
          ))}
        </div>
      </div>
    </section>
  );
}
