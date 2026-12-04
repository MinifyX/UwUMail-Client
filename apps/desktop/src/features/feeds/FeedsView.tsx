import clsx from "clsx";
import { Button, Icon, IconButton, ICONS } from "@uwusuite/design";
import { useEffect, useMemo, useState } from "react";
import type { FeedEntry } from "@/backend/types";
import { useT } from "@/i18n";
import { formatLongDate } from "@/lib/format";
import { quotableHtml } from "@/lib/safeHtml";
import { useUi } from "@/state/ui";
import { useFeedAccount, useFeedActions, useFeedArticle, useFeedEntries, feedViewTitle } from "./useFeeds";

/** When an article came out, in the reader's language. */
function when(publishedAt: number, language: string): string {
  const date = new Date(publishedAt * 1000);
  const today = new Date();
  const sameDay = date.toDateString() === today.toDateString();
  return sameDay
    ? date.toLocaleTimeString(language, { hour: "2-digit", minute: "2-digit" })
    : date.toLocaleDateString(language, { day: "numeric", month: "short" });
}

/**
 * The articles of one view: list on the left, the opened article on the right. A separate pane
 * from mail, so the mail lists keep working exactly as before.
 */
export function FeedsView({ onClose }: { onClose: () => void }) {
  const { t, i18n } = useT();
  const { account } = useFeedAccount();
  const view = useUi((s) => s.feedView);
  const [search, setSearch] = useState("");
  const [openId, setOpenId] = useState<number | null>(null);
  const { data, isPending, refetch } = useFeedEntries(account?.id, view ?? { kind: "unread" }, search);
  const { data: article } = useFeedArticle(account?.id, openId);
  const { mark, markAll, refreshFeeds, sync } = useFeedActions();

  const entries = useMemo(() => data?.entries ?? [], [data]);
  const total = data?.total ?? entries.length;
  const title = view ? feedViewTitle(view) : "feeds.unread";

  // Opening an article marks it read: here, and on the server.
  useEffect(() => {
    if (!openId || !account) return;
    const entry = entries.find((candidate) => candidate.id === openId);
    if (!entry || entry.seen) return;
    mark.mutate({ accountId: account.id, ids: [openId], read: true });
    // Only when the open article changes.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [openId, account?.id]);

  const markEverything = () => {
    if (!account || !view) return;
    const count = total;
    if (!window.confirm(t("feeds.markAllConfirm", { count, view: t(title) }))) return;
    markAll.mutate({
      accountId: account.id,
      feedId: view.kind === "feed" ? view.id : undefined,
      categoryId: view.kind === "category" ? view.id : undefined,
    });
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
    <div className="flex min-h-0 flex-1 gap-3 py-2 pr-3 pb-3">
      <section className="flex w-[380px] min-w-0 shrink-0 flex-col overflow-hidden rounded-[22px] border border-hairline bg-surface max-lg:w-full">
        <header className="flex shrink-0 items-center gap-2 border-b border-hairline px-3 py-2">
          <IconButton icon={ICONS.back} size="sm" label={t("feeds.backToMail")} onClick={onClose} />
          <div className="min-w-0 flex-1">
            <h2 className="truncate text-[15px] font-bold">{t(title)}</h2>
            <p className="truncate text-[12px] text-muted">
              {t("feeds.count", { count: total })} · {account.name}
            </p>
          </div>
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
          <IconButton icon={ICONS.done} size="sm" label={t("feeds.markAllRead")} onClick={markEverything} />
        </header>
        <div className="shrink-0 border-b border-hairline px-3 py-2">
          <label className="flex items-center gap-2 rounded-control border border-line bg-surface px-2">
            <Icon icon={ICONS.search} size="sm" className="text-muted" />
            <input
              value={search}
              onChange={(event) => setSearch(event.target.value)}
              placeholder={t("feeds.search")}
              className="h-8 min-w-0 flex-1 bg-transparent text-[13px] placeholder:text-faint focus:outline-none"
            />
            {search && (
              <IconButton icon={ICONS.close} size="sm" label={t("common.clear")} onClick={() => setSearch("")} />
            )}
          </label>
        </div>
        <ul className="min-h-0 flex-1 overflow-y-auto">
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
              onOpen={() => setOpenId(entry.id)}
              onStar={() => mark.mutate({ accountId: account.id, ids: [entry.id], starred: !entry.starred })}
            />
          ))}
        </ul>
      </section>

      <section className="min-w-0 flex-1 overflow-hidden rounded-[22px] border border-hairline bg-surface max-lg:hidden">
        {!openId ? (
          <p className="p-8 text-center text-[13px] text-muted">{t("feeds.pickArticle")}</p>
        ) : (
          <article className="flex h-full min-h-0 flex-col">
            <header className="flex shrink-0 items-start gap-2 border-b border-hairline px-5 py-3">
              <div className="min-w-0 flex-1">
                <h3 className="text-[17px] leading-snug font-bold">{article?.title ?? ""}</h3>
                <p className="mt-1 truncate text-[12.5px] text-muted">
                  {article?.feedTitle}
                  {article?.author ? ` · ${article.author}` : ""}
                  {article
                    ? ` · ${formatLongDate(new Date(article.publishedAt * 1000).toISOString(), i18n.language)}`
                    : ""}
                </p>
              </div>
              <IconButton
                icon={ICONS.favorite}
                size="sm"
                label={article?.starred ? t("feeds.unstar") : t("feeds.star")}
                className={article?.starred ? "text-pink" : undefined}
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
                  setOpenId(null);
                }}
              />
            </header>
            <div className="min-h-0 flex-1 overflow-y-auto px-5 py-4">
              {/* Third-party HTML: pictures stay out, styles are dropped, links open outside. */}
              <div
                className="article-body max-w-[74ch] text-[14.5px] leading-relaxed"
                dangerouslySetInnerHTML={{ __html: quotableHtml(article?.html ?? "", { foreign: true }) }}
              />
            </div>
          </article>
        )}
      </section>
    </div>
  );
}

function ArticleRow({
  entry,
  active,
  language,
  onOpen,
  onStar,
}: {
  entry: FeedEntry;
  active: boolean;
  language: string;
  onOpen: () => void;
  onStar: () => void;
}) {
  const { t } = useT();
  return (
    <li>
      <div
        className={clsx(
          "flex w-full min-w-0 items-start gap-2 border-b border-hairline px-3 py-2.5 text-left transition-colors",
          active ? "bg-pink-tint" : "hover:bg-pink-tint/40",
        )}
      >
        <span
          aria-hidden
          className={clsx("mt-2 size-2 shrink-0 rounded-full", entry.seen ? "bg-transparent" : "bg-pink")}
        />
        <button type="button" onClick={onOpen} className="min-w-0 flex-1 text-left focus-visible:outline-none">
          <p className={clsx("truncate text-[13px]", entry.seen ? "text-muted" : "font-semibold")}>{entry.feedTitle}</p>
          <p className="line-clamp-2 text-[14px] font-semibold">{entry.title}</p>
          {entry.summary && <p className="mt-0.5 line-clamp-2 text-[12.5px] text-muted">{entry.summary}</p>}
          <p className="mt-1 text-[11.5px] text-faint">{when(entry.publishedAt, language)}</p>
        </button>
        <IconButton
          icon={ICONS.favorite}
          size="sm"
          label={entry.starred ? t("feeds.unstar") : t("feeds.star")}
          className={entry.starred ? "text-pink" : "text-muted"}
          onClick={onStar}
        />
      </div>
    </li>
  );
}
