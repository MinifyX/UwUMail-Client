import clsx from "clsx";
import {
  Button,
  GroupedList,
  Icon,
  IconButton,
  ICONS,
  ListRow,
  ListSection,
  Screen,
  type MobilePlatform,
} from "@uwusuite/design";
import { useEffect, useRef, useState } from "react";
import { backend } from "@/backend/backend";
import type { FeedEntry } from "@/backend/types";
import { useT } from "@/i18n";
import { copyText } from "@/lib/clipboard";
import { openLinkNow } from "@/state/links";
import { quotableHtml } from "@/lib/safeHtml";
import { toast } from "@/state/toasts";
import { useUi } from "@/state/ui";
import { ago, published } from "./format";
import { StarButton } from "./StarButton";
import { Badge } from "@uwusuite/design";
import { useFeedAccount, useFeedActions, useFeedArticle, useFeedPages, useFeedTree, feedViewTitle } from "./useFeeds";

/** "4h" — the narrow relative time the list shows next to a title. */
function when(publishedAt: number, language: string): string {
  return ago(publishedAt, language);
}

/**
 * Feeds on a phone: the subscriptions as a full screen, then the articles of the chosen one, then
 * the article itself. Back walks the same way, and marking read refills the list by itself.
 */
export function MobileFeeds({
  platform,
  onBack,
  onReadingChange,
}: {
  platform: MobilePlatform;
  onBack: () => void;
  /** Told when an article opens or closes, so the tab row can give way to the article's bar. */
  onReadingChange?: (reading: boolean) => void;
}) {
  const { t, i18n } = useT();
  const { account } = useFeedAccount();
  const view = useUi((s) => s.feedView);
  const select = useUi((s) => s.selectFeedView);
  const openSettings = useUi((s) => s.openSettings);
  const { data: tree } = useFeedTree(account?.id);
  const [search, setSearch] = useState("");
  const [unreadOnly, setUnreadOnly] = useState(true);
  const [oldestFirst, setOldestFirst] = useState(false);
  // Which article is open, and in which list it was opened: a list change drops it.
  const [open, setOpen] = useState<{ key: string; id: number } | null>(null);
  // A page at a time: the end of the list asks for the next one.
  // Which category is being browsed; a feed is chosen from it, as the reader people know does.
  const [browsing, setBrowsing] = useState<number | null>(null);
  const effective = view ?? { kind: "all" as const };
  const listKey =
    effective.kind === "feed" || effective.kind === "category" ? `${effective.kind}:${effective.id}` : effective.kind;
  const openId = open && open.key === listKey ? open.id : null;
  const show = (next: { key: string; id: number } | null) => {
    setOpen(next);
    setAssist(null);
    onReadingChange?.(next !== null);
  };
  const {
    data,
    isPending,
    refetch,
    entries: paged,
    more,
    loadingMore,
  } = useFeedPages(account?.id, effective, {
    search,
    unreadOnly,
    oldestFirst,
  });
  const { data: article } = useFeedArticle(account?.id, openId);
  const { mark, markAll, sync } = useFeedActions();
  const [assist, setAssist] = useState<{
    kind: "summary" | "translate";
    text: string;
    busy: boolean;
    error: string | null;
  } | null>(null);

  const entries = paged;
  // As in the sidebar: the server's count for this scope, not how much of it is loaded here.
  const total =
    effective.kind === "starred"
      ? (data?.total ?? entries.length)
      : effective.kind === "feed"
        ? (tree?.feeds.find((feed) => feed.id === effective.id)?.unread ?? data?.total ?? entries.length)
        : effective.kind === "category"
          ? (tree?.categories.find((category) => category.id === effective.id)?.unread ?? data?.total ?? entries.length)
          : (tree?.unread ?? data?.total ?? entries.length);
  const entries0 = data?.entries ?? [];
  const at = openId === null ? -1 : entries0.findIndex((entry) => entry.id === openId);
  const step = (by: number) => {
    const next = entries[at + by];
    if (next) show({ key: listKey, id: next.id });
  };

  useEffect(() => {
    if (!openId || !account) return;
    const entry = entries.find((candidate) => candidate.id === openId);
    if (!entry || entry.seen) return;
    mark.mutate({ accountId: account.id, ids: [openId], read: true });
    // Only when the open article changes.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [openId, account?.id]);

  const askAi = async (kind: "summary" | "translate") => {
    if (!account || !article) return;
    setAssist({ kind, text: "", busy: true, error: null });
    try {
      const answer =
        kind === "summary"
          ? await backend().feedAssistSummary(account.id, article.id, i18n.language)
          : await backend().feedAssistTranslate(account.id, article.id, i18n.language);
      setAssist({ kind, text: answer.text, busy: false, error: null });
    } catch (error) {
      setAssist({ kind, text: "", busy: false, error: error instanceof Error ? error.message : String(error) });
    }
  };

  if (!account) {
    return (
      <div className="flex h-full flex-col items-center justify-center gap-3 p-8 text-center">
        <Icon icon={ICONS.feed} size="lg" className="text-pink" />
        <p className="text-[15px] font-semibold">{t("feeds.noneTitle")}</p>
        <p className="max-w-[320px] text-[13px] text-muted">{t("feeds.noneBody")}</p>
        <Button variant="primary" size="sm" onClick={() => openSettings("accounts")}>
          {t("feeds.connect")}
        </Button>
        <Button variant="ghost" size="sm" onClick={onBack}>
          {t("feeds.backToMail")}
        </Button>
      </div>
    );
  }

  // The article, full screen, above the list.
  if (openId && article) {
    return (
      <div className="flex h-full flex-col bg-surface">
        <header className="flex shrink-0 items-center gap-1 border-b border-hairline px-2 py-1.5">
          <IconButton
            icon={ICONS.back}
            size="sm"
            label={t("feeds.backToList")}
            onClick={() => {
              show(null);
              setAssist(null);
            }}
          />
          <IconButton
            icon={ICONS.summary}
            size="sm"
            label={t("feeds.aiSummary")}
            onClick={() => void askAi("summary")}
          />
          <IconButton
            icon={ICONS.language}
            size="sm"
            label={t("feeds.aiTranslate")}
            onClick={() => void askAi("translate")}
          />
          <span className="flex-1" />
          <StarButton
            starred={article.starred}
            onToggle={() => mark.mutate({ accountId: account.id, ids: [article.id], starred: !article.starred })}
          />
          <IconButton
            icon={ICONS.link}
            size="sm"
            label={t("feeds.openOriginal")}
            onClick={() => void openLinkNow(article.resolvedUrl ?? article.url)}
          />
          <IconButton
            icon={ICONS.copy}
            size="sm"
            label={t("feeds.copyLink")}
            onClick={() =>
              void copyText(article.resolvedUrl ?? article.url).then(
                () => toast(t("feeds.linkCopied"), "success"),
                () => toast(t("feeds.linkCopyFailed"), "error"),
              )
            }
          />
        </header>
        {assist && (
          <section className="flex max-h-[45%] shrink-0 flex-col border-b border-hairline bg-pink-tint/30 px-3 py-2">
            <div className="flex items-center gap-2">
              <Icon icon={ICONS.ai} size="sm" className="text-pink" />
              <h4 className="min-w-0 flex-1 text-[12.5px] font-bold">
                {assist.kind === "summary" ? t("feeds.aiSummary") : t("feeds.aiTranslate")}
              </h4>
              <IconButton
                icon={ICONS.copy}
                size="sm"
                label={t("feeds.copy")}
                disabled={!assist.text}
                onClick={() =>
                  void copyText(assist.text).then(
                    () => toast(t("feeds.copied"), "success"),
                    () => undefined,
                  )
                }
              />
              <IconButton icon={ICONS.close} size="sm" label={t("common.close")} onClick={() => setAssist(null)} />
            </div>
            {assist.busy ? (
              <p className="pt-1 text-[12.5px] text-muted">{t("feeds.thinking")}</p>
            ) : assist.error ? (
              <p className="pt-1 text-[12.5px] text-danger-ink">{assist.error}</p>
            ) : (
              <p className="selectable min-h-0 flex-1 overflow-y-auto pt-1 text-[13px] leading-relaxed whitespace-pre-wrap">
                {assist.text}
              </p>
            )}
          </section>
        )}
        <div className="min-h-0 flex-1 overflow-y-auto px-4 py-3">
          <h1 className="text-[19px] leading-snug font-bold">{article.title}</h1>
          <p className="mt-1 text-[12px] text-muted">
            {article.feedTitle} · {published(article.publishedAt, i18n.language)}
          </p>
          <div className="mt-1 flex min-w-0 items-center gap-1.5">
            <button
              type="button"
              onClick={() => void openLinkNow(article.resolvedUrl ?? article.url)}
              className="min-w-0 flex-1 truncate text-left text-[12px] text-pink-ink underline decoration-dotted"
            >
              {showUrl(article)}
            </button>
            <button
              type="button"
              onClick={() =>
                void copyText(article.resolvedUrl ?? article.url).then(
                  () => toast(t("feeds.linkCopied"), "success"),
                  () => toast(t("feeds.linkCopyFailed"), "error"),
                )
              }
              className="shrink-0 rounded-lg border border-hairline px-2 py-0.5 text-[11.5px] font-semibold text-muted"
            >
              {t("feeds.copyLink")}
            </button>
          </div>
          <div
            className="article-body mt-3 text-[15px] leading-[1.7]"
            dangerouslySetInnerHTML={{ __html: quotableHtml(article.html, { foreign: true }) }}
          />
        </div>
        <nav className="flex shrink-0 items-stretch gap-1 border-t border-hairline bg-surface px-2 py-1.5">
          <Button
            size="sm"
            variant="ghost"
            icon={ICONS.back}
            className="flex-1 whitespace-nowrap"
            onClick={() => {
              show(null);
              setAssist(null);
            }}
          >
            {t("feeds.backShort")}
          </Button>
          <Button
            size="sm"
            variant="ghost"
            icon={ICONS.collapse}
            className="flex-1 whitespace-nowrap"
            disabled={at <= 0}
            onClick={() => step(-1)}
          >
            {t("feeds.previous")}
          </Button>
          <Button
            size="sm"
            variant="ghost"
            icon={ICONS.expand}
            className="flex-1 whitespace-nowrap"
            disabled={at < 0 || at >= entries.length - 1}
            onClick={() => step(1)}
          >
            {t("feeds.next")}
          </Button>
        </nav>
      </div>
    );
  }

  // Without a chosen view: the library, then categories that open to their feeds.
  if (!view) {
    const categories = tree?.categories ?? [];
    const visibleFeeds = (tree?.feeds ?? []).filter((feed) => feed.unread > 0);
    const count = (n: number | undefined) => (n ? <Badge count={n} /> : undefined);
    const category = browsing === null ? null : categories.find((candidate) => candidate.id === browsing);
    const back = () => (category ? setBrowsing(null) : onBack());

    if (category) {
      // Its feeds with something new first; a quiet feed still opens, with no count.
      const quiet = (tree?.feeds ?? []).filter((feed) => feed.categoryId === category.id && feed.unread === 0);
      const feeds = [...visibleFeeds.filter((feed) => feed.categoryId === category.id), ...quiet];
      return (
        <Screen
          title={category.title}
          platform={platform}
          leading={<IconButton icon={ICONS.back} size="sm" label={t("feeds.backToSubscriptions")} onClick={back} />}
        >
          <GroupedList platform={platform} className="pb-24">
            <ListSection header={category.title}>
              {feeds.map((feed) => (
                <SwipeToRead
                  key={feed.id}
                  label={t("feeds.markAllRead")}
                  count={feed.unread}
                  confirmText={(count) => t("feeds.markAllConfirm", { count, view: feed.title })}
                  onConfirm={() => markAll.mutate({ accountId: account.id, feedId: feed.id })}
                >
                  <Pressable
                    onLongPress={() => {
                      if (!window.confirm(t("feeds.markAllConfirm", { count: feed.unread, view: feed.title }))) return;
                      markAll.mutate({ accountId: account.id, feedId: feed.id });
                    }}
                  >
                    <ListRow
                      icon={feed.icon ? <img src={feed.icon} alt="" className="size-5 rounded" /> : ICONS.feed}
                      title={feed.title}
                      subtitle={feed.error ?? undefined}
                      trailing={count(feed.unread)}
                      onClick={() => select({ kind: "feed", id: feed.id, title: feed.title, categoryId: category.id })}
                    />
                  </Pressable>
                </SwipeToRead>
              ))}
              {feeds.length === 0 && <ListRow icon={ICONS.info} title={t("feeds.empty")} onClick={() => undefined} />}
            </ListSection>
          </GroupedList>
        </Screen>
      );
    }

    const uncategorized = visibleFeeds.filter(
      (feed) => feed.categoryId === null || !categories.some((candidate) => candidate.id === feed.categoryId),
    );
    return (
      <Screen
        title={account.name}
        largeTitle
        platform={platform}
        leading={<IconButton icon={ICONS.back} size="sm" label={t("feeds.backToMail")} onClick={onBack} />}
        trailing={
          <IconButton icon={ICONS.refresh} size="sm" label={t("feeds.sync")} onClick={() => sync.mutate(account.id)} />
        }
      >
        <GroupedList platform={platform} className="pb-24">
          <ListSection header={t("feeds.library")}>
            <ListRow
              icon={ICONS.allMailboxes}
              iconTone="pink"
              title={t("feeds.all")}
              trailing={count(tree?.unread ?? account.unread)}
              onClick={() => select({ kind: "all" })}
            />
            <ListRow
              icon={ICONS.favorite}
              iconTone="pink"
              title={t("feeds.starred")}
              onClick={() => select({ kind: "starred" })}
            />
          </ListSection>
          {categories.length > 0 && (
            <ListSection header={t("feeds.sources")}>
              {categories.map((candidate) => (
                <ListRow
                  key={candidate.id}
                  icon={ICONS.folder}
                  title={candidate.title}
                  trailing={
                    <span className="flex items-center gap-2">
                      {count(candidate.unread)}
                      <Icon icon={ICONS.expand} size="sm" className="rotate-90 text-faint" />
                    </span>
                  }
                  onClick={() => setBrowsing(candidate.id)}
                />
              ))}
            </ListSection>
          )}
          {uncategorized.length > 0 && (
            <ListSection header={t("feeds.uncategorized")}>
              {uncategorized.map((feed) => (
                <SwipeToRead
                  key={feed.id}
                  label={t("feeds.markAllRead")}
                  count={feed.unread}
                  confirmText={(count) => t("feeds.markAllConfirm", { count, view: feed.title })}
                  onConfirm={() => markAll.mutate({ accountId: account.id, feedId: feed.id })}
                >
                  <ListRow
                    icon={ICONS.feed}
                    title={feed.title}
                    subtitle={feed.error ?? undefined}
                    trailing={count(feed.unread)}
                    onClick={() => select({ kind: "feed", id: feed.id, title: feed.title, categoryId: null })}
                  />
                </SwipeToRead>
              ))}
            </ListSection>
          )}
        </GroupedList>
      </Screen>
    );
  }

  // The list of the chosen view.
  return (
    <div className="flex h-full flex-col bg-surface">
      <header className="flex shrink-0 flex-col gap-1 border-b border-hairline px-3 py-1.5">
        <div className="flex items-center gap-1.5">
          <IconButton
            icon={ICONS.back}
            size="sm"
            label={t(effective.kind === "feed" ? "feeds.backToList" : "feeds.backToSubscriptions")}
            onClick={() => {
              if (effective.kind === "feed" && effective.categoryId !== null) {
                setBrowsing(effective.categoryId);
              }
              select(null);
            }}
          />
          <h2 className="min-w-0 flex-1 truncate text-[15px] font-bold">{t(feedViewTitle(effective))}</h2>
          <IconButton
            icon={ICONS.done}
            size="sm"
            label={t("feeds.markAllRead")}
            onClick={() => {
              if (!window.confirm(t("feeds.markAllConfirm", { count: total, view: t(feedViewTitle(effective)) })))
                return;
              markAll.mutate({
                accountId: account.id,
                feedId: effective.kind === "feed" ? effective.id : undefined,
                categoryId: effective.kind === "category" ? effective.id : undefined,
              });
            }}
          />
          <IconButton
            icon={ICONS.refresh}
            size="sm"
            label={t("feeds.sync")}
            onClick={() => {
              sync.mutate(account.id);
              void refetch();
            }}
          />
        </div>
        <div className="flex items-center gap-1.5">
          <Switch
            label={unreadOnly ? t("feeds.unread") : t("feeds.everything")}
            on={unreadOnly}
            onClick={() => setUnreadOnly((c) => !c)}
          />
          <Switch
            label={oldestFirst ? t("feeds.oldestFirst") : t("feeds.newestFirst")}
            on={oldestFirst}
            onClick={() => setOldestFirst((c) => !c)}
          />
          <span className="ml-auto text-[11.5px] text-faint">
            {t("feeds.count", { count: total })}
            {account.lastSyncAt ? ` · ${t("feeds.syncedAgo", { when: when(account.lastSyncAt, i18n.language) })}` : ""}
          </span>
        </div>
        <label className="flex h-8 items-center gap-1.5 rounded-control border border-line px-2">
          <Icon icon={ICONS.search} size="sm" className="text-muted" />
          <input
            value={search}
            onChange={(event) => setSearch(event.target.value)}
            placeholder={t("feeds.search")}
            className="h-7 min-w-0 flex-1 bg-transparent text-[13px] placeholder:text-faint focus:outline-none"
          />
        </label>
      </header>
      <ul
        onScroll={(event) => {
          const list = event.currentTarget;
          if (list.scrollTop + list.clientHeight > list.scrollHeight - 400) void more();
        }}
        className="min-h-0 flex-1 overflow-y-auto pb-6"
      >
        {isPending && <li className="px-4 py-6 text-center text-[13px] text-muted">{t("common.loading")}</li>}
        {!isPending && entries.length === 0 && (
          <li className="px-4 py-6 text-center text-[13px] text-muted">{t("feeds.empty")}</li>
        )}
        {entries.map((entry) => (
          <SwipeToRead
            key={entry.id}
            label={t("feeds.markRead")}
            onConfirm={() => mark.mutate({ accountId: account.id, ids: [entry.id], read: true })}
          >
            <MobileRow
              entry={entry}
              language={i18n.language}
              showFeed={effective.kind !== "feed"}
              onOpen={() => show({ key: listKey, id: entry.id })}
              onStar={() => mark.mutate({ accountId: account.id, ids: [entry.id], starred: !entry.starred })}
            />
          </SwipeToRead>
        ))}
        {entries.length < total && (
          <li className="py-3 text-center">
            <Button size="sm" variant="ghost" busy={loadingMore} onClick={() => void more()}>
              {t("feeds.loadMore")}
            </Button>
          </li>
        )}
      </ul>
    </div>
  );
}

/**
 * Swiping a row left uncovers "mark read" and leaves it out: nothing happens until that button is
 * tapped, and for a category or a feed the person is asked first. A mis-swipe costs a tap.
 */
function SwipeToRead({
  label,
  count,
  confirmText,
  onConfirm,
  children,
}: {
  label: string;
  /** How many articles it would mark, for the question. */
  count?: number;
  /** The question to ask; without it the button acts at once (one article). */
  confirmText?: (count: number) => string;
  onConfirm: () => void;
  children: React.ReactNode;
}) {
  const [open, setOpen] = useState(false);
  const [dx, setDx] = useState(0);
  const start = useRef<number | null>(null);
  const width = 128;

  const close = () => {
    setOpen(false);
    setDx(0);
  };

  return (
    <div className="relative overflow-hidden">
      <button
        type="button"
        onClick={() => {
          if (confirmText && !window.confirm(confirmText(count ?? 0))) return;
          onConfirm();
          close();
        }}
        className="absolute inset-y-0 right-0 flex w-[128px] items-center justify-center bg-pink px-2 text-center text-[12.5px] font-bold text-white"
        tabIndex={open ? 0 : -1}
        aria-hidden={!open}
      >
        {label}
      </button>
      <div
        onTouchStart={(event) => {
          start.current = event.touches[0]?.clientX ?? null;
        }}
        onTouchMove={(event) => {
          if (start.current === null) return;
          const x = event.touches[0]?.clientX;
          if (x === undefined) return;
          const delta = Math.min(0, x - start.current);
          setDx(Math.max(-width, delta));
        }}
        onTouchEnd={() => {
          setOpen(dx < -width / 3);
          setDx(0);
          start.current = null;
        }}
        onClick={() => {
          if (open) close();
        }}
        style={{ transform: `translateX(${open ? -width : dx}px)` }}
        className="relative bg-surface transition-transform duration-150"
      >
        {children}
      </div>
    </div>
  );
}

/** Long press without swallowing the tap: the row still opens on a quick tap. */
function useLongPress(action: () => void) {
  const timer = useRef<number | null>(null);
  const start = () => {
    timer.current = window.setTimeout(() => {
      timer.current = null;
      action();
    }, 500);
  };
  const cancel = () => {
    if (timer.current !== null) window.clearTimeout(timer.current);
    timer.current = null;
  };
  return { onTouchStart: start, onTouchEnd: cancel, onTouchMove: cancel, onTouchCancel: cancel };
}

/** A row that can also be held: the long press opens the same question a right click does. */
function Pressable({ onLongPress, children }: { onLongPress: () => void; children: React.ReactNode }) {
  const handlers = useLongPress(onLongPress);
  return (
    <div
      {...handlers}
      onContextMenu={(event) => {
        event.preventDefault();
        onLongPress();
      }}
    >
      {children}
    </div>
  );
}

function Switch({ label, on, onClick }: { label: string; on: boolean; onClick: () => void }) {
  return (
    <button
      type="button"
      onClick={onClick}
      aria-pressed={on}
      className={clsx(
        "flex h-7 items-center rounded-lg border px-2 text-[12px] font-semibold",
        on ? "border-pink/40 bg-pink-tint text-pink-ink" : "border-line text-muted",
      )}
    >
      {label}
    </button>
  );
}

/** The address to show and open: the article's own when the feed only carried a wrapper. */
function showUrl(article: { url: string; resolvedUrl: string | null }): string {
  return (article.resolvedUrl ?? article.url).replace(/^https?:\/\//, "");
}

function MobileRow({
  entry,
  language,
  showFeed,
  onOpen,
  onStar,
}: {
  entry: FeedEntry;
  language: string;
  showFeed: boolean;
  onOpen: () => void;
  onStar: () => void;
}) {
  return (
    <li className="border-b border-hairline last:border-b-0">
      <div className="flex items-start gap-3 px-4 py-3">
        <div className="min-w-0 flex-1">
          {(showFeed || !entry.seen) && (
            <p className="flex items-center gap-1.5 text-[12.5px] text-muted">
              <span aria-hidden className={clsx("size-2 shrink-0 rounded-full", entry.seen ? "bg-line" : "bg-pink")} />
              <span className="min-w-0 truncate">{entry.feedTitle}</span>
            </p>
          )}
          <button type="button" onClick={onOpen} className="mt-1 block w-full text-left focus-visible:outline-none">
            <p className={clsx("text-[16px] leading-snug", entry.seen ? "font-medium text-ink/80" : "font-bold")}>
              {entry.title}
            </p>
            {entry.summary && (
              <p className="mt-1 line-clamp-3 text-[13.5px] leading-snug text-muted">{entry.summary}</p>
            )}
            <p className="mt-1.5 text-[12px] text-faint">{published(entry.publishedAt, language)}</p>
          </button>
        </div>
        <StarButton starred={entry.starred} onToggle={onStar} />
      </div>
    </li>
  );
}
