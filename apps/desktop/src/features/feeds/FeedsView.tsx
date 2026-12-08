import clsx from "clsx";
import { Button, Icon, IconButton, ICONS } from "@uwusuite/design";
import { backend } from "@/backend/backend";
import { copyText } from "@/lib/clipboard";
import { toast } from "@/state/toasts";
import { useEffect, useMemo, useRef, useState } from "react";
import type { FeedEntry } from "@/backend/types";
import { useT } from "@/i18n";
import { openExternal } from "@/lib/platform";
import { quotableHtml } from "@/lib/safeHtml";
import { useUi } from "@/state/ui";
import { ago, published } from "./format";
import { useFeedAccount, useFeedActions, useFeedArticle, useFeedEntries, useFeedTree, feedViewTitle } from "./useFeeds";

/**
 * The articles of one view: the list on the left with the view's title above it, the opened
 * article on the right. A separate pane from mail, so mail reading is untouched.
 */
export function FeedsView() {
  const { t, i18n } = useT();
  const { account } = useFeedAccount();
  const view = useUi((s) => s.feedView);
  const [search, setSearch] = useState("");
  // Which article is open, and in which list it was opened: a list change drops it.
  const [open, setOpen] = useState<{ key: string; id: number } | null>(null);
  // Two switches over the list, in every view: only unread, and which way round the time runs.
  const [unreadOnly, setUnreadOnly] = useState(true);
  const [oldestFirst, setOldestFirst] = useState(false);
  const [limit, setLimit] = useState(100);
  const effective = view ?? { kind: "all" as const };
  const listKey =
    effective.kind === "feed" || effective.kind === "category" ? `${effective.kind}:${effective.id}` : effective.kind;
  const openId = open && open.key === listKey ? open.id : null;
  const { data, isPending, refetch } = useFeedEntries(account?.id, effective, {
    search,
    unreadOnly,
    oldestFirst,
    limit,
  });
  const { data: article } = useFeedArticle(account?.id, openId);
  const { data: tree } = useFeedTree(account?.id);
  const { mark, refreshFeeds, sync } = useFeedActions();
  // What the AI said about the open article, and whether it is still thinking.
  const [assist, setAssist] = useState<{
    kind: "summary" | "translate";
    text: string;
    busy: boolean;
    error: string | null;
  } | null>(null);

  const entries = useMemo(() => data?.entries ?? [], [data]);
  const listRef = useRef<HTMLUListElement | null>(null);
  // Opening another article drops whatever the AI said about the last one.
  const openArticle = (next: { key: string; id: number } | null) => {
    setOpen(next);
    setAssist(null);
  };
  // How wide the list is: remembered on this device, like the mail panes.
  const [listWidth, setListWidth] = useState(() => {
    const saved = Number(localStorage.getItem("uumail.feedListWidth"));
    return Number.isFinite(saved) && saved >= 320 && saved <= 720 ? saved : 420;
  });
  const drag = useRef<{ startX: number; startWidth: number } | null>(null);
  useEffect(() => {
    listRef.current?.scrollTo({ top: 0 });
  }, [entries[0]?.id]);
  // The number beside the title is the one the sidebar shows (the server's count for this
  // scope); the list itself only ever holds a page of it.
  const total =
    effective.kind === "feed"
      ? (tree?.feeds.find((feed) => feed.id === effective.id)?.unread ?? entries.length)
      : effective.kind === "category"
        ? (tree?.categories.find((category) => category.id === effective.id)?.unread ?? entries.length)
        : (tree?.unread ?? entries.length);
  const title = feedViewTitle(effective);
  const singleFeed = effective.kind === "feed";

  // Opening an article marks it read: here, and on the server.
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

  const markEverything = () => {
    if (!account) return;
    // Only what is on screen: the next page comes when the list is asked for it again.
    const unread = entries.filter((entry) => !entry.seen).map((entry) => entry.id);
    if (unread.length === 0) return;
    if (!window.confirm(t("feeds.markLoadedConfirm", { count: unread.length }))) return;
    mark.mutate({ accountId: account.id, ids: unread, read: true }, { onSuccess: () => void refetch() });
  };

  if (!account) {
    return (
      <div className="flex flex-1 flex-col items-center justify-center gap-3 p-8 text-center">
        <Icon icon={ICONS.feed} size="lg" className="text-pink" />
        <p className="text-[14px] font-semibold">{t("feeds.noneTitle")}</p>
        <p className="max-w-[420px] text-[13px] text-muted">{t("feeds.noneBody")}</p>
        <Button variant="primary" size="sm" onClick={() => useUi.getState().openSettings("accounts")}>
          {t("feeds.connect")}
        </Button>
      </div>
    );
  }

  return (
    <div className="flex min-h-0 min-w-0 flex-1 gap-3">
      <section
        className="flex min-w-0 shrink-0 flex-col overflow-hidden rounded-[22px] border border-hairline bg-surface max-lg:w-full"
        style={{ width: listWidth }}
      >
        <header className="flex shrink-0 flex-col gap-1.5 border-b border-hairline px-3 py-2">
          <div className="flex items-center gap-1.5">
            <h2 className="min-w-0 flex-1 truncate text-[15px] font-bold">{t(title)}</h2>
            <IconButton icon={ICONS.done} size="sm" label={t("feeds.markAllRead")} onClick={markEverything} />
            <IconButton
              icon={ICONS.refresh}
              size="sm"
              label={t("feeds.sync")}
              onClick={() => {
                sync.mutate(account.id);
                refreshFeeds.mutate(account.id);
                void refetch();
              }}
            />
          </div>
          <div className="flex items-center gap-1.5">
            <Toggle
              label={unreadOnly ? t("feeds.unread") : t("feeds.everything")}
              on={unreadOnly}
              onClick={() => setUnreadOnly((current) => !current)}
              title={t("feeds.filterFilter")}
            />
            <Toggle
              label={oldestFirst ? t("feeds.oldestFirst") : t("feeds.newestFirst")}
              on={oldestFirst}
              onClick={() => setOldestFirst((current) => !current)}
              title={t("feeds.sortBy")}
            />
            <span className="ml-auto text-[11.5px] text-faint">
              {t("feeds.loadedOf", { loaded: entries.length, total })}
              {account.lastSyncAt ? ` · ${t("feeds.syncedAgo", { when: ago(account.lastSyncAt, i18n.language) })}` : ""}
            </span>
            <label className="ml-auto flex h-7 max-w-[46%] min-w-0 items-center gap-1 rounded-lg border border-line px-2">
              <Icon icon={ICONS.search} size="xs" className="text-muted" />
              <input
                value={search}
                onChange={(event) => setSearch(event.target.value)}
                placeholder={t("feeds.search")}
                className="h-6 min-w-0 flex-1 bg-transparent text-[12px] placeholder:text-faint focus:outline-none"
              />
            </label>
          </div>
        </header>
        <ul
          ref={listRef}
          onScroll={(event) => {
            const list = event.currentTarget;
            if (list.scrollTop + list.clientHeight > list.scrollHeight - 400 && entries.length < total) {
              setLimit((current) => Math.min(current + 100, 500));
            }
          }}
          className="min-h-0 flex-1 overflow-y-auto"
        >
          {isPending && <li className="px-4 py-6 text-center text-[13px] text-muted">{t("common.loading")}</li>}
          {!isPending && entries.length === 0 && (
            <li className="px-4 py-6 text-center text-[13px] text-muted">{t("feeds.empty")}</li>
          )}
          {entries.map((entry) => (
            <ArticleRow
              key={entry.id}
              entry={entry}
              active={entry.id === openId}
              language={i18n.language}
              showFeed={!singleFeed}
              onOpen={() => openArticle({ key: listKey, id: entry.id })}
              onStar={() => mark.mutate({ accountId: account.id, ids: [entry.id], starred: !entry.starred })}
            />
          ))}
        </ul>
      </section>

      <div
        role="separator"
        aria-orientation="vertical"
        onPointerDown={(event) => {
          drag.current = { startX: event.clientX, startWidth: listWidth };
          event.currentTarget.setPointerCapture(event.pointerId);
        }}
        onPointerMove={(event) => {
          if (!drag.current) return;
          const next = Math.min(720, Math.max(320, drag.current.startWidth + event.clientX - drag.current.startX));
          setListWidth(next);
        }}
        onPointerUp={() => {
          if (!drag.current) return;
          drag.current = null;
          localStorage.setItem("uumail.feedListWidth", String(listWidth));
        }}
        className="w-1 shrink-0 cursor-col-resize rounded bg-transparent hover:bg-pink/40 max-lg:hidden"
      />
      <section className="min-w-0 flex-1 overflow-hidden rounded-[22px] border border-hairline bg-surface max-lg:hidden">
        {!openId ? (
          <p className="p-8 text-center text-[13px] text-muted">{t("feeds.pickArticle")}</p>
        ) : (
          <article className="flex h-full min-h-0 flex-col">
            <header className="flex shrink-0 items-start gap-2 border-b border-hairline px-5 py-3">
              <div className="min-w-0 flex-1">
                <h3 className="text-[21px] leading-snug font-bold">{article?.title ?? ""}</h3>
                <p className="mt-1 flex flex-wrap items-center gap-1.5 truncate text-[12.5px] text-muted">
                  <Icon icon={ICONS.feed} size="xs" className="text-muted" />
                  <span className="font-semibold">{article?.feedTitle}</span>
                  {article?.author ? <span>· {article.author}</span> : null}
                  {article ? <span>· {published(article.publishedAt, i18n.language)}</span> : null}
                </p>
                {article && (
                  <button
                    type="button"
                    title={t("feeds.openOriginal")}
                    onClick={() => void openExternal(article.resolvedUrl ?? article.url)}
                    onContextMenu={(event) => {
                      event.preventDefault();
                      void copyText(article.url).then(
                        () => toast(t("feeds.linkCopied"), "success"),
                        () => undefined,
                      );
                    }}
                    className="mt-1 block max-w-full truncate text-left text-[12px] text-pink-ink underline decoration-dotted hover:decoration-solid focus-visible:outline-none"
                  >
                    {showUrl(article)}
                  </button>
                )}
              </div>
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
              <IconButton
                icon={ICONS.favorite}
                size="sm"
                label={article?.starred ? t("feeds.unstar") : t("feeds.star")}
                className={article?.starred ? "text-account-amber" : "text-muted"}
                onClick={() =>
                  article && mark.mutate({ accountId: account.id, ids: [article.id], starred: !article.starred })
                }
              />
              <IconButton
                icon={ICONS.link}
                size="sm"
                label={t("feeds.openOriginal")}
                onClick={() => article && window.open(article.url, "_blank", "noopener,noreferrer")}
              />
              <IconButton
                icon={ICONS.mail}
                size="sm"
                label={t("feeds.markUnread")}
                onClick={() => {
                  if (!article) return;
                  mark.mutate({ accountId: account.id, ids: [article.id], read: false });
                  openArticle(null);
                }}
              />
            </header>
            {assist && (
              <section className="flex max-h-[40%] shrink-0 flex-col border-b border-hairline bg-pink-tint/30 px-5 py-2.5">
                <div className="flex items-center gap-2">
                  <Icon icon={ICONS.ai} size="sm" className="shrink-0 text-pink" />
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
            <div className="min-h-0 flex-1 overflow-y-auto px-6 py-5">
              {/* Third-party HTML: pictures stay out, styles are dropped, links open outside. */}
              <div
                className="article-body max-w-[74ch] text-[15px] leading-[1.7]"
                dangerouslySetInnerHTML={{ __html: quotableHtml(article?.html ?? "", { foreign: true }) }}
              />
            </div>
          </article>
        )}
      </section>
    </div>
  );
}

/** A two-state switch that looks like a button: on is pink, off is quiet. */
function Toggle({ label, on, onClick, title }: { label: string; on: boolean; onClick: () => void; title: string }) {
  return (
    <button
      type="button"
      onClick={onClick}
      title={title}
      aria-pressed={on}
      className={clsx(
        "flex h-7 items-center gap-1 rounded-lg border px-2 text-[12px] font-semibold transition-colors focus-visible:shadow-focus focus-visible:outline-none",
        on ? "border-pink/40 bg-pink-tint text-pink-ink" : "border-line text-muted hover:bg-pink-tint/40",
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

function ArticleRow({
  entry,
  active,
  language,
  showFeed,
  onOpen,
  onStar,
}: {
  entry: FeedEntry;
  active: boolean;
  language: string;
  showFeed: boolean;
  onOpen: () => void;
  onStar: () => void;
}) {
  const { t } = useT();
  return (
    <li>
      <div
        className={clsx(
          "flex w-full min-w-0 items-start gap-2 border-b border-hairline py-2.5 pr-3 pl-3 transition-colors",
          active ? "border-l-2 border-l-pink bg-pink-tint" : "border-l-2 border-l-transparent hover:bg-pink-tint/40",
        )}
      >
        <span
          aria-hidden
          className={clsx("mt-2 size-2 shrink-0 rounded-full", entry.seen ? "bg-transparent" : "bg-pink")}
        />
        <button type="button" onClick={onOpen} className="min-w-0 flex-1 text-left focus-visible:outline-none">
          <p
            className={clsx(
              "line-clamp-2 text-[14px] leading-snug",
              entry.seen ? "font-medium text-ink/85" : "font-bold",
              active && "text-pink-ink",
            )}
          >
            {entry.title}
          </p>
          <p className="mt-1 flex items-center gap-1.5 text-[11.5px] text-muted">
            {showFeed && <span className="max-w-[45%] truncate font-semibold">{entry.feedTitle}</span>}
            {showFeed && <span aria-hidden>·</span>}
            <span className="shrink-0">{ago(entry.publishedAt, language)}</span>
          </p>
        </button>
        <IconButton
          icon={ICONS.favorite}
          size="sm"
          label={entry.starred ? t("feeds.unstar") : t("feeds.star")}
          className={entry.starred ? "text-account-amber" : "text-muted"}
          onClick={onStar}
        />
      </div>
    </li>
  );
}
