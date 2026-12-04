import clsx from "clsx";
import { Button, Icon, IconButton, ICONS } from "@uwusuite/design";
import { useEffect, useState } from "react";
import { backend } from "@/backend/backend";
import type { FeedEntry } from "@/backend/types";
import { useT } from "@/i18n";
import { copyText } from "@/lib/clipboard";
import { openExternal } from "@/lib/platform";
import { quotableHtml } from "@/lib/safeHtml";
import { toast } from "@/state/toasts";
import { useUi } from "@/state/ui";
import { ago, published } from "./format";
import { useFeedAccount, useFeedActions, useFeedArticle, useFeedEntries, useFeedTree, feedViewTitle } from "./useFeeds";
import { SwipeRow } from "../mobile/SwipeRow";

/** "4h" — the narrow relative time the list shows next to a title. */
function when(publishedAt: number, language: string): string {
  return ago(publishedAt, language);
}

/**
 * Feeds on a phone: the subscriptions as a full screen, then the articles of the chosen one, then
 * the article itself. Back walks the same way, and marking read refills the list by itself.
 */
export function MobileFeeds({ onBack }: { onBack: () => void }) {
  const { t, i18n } = useT();
  const { account } = useFeedAccount();
  const view = useUi((s) => s.feedView);
  const select = useUi((s) => s.selectFeedView);
  const openSettings = useUi((s) => s.openSettings);
  const { data: tree } = useFeedTree(account?.id);
  const [search, setSearch] = useState("");
  const [unreadOnly, setUnreadOnly] = useState(true);
  const [oldestFirst, setOldestFirst] = useState(false);
  const [openId, setOpenId] = useState<number | null>(null);
  // A page at a time: the end of the list asks for the next one.
  const [limit, setLimit] = useState(100);
  const [openCategories, setOpenCategories] = useState<Set<number>>(new Set());
  const effective = view ?? { kind: "all" as const };
  const { data, isPending, refetch } = useFeedEntries(account?.id, effective, {
    search,
    unreadOnly,
    oldestFirst,
    limit,
  });
  const { data: article } = useFeedArticle(account?.id, openId);
  const { mark, markAll, sync } = useFeedActions();
  const [assist, setAssist] = useState<{
    kind: "summary" | "translate";
    text: string;
    busy: boolean;
    error: string | null;
  } | null>(null);

  const entries = data?.entries ?? [];
  const total = data?.total ?? entries.length;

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
              setOpenId(null);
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
          <IconButton
            icon={ICONS.favorite}
            size="sm"
            label={article.starred ? t("feeds.unstar") : t("feeds.star")}
            className={article.starred ? "text-pink" : undefined}
            onClick={() => mark.mutate({ accountId: account.id, ids: [article.id], starred: !article.starred })}
          />
          <IconButton
            icon={ICONS.link}
            size="sm"
            label={t("feeds.openOriginal")}
            onClick={() => window.open(article.url, "_blank", "noopener,noreferrer")}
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
          <button
            type="button"
            onClick={() => void openExternal(article.url)}
            onContextMenu={(event) => {
              event.preventDefault();
              void copyText(article.url).then(
                () => toast(t("feeds.linkCopied"), "success"),
                () => undefined,
              );
            }}
            className="mt-1 block max-w-full truncate text-left text-[12px] text-pink-ink underline decoration-dotted"
          >
            {article.url.replace(/^https?:\/\//, "")}
          </button>
          <div
            className="article-body mt-3 text-[15px] leading-[1.7]"
            dangerouslySetInnerHTML={{ __html: quotableHtml(article.html, { foreign: true }) }}
          />
        </div>
      </div>
    );
  }

  // Without a chosen view: the subscriptions, as a screen of their own.
  if (!view) {
    const categories = tree?.categories ?? [];
    const feeds = (tree?.feeds ?? []).filter((feed) => feed.unread > 0);
    return (
      <div className="flex h-full flex-col bg-surface">
        <header className="flex shrink-0 items-center gap-2 border-b border-hairline px-3 py-2">
          <IconButton icon={ICONS.back} size="sm" label={t("feeds.backToMail")} onClick={onBack} />
          <h2 className="min-w-0 flex-1 truncate text-[15px] font-bold">Miniflux · {account.name}</h2>
          <IconButton icon={ICONS.refresh} size="sm" label={t("feeds.sync")} onClick={() => sync.mutate(account.id)} />
        </header>
        <div className="min-h-0 flex-1 overflow-y-auto p-2">
          <Row
            label={t("feeds.all")}
            count={tree?.unread ?? account.unread}
            icon={ICONS.allMailboxes}
            onClick={() => select({ kind: "all" })}
          />
          <Row label={t("feeds.starred")} icon={ICONS.favorite} onClick={() => select({ kind: "starred" })} />
          {categories
            .filter((category) => category.unread > 0)
            .map((category) => (
              <div key={category.id} className="flex flex-col">
                <Row
                  label={category.title}
                  count={category.unread}
                  icon={openCategories.has(category.id) ? ICONS.collapse : ICONS.expand}
                  onClick={() =>
                    setOpenCategories((current) => {
                      const next = new Set(current);
                      if (next.has(category.id)) next.delete(category.id);
                      else next.add(category.id);
                      return next;
                    })
                  }
                  onOpen={() => select({ kind: "category", id: category.id, title: category.title })}
                />
                {openCategories.has(category.id) &&
                  feeds
                    .filter((feed) => feed.categoryId === category.id)
                    .map((feed) => (
                      <Row
                        key={feed.id}
                        label={feed.title}
                        count={feed.unread}
                        indent
                        onClick={() =>
                          select({ kind: "feed", id: feed.id, title: feed.title, categoryId: category.id })
                        }
                      />
                    ))}
              </div>
            ))}
          {feeds
            .filter((feed) => feed.categoryId === null)
            .map((feed) => (
              <Row
                key={feed.id}
                label={feed.title}
                count={feed.unread}
                indent
                onClick={() => select({ kind: "feed", id: feed.id, title: feed.title, categoryId: null })}
              />
            ))}
        </div>
      </div>
    );
  }

  // The list of the chosen view.
  return (
    <div className="flex h-full flex-col bg-surface">
      <header className="flex shrink-0 flex-col gap-1 border-b border-hairline px-3 py-1.5">
        <div className="flex items-center gap-1.5">
          <IconButton icon={ICONS.back} size="sm" label={t("feeds.backToSubscriptions")} onClick={() => select(null)} />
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
      <ul className="min-h-0 flex-1 overflow-y-auto">
        {isPending && <li className="px-4 py-6 text-center text-[13px] text-muted">{t("common.loading")}</li>}
        {!isPending && entries.length === 0 && (
          <li className="px-4 py-6 text-center text-[13px] text-muted">{t("feeds.empty")}</li>
        )}
        {entries.map((entry) => (
          <SwipeRow
            key={entry.id}
            right="flag"
            left="read"
            unread={!entry.seen}
            onSwipe={(action) =>
              mark.mutate(
                action === "flag"
                  ? { accountId: account.id, ids: [entry.id], starred: !entry.starred }
                  : { accountId: account.id, ids: [entry.id], read: !entry.seen },
              )
            }
            onLongPress={() => setOpenId(entry.id)}
            selecting={false}
          >
            <MobileRow
              entry={entry}
              language={i18n.language}
              showFeed={effective.kind !== "feed"}
              onOpen={() => setOpenId(entry.id)}
              onStar={() => mark.mutate({ accountId: account.id, ids: [entry.id], starred: !entry.starred })}
            />
          </SwipeRow>
        ))}
        {entries.length < total && (
          <li className="py-3 text-center">
            <Button size="sm" variant="ghost" onClick={() => setLimit((current) => Math.min(current + 100, 500))}>
              {t("feeds.loadMore")}
            </Button>
          </li>
        )}
      </ul>
    </div>
  );
}

function Row({
  label,
  count,
  icon,
  indent,
  onClick,
  onOpen,
}: {
  label: string;
  count?: number;
  icon?: React.ComponentProps<typeof Icon>["icon"];
  indent?: boolean;
  onClick: () => void;
  /** A category opens on its chevron; the title itself chooses it. */
  onOpen?: () => void;
}) {
  if (onOpen) {
    return (
      <div className="flex items-center">
        <button
          type="button"
          aria-label={label}
          onClick={onClick}
          className="grid size-11 shrink-0 place-items-center text-muted"
        >
          <Icon icon={icon ?? ICONS.expand} size="sm" />
        </button>
        <button
          type="button"
          onClick={onOpen}
          className="flex h-11 min-w-0 flex-1 items-center gap-3 pr-3 text-left text-[14px] hover:bg-pink-tint/50"
        >
          <span className="min-w-0 flex-1 truncate">{label}</span>
          {count !== undefined && count > 0 && (
            <span className="shrink-0 rounded-full bg-pink px-1.5 text-[11px] font-bold text-white">{count}</span>
          )}
        </button>
      </div>
    );
  }
  return (
    <button
      type="button"
      onClick={onClick}
      className={clsx(
        "flex h-11 w-full min-w-0 items-center gap-3 rounded-xl text-left text-[14px] hover:bg-pink-tint/50",
        indent ? "pr-3 pl-8" : "px-3",
      )}
    >
      {icon && <Icon icon={icon} size="md" className="shrink-0 text-muted" />}
      <span className="min-w-0 flex-1 truncate">{label}</span>
      {count !== undefined && count > 0 && (
        <span className="shrink-0 rounded-full bg-pink px-1.5 text-[11px] font-bold text-white">{count}</span>
      )}
    </button>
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
  // A long press could open the star menu; for now the star is a tap on the right.
  return (
    <li className="border-b border-hairline">
      <div className="flex items-start gap-2 px-3 py-2.5">
        <span
          aria-hidden
          className={clsx("mt-2 size-2 shrink-0 rounded-full", entry.seen ? "bg-transparent" : "bg-pink")}
        />
        <button type="button" onClick={onOpen} className="min-w-0 flex-1 text-left">
          <p
            className={clsx(
              "line-clamp-2 text-[14.5px] leading-snug",
              entry.seen ? "font-medium text-ink/85" : "font-bold",
            )}
          >
            {entry.title}
          </p>
          <p className="mt-1 flex items-center gap-1.5 text-[11.5px] text-muted">
            {showFeed && <span className="max-w-[50%] truncate font-semibold">{entry.feedTitle}</span>}
            {showFeed && <span aria-hidden>·</span>}
            <span>{when(entry.publishedAt, language)}</span>
          </p>
        </button>
        <IconButton
          icon={ICONS.favorite}
          size="sm"
          label={entry.starred ? "unstar" : "star"}
          className={entry.starred ? "text-pink" : "text-muted"}
          onClick={onStar}
        />
      </div>
    </li>
  );
}
