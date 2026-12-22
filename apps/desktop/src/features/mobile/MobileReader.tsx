import clsx from "clsx";
import { Button, EmptyState, Icon, IconButton, type IconProps, ICONS } from "@uwusuite/design";
import { useEffect, useMemo, useRef, useState } from "react";
import type { Message } from "@/backend/types";
import { NyuScene } from "@/components/nyu/scenes";
import { useT } from "@/i18n";
import { useAccounts, useFolders, useMessageActions, useThread } from "@/lib/queries";
import { isReadOnly } from "@/state/sharedMailboxes";
import { useUi } from "@/state/ui";
import { ThreadAssistButton, ThreadSummary } from "../assist/ReaderAssist";
import { AssistForAccount } from "../assist/useAssist";
import { MessageView } from "../mail/MessageView";
import { requestMove } from "../mail/selection";
import { requestSnooze, someSnoozed, useSnooze } from "../mail/snooze";
import { useNyuOnOpen } from "../mail/nyuOnOpen";
import { AssignBar } from "../assign/Assign";
import { keepsMarks, marksShown, useAssignActions, useAssignDialog } from "../assign/useAssign";
import { isDone } from "@/lib/assignment";

/** Messages that start expanded: the newest one plus every unread one. */
function initiallyExpanded(messages: Message[]) {
  const ids = new Set(messages.filter((m) => !m.flags.seen).map((m) => m.id));
  const last = messages[messages.length - 1];
  if (last) ids.add(last.id);
  return ids;
}

function BarButton({ icon: Glyph, label, onClick }: { icon: IconProps["icon"]; label: string; onClick: () => void }) {
  return (
    <button
      type="button"
      onClick={onClick}
      className="flex min-w-0 flex-1 flex-col items-center gap-0.5 rounded-xl py-1.5 text-muted active:bg-accent-tint active:text-accent-ink"
    >
      <Icon icon={Glyph} size="lg" />
      <span className="max-w-full truncate text-[11px] font-semibold">{label}</span>
    </button>
  );
}

/** A conversation on the phone: back and subject on top, the actions at thumb height. */
export function MobileReader({ threadId }: { threadId: string }) {
  const { t } = useT();
  const selectThread = useUi((s) => s.selectThread);
  const openCompose = useUi((s) => s.openCompose);
  const { data, isPending, isError, refetch, isRefetching } = useThread(threadId);
  const { data: accounts = [] } = useAccounts();
  const { data: folders = [] } = useFolders();
  const actions = useMessageActions();
  const assignActions = useAssignActions();
  const [menuOpen, setMenuOpen] = useState(false);
  const [barHidden, setBarHidden] = useState(false);
  const lastScroll = useRef(0);
  const messages = data?.messages;
  const loadedThreadId = data?.thread.id;
  useNyuOnOpen(data);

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
    const unseen = messages.filter((m) => !m.flags.seen && !isReadOnly(accounts, m.accountId)).map((m) => m.id);
    if (unseen.length > 0) void actions.setFlags(unseen, { seen: true });
    // Only when a different thread finished loading, not on every refetch.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [loadedThreadId]);

  const back = () => selectThread(null);
  const { unsnooze } = useSnooze();

  if (isError && !data) {
    return (
      <section className="flex h-full flex-col bg-canvas">
        <header className="flex h-14 items-center px-2">
          <IconButton icon={ICONS.back} label={t("reader.back")} onClick={back} />
        </header>
        <EmptyState
          art={<NyuScene name="loadError" />}
          title={t("reader.error.title")}
          body={t("reader.error.body")}
          action={
            <Button icon={ICONS.refresh} busy={isRefetching} onClick={() => void refetch()}>
              {t("reader.error.retry")}
            </Button>
          }
          className="flex-1"
        />
      </section>
    );
  }

  if (isPending || !data) {
    return (
      <section className="flex h-full flex-col bg-canvas">
        <header className="flex h-14 items-center px-2">
          <IconButton icon={ICONS.back} label={t("reader.back")} onClick={back} />
        </header>
        <p className="flex flex-1 items-center justify-center text-[13px] text-muted">{t("reader.loading")}</p>
      </section>
    );
  }

  const all = data.messages;
  const latest = all[all.length - 1]!;
  const ids = all.map((m) => m.id);
  const flagged = data.thread.flagged;
  const hiddenCount = all.filter((m) => !expanded.has(m.id)).length;
  const leaveAfter = (work: Promise<void>) => void work.then(back);
  const inJunk = all.every((m) => folders.find((f) => f.id === m.folderId)?.role === "junk");
  // A read-only shared mailbox's mail only reads: no flag, move, spam, archive or trash.
  const readOnly = isReadOnly(accounts, latest.accountId);
  const account = accounts.find((a) => a.id === latest.accountId);
  const markable = marksShown(account) && keepsMarks(account);
  const done = isDone(data.thread.keywords);

  return (
    <section className="flex h-full min-w-0 flex-col bg-canvas" aria-label={data.thread.subject}>
      <header className="relative flex h-14 shrink-0 items-center gap-1 border-b border-hairline bg-surface px-1.5">
        <IconButton icon={ICONS.back} label={t("reader.back")} onClick={back} />
        <h1 className="min-w-0 flex-1 truncate px-1 text-[16px] font-bold">
          {data.thread.subject || t("reader.noSubject")}
        </h1>
        <AssistForAccount accountId={latest.accountId}>
          <ThreadAssistButton
            threadId={latest.threadId}
            messages={all}
            own
            mine={new Set(accounts.map((account) => account.email.toLowerCase()))}
            align="end"
          />
        </AssistForAccount>
        {!readOnly && (
          <IconButton
            icon={ICONS.favorite}
            label={flagged ? t("reader.unflag") : t("reader.flag")}
            active={flagged}
            onClick={() => void actions.setFlags(flagged ? ids : [latest.id], { flagged: !flagged })}
          />
        )}
        {!readOnly && (
          <IconButton
            icon={ICONS.more}
            label={t("mobile.more")}
            aria-expanded={menuOpen}
            onClick={() => setMenuOpen(!menuOpen)}
          />
        )}
        {menuOpen && (
          <>
            <button
              type="button"
              aria-label={t("common.close")}
              className="fixed inset-0 z-20 cursor-default"
              onClick={() => setMenuOpen(false)}
            />
            <div className="absolute top-12 right-2 z-30 min-w-[220px] animate-pop overflow-hidden rounded-2xl border border-hairline bg-elevated py-1 shadow-float">
              {markable && (
                <>
                  <button
                    type="button"
                    onClick={() => {
                      setMenuOpen(false);
                      useAssignDialog.getState().open([data.thread.id], latest.accountId);
                    }}
                    className="flex h-12 w-full items-center gap-3 px-4 text-left text-[14px] font-medium active:bg-accent-tint"
                  >
                    <Icon icon={ICONS.account} size="md" className="text-muted" />
                    {t("assign.menu")}
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      setMenuOpen(false);
                      void assignActions.setDone([data.thread.id], !done);
                    }}
                    className="flex h-12 w-full items-center gap-3 px-4 text-left text-[14px] font-medium active:bg-accent-tint"
                  >
                    <Icon icon={ICONS.done} size="md" className="text-muted" />
                    {done ? t("assign.markOpen") : t("assign.markDone")}
                  </button>
                </>
              )}
              <button
                type="button"
                onClick={() => {
                  setMenuOpen(false);
                  requestMove(all, back);
                }}
                className="flex h-12 w-full items-center gap-3 px-4 text-left text-[14px] font-medium active:bg-accent-tint"
              >
                <Icon icon={ICONS.move} size="md" className="text-muted" />
                {t("reader.move")}
              </button>
              <button
                type="button"
                onClick={() => {
                  setMenuOpen(false);
                  requestSnooze(all, back);
                }}
                className="flex h-12 w-full items-center gap-3 px-4 text-left text-[14px] font-medium active:bg-accent-tint"
              >
                <Icon icon={ICONS.reminder} size="md" className="text-muted" />
                {t("snooze.action")}
              </button>
              {someSnoozed(all, folders) && (
                <button
                  type="button"
                  onClick={() => {
                    setMenuOpen(false);
                    leaveAfter(unsnooze(all, [data.thread.id]));
                  }}
                  className="flex h-12 w-full items-center gap-3 px-4 text-left text-[14px] font-medium active:bg-accent-tint"
                >
                  <Icon icon={ICONS.inbox} size="md" className="text-muted" />
                  {t("snooze.unsnooze")}
                </button>
              )}
              <button
                type="button"
                onClick={() => leaveAfter(actions.spam(ids, !inJunk))}
                className="flex h-12 w-full items-center gap-3 px-4 text-left text-[14px] font-medium active:bg-accent-tint"
              >
                {inJunk ? (
                  <Icon icon={ICONS.notSpam} size="md" className="text-muted" />
                ) : (
                  <Icon icon={ICONS.spam} size="md" className="text-muted" />
                )}
                {inJunk ? t("reader.notSpam") : t("reader.spam")}
              </button>
              <button
                type="button"
                onClick={() => leaveAfter(actions.setFlags([latest.id], { seen: false }))}
                className="flex h-12 w-full items-center gap-3 px-4 text-left text-[14px] font-medium active:bg-accent-tint"
              >
                <Icon icon={ICONS.unread} size="md" className="text-muted" />
                {t("reader.markUnread")}
              </button>
            </div>
          </>
        )}
      </header>

      <div
        className="min-h-0 flex-1 overflow-y-auto overscroll-contain"
        onScroll={(event) => {
          const top = event.currentTarget.scrollTop;
          const atBottom = top + event.currentTarget.clientHeight >= event.currentTarget.scrollHeight - 8;
          if (Math.abs(top - lastScroll.current) > 8) setBarHidden(top > lastScroll.current && top > 40 && !atBottom);
          lastScroll.current = top;
        }}
      >
        <div className="flex flex-col gap-2.5 px-2.5 pt-3 pb-24">
          <h2 className="selectable px-1.5 pb-1 text-[20px] leading-tight font-extrabold tracking-[-0.01em]">
            {data.thread.subject || t("reader.noSubject")}
          </h2>
          <AssignBar thread={data.thread} account={account} />
          <AssistForAccount accountId={latest.accountId}>
            <ThreadSummary threadId={latest.threadId} count={all.length} />
          </AssistForAccount>
          {hiddenCount > 1 && (
            <button
              type="button"
              onClick={() => expand(ids)}
              className="self-start rounded-full bg-accent-tint px-3 py-1.5 text-[13px] font-semibold text-accent-ink"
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

      <nav
        className={clsx(
          "fixed inset-x-0 bottom-0 z-10 flex border-t border-hairline bg-surface/95 px-1 pt-1 pb-1.5 backdrop-blur transition-transform duration-200",
          barHidden && "translate-y-full",
        )}
        aria-label={t("mobile.actions")}
      >
        <BarButton
          icon={ICONS.reply}
          label={t("reader.reply")}
          onClick={() => openCompose({ mode: "reply", source: latest })}
        />
        <BarButton
          icon={ICONS.replyAll}
          label={t("mobile.replyAllShort")}
          onClick={() => openCompose({ mode: "replyAll", source: latest })}
        />
        <BarButton
          icon={ICONS.forward}
          label={t("reader.forward")}
          onClick={() => openCompose({ mode: "forward", source: latest })}
        />
        {!readOnly && (
          <>
            <BarButton
              icon={ICONS.archive}
              label={t("mobile.swipe.archive")}
              onClick={() => leaveAfter(actions.archive(ids))}
            />
            <BarButton
              icon={ICONS.delete}
              label={t("reader.trash")}
              onClick={() => void actions.trash(all, { threadIds: [threadId] }).then((gone) => gone && back())}
            />
          </>
        )}
      </nav>
    </section>
  );
}
