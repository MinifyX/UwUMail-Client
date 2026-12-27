import clsx from "clsx";
import {
  BackButton,
  Button,
  ContextMenu,
  EmptyState,
  haptic,
  Icon,
  IconButton,
  type IconProps,
  ICONS,
  type MobilePlatform,
  NavButton,
  useLongPress,
} from "@uwusuite/design";
import { type ButtonHTMLAttributes, type MouseEvent, useEffect, useMemo, useRef, useState } from "react";
import type { Message } from "@/backend/types";
import { NyuScene } from "@/components/nyu/scenes";
import { useT } from "@/i18n";
import { isAndroid } from "@/lib/device";
import { closeThread, inTrash, useAccounts, useFolders, useMessageActions, useThread } from "@/lib/queries";
import { isReadOnly } from "@/state/sharedMailboxes";
import { useUi } from "@/state/ui";
import { ThreadSummary } from "../assist/ReaderAssist";
import { AssistForAccount } from "../assist/useAssist";
import { AssignBar } from "../assign/Assign";
import { MessageView } from "../mail/MessageView";
import { useNyuOnOpen } from "../mail/nyuOnOpen";
import { requestMove } from "../mail/selection";
import { ReaderMenuSheet } from "./ReaderMenuSheet";

const platform: MobilePlatform = isAndroid ? "android" : "ios";

/** Messages that start expanded: the newest one plus every unread one. */
function initiallyExpanded(messages: Message[]) {
  const ids = new Set(messages.filter((m) => !m.flags.seen).map((m) => m.id));
  const last = messages[messages.length - 1];
  if (last) ids.add(last.id);
  return ids;
}

/**
 * One of the four big icons at thumb height, without a label like Apple Mail's; a long press shows
 * its name for a moment (the name is also its accessible name and tooltip).
 */
function BarButton({
  icon: Glyph,
  label,
  onClick,
  ...rest
}: { icon: IconProps["icon"]; label: string; onClick: (event: MouseEvent<HTMLButtonElement>) => void } & Omit<
  ButtonHTMLAttributes<HTMLButtonElement>,
  "onClick"
>) {
  const [named, setNamed] = useState(false);
  useEffect(() => {
    if (!named) return;
    const timer = setTimeout(() => setNamed(false), 1500);
    return () => clearTimeout(timer);
  }, [named]);
  const press = useLongPress(() => {
    haptic("selection");
    setNamed(true);
  });
  return (
    <span className="relative flex flex-1 justify-center">
      {named && (
        <span
          role="status"
          className="absolute bottom-full mb-2 animate-pop rounded-full bg-elevated px-3 py-1 text-[13px] font-semibold whitespace-nowrap shadow-float"
        >
          {label}
        </span>
      )}
      <button
        type="button"
        aria-label={label}
        title={label}
        {...press}
        {...rest}
        onClick={onClick}
        className="grid size-12 place-items-center rounded-full text-accent-ink active:bg-accent-tint"
      >
        <Icon icon={Glyph} size="lg" />
      </button>
    </span>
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
  const visible = useUi((s) => s.visibleThreadIds);
  const selectRelative = useUi((s) => s.selectRelative);
  const [menuOpen, setMenuOpen] = useState(false);
  // The mail the sheet is about: the newest from "…" (null), an older one when its header is held.
  const [menuFor, setMenuFor] = useState<Message | null>(null);
  const [replyAt, setReplyAt] = useState<{ x: number; y: number } | null>(null);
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
    const unseen = messages
      .filter((m) => !m.flags.seen && !m.bodyMissing && !isReadOnly(accounts, m.accountId))
      .map((m) => m.id);
    if (unseen.length > 0) void actions.setFlags(unseen, { seen: true });
    // Only when a different thread finished loading, not on every refetch.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [loadedThreadId]);

  const back = () => selectThread(null);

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
  // A read-only shared mailbox's mail only reads: no flag, move, archive or trash.
  const readOnly = isReadOnly(accounts, latest.accountId);
  const account = accounts.find((a) => a.id === latest.accountId);
  const trashed = inTrash(all, folders);
  const index = visible.indexOf(threadId);

  return (
    <section className="flex h-full min-w-0 flex-col overflow-x-clip bg-canvas" aria-label={data.thread.subject}>
      <header className="flex h-14 shrink-0 items-center gap-1 border-b border-hairline bg-surface px-1.5">
        <BackButton onClick={back} platform={platform} />
        <NavButton
          icon={ICONS.collapse}
          label={t("readerMenu.previous")}
          platform={platform}
          disabled={index <= 0}
          onClick={() => selectRelative(-1)}
        />
        <NavButton
          icon={ICONS.expand}
          label={t("readerMenu.next")}
          platform={platform}
          disabled={index < 0 || index >= visible.length - 1}
          onClick={() => selectRelative(1)}
        />
        <span className="flex-1" />
        {!readOnly && (
          <NavButton
            icon={ICONS.favorite}
            label={flagged ? t("reader.unflag") : t("reader.flag")}
            aria-pressed={flagged}
            className={clsx(flagged && "text-accent [&_svg]:fill-current")}
            platform={platform}
            onClick={() => void actions.setFlags(flagged ? ids : [latest.id], { flagged: !flagged })}
          />
        )}
        <NavButton
          icon={ICONS.more}
          label={t("reader.more")}
          aria-haspopup="dialog"
          aria-expanded={menuOpen}
          platform={platform}
          onClick={() => {
            setMenuFor(null);
            setMenuOpen(true);
          }}
        />
      </header>

      <div
        // Up and down only: nothing in the reader may widen it or let it drift and bounce sideways.
        // A zoomed-in mail pans inside itself (MessageBody marks it), so the lock lifts while it is.
        className="min-h-0 flex-1 touch-pan-y scroll-pb-[calc(var(--uwu-safe-bottom,0px)+88px)] overflow-x-clip overflow-y-auto overscroll-contain overscroll-x-none has-[[data-mail-pannable]]:[touch-action:pan-x_pan-y]"
        onScroll={(event) => {
          const top = event.currentTarget.scrollTop;
          const atBottom = top + event.currentTarget.clientHeight >= event.currentTarget.scrollHeight - 8;
          if (Math.abs(top - lastScroll.current) > 8) setBarHidden(top > lastScroll.current && top > 40 && !atBottom);
          lastScroll.current = top;
        }}
      >
        <div className="flex flex-col gap-2.5 px-2.5 pt-3 pb-[calc(var(--uwu-safe-bottom,0px)+104px)]">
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
              onMenu={() => {
                setMenuFor(message);
                setMenuOpen(true);
              }}
            />
          ))}
        </div>
      </div>

      <div
        role="toolbar"
        aria-label={t("mobile.actions")}
        className={clsx(
          "fixed inset-x-0 bottom-0 z-10 flex justify-around pt-1.5 pr-[max(8px,var(--uwu-safe-right,0px))] pb-[max(8px,var(--uwu-safe-bottom,0px))] pl-[max(8px,var(--uwu-safe-left,0px))] transition-transform duration-200 motion-reduce:transition-none",
          platform === "android"
            ? "bg-[var(--uwu-m3-container)]"
            : "border-t border-hairline bg-surface/90 backdrop-blur-xl",
          barHidden && "translate-y-full",
        )}
      >
        {!readOnly && (
          <>
            <BarButton
              icon={ICONS.delete}
              label={trashed ? t("reader.deleteForever") : t("reader.trash")}
              onClick={() =>
                void actions.trash(all, { threadIds: [threadId] }).then((gone) => gone && closeThread(threadId))
              }
            />
            <BarButton
              icon={ICONS.archive}
              label={t("reader.archive")}
              onClick={() => void actions.archive(ids).then((ok) => ok && closeThread(threadId))}
            />
            <BarButton
              icon={ICONS.move}
              label={t("reader.move")}
              onClick={() => requestMove(all, () => closeThread(threadId))}
            />
          </>
        )}
        <BarButton
          icon={ICONS.reply}
          label={t("readerMenu.reply")}
          aria-haspopup="menu"
          aria-expanded={replyAt !== null}
          onClick={(event) => {
            const box = event.currentTarget.getBoundingClientRect();
            setReplyAt({ x: box.left, y: box.top - 8 });
          }}
        />
      </div>

      <ContextMenu
        open={replyAt !== null}
        onClose={() => setReplyAt(null)}
        at={replyAt ?? undefined}
        label={t("readerMenu.reply")}
        platform={platform}
        items={[
          {
            label: t("reader.reply"),
            icon: ICONS.reply,
            onSelect: () => openCompose({ mode: "reply", source: latest }),
          },
          {
            label: t("reader.replyAll"),
            icon: ICONS.replyAll,
            onSelect: () => openCompose({ mode: "replyAll", source: latest }),
          },
          {
            label: t("reader.forward"),
            icon: ICONS.forward,
            onSelect: () => openCompose({ mode: "forward", source: latest }),
          },
        ]}
      />
      <AssistForAccount accountId={(menuFor ?? latest).accountId}>
        <ReaderMenuSheet
          open={menuOpen}
          onClose={() => setMenuOpen(false)}
          detail={data}
          message={all.find((each) => each.id === menuFor?.id) ?? latest}
          platform={platform}
        />
      </AssistForAccount>
    </section>
  );
}
