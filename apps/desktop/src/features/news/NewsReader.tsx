import { Button, EmptyState, IconButton, ICONS, Spinner } from "@uwusuite/design";
import { useMemo, useState } from "react";
import { nativeMobile } from "@/backend/mobile";
import type { Message, NewsItem } from "@/backend/types";
import { NyuScene } from "@/components/nyu/scenes";
import { LoadFailed } from "@/components/ui/LoadFailed";
import { useT } from "@/i18n";
import { formatFullDate } from "@/lib/format";
import { openExternal } from "@/lib/platform";
import { useAccounts, useThread } from "@/lib/queries";
import { useResolvedTheme } from "@/lib/theme";
import { toast } from "@/state/toasts";
import { MessageBody, resolveAppearance } from "../mail/MessageBody";
import { MessageView } from "../mail/MessageView";
import { itemDate, sourceName, webLink, withPictures } from "./news";
import { useNewsActions, useNewsEmail, useNewsItem, useNewsPictures, useNewsSources } from "./useNews";

/** The item as a mail, so the mail display shows it: same sanitizing, sandbox, links and dark mode. */
function asMessage(item: NewsItem, accountId: string, html: string, from: string): Message {
  return {
    id: `news:${item.id}`,
    threadId: `news:${item.id}`,
    accountId,
    folderId: "",
    from: { name: from, email: "" },
    to: [],
    cc: [],
    replyTo: [],
    subject: item.title,
    date: itemDate(item),
    flags: { seen: true, flagged: false, answered: false, draft: false },
    snippet: item.summary,
    bodyHtml: html,
    bodyText: null,
    hasRemoteContent: false,
    attachments: [],
  };
}

/** Shares the link: the system's sheet where there is one, else it is copied. */
async function share(item: NewsItem, copied: string) {
  const link = webLink(item.link);
  if (!link) return;
  if (navigator.share) {
    await navigator.share({ title: item.title, url: link }).catch(() => {});
    return;
  }
  await navigator.clipboard?.writeText(link);
  toast(copied, "success");
}

export function NewsReader({
  accountId,
  itemId,
  onBack,
  backClassName,
}: {
  accountId: string;
  itemId: string;
  onBack?: () => void;
  backClassName?: string;
}) {
  const { t, i18n } = useT();
  const { data: item, isError } = useNewsItem(accountId, itemId);
  const { data: sources = [] } = useNewsSources(accountId);
  const actions = useNewsActions(accountId);
  const source = sources.find((s) => s.id === item?.sourceId);
  const [fullText, setFullText] = useState(true);

  if (isError) return <EmptyState art={<NyuScene name="loadError" />} title={t("news.error.notFound")} />;
  if (!item)
    return (
      <div className="flex h-full items-center justify-center">
        <Spinner />
      </div>
    );
  const name = source ? sourceName(source) : "";

  return (
    <article aria-labelledby={`news-title-${item.id}`} className="flex h-full min-h-0 flex-col">
      <div role="toolbar" aria-label={t("news.actions")} className="flex items-center gap-1 px-3 pt-2">
        {onBack && <IconButton icon={ICONS.back} label={t("news.back")} onClick={onBack} className={backClassName} />}
        <span className="flex-1" />
        <IconButton
          icon={ICONS.unread}
          label={item.isRead ? t("news.markUnread") : t("news.markRead")}
          aria-pressed={!item.isRead}
          onClick={() => void actions.setRead(item, !item.isRead)}
        />
        <IconButton
          icon={ICONS.favorite}
          label={item.isStarred ? t("news.unstar") : t("news.star")}
          aria-pressed={item.isStarred}
          className={item.isStarred ? "text-accent-ink" : undefined}
          onClick={() => void actions.setStarred(item, !item.isStarred)}
        />
        {webLink(item.link) && nativeMobile && (
          <IconButton
            icon={ICONS.share}
            label={t("news.share")}
            onClick={() => void share(item, t("news.linkCopied"))}
          />
        )}
        {item.link && (
          <IconButton
            icon={ICONS.openExternal}
            label={t("news.openBrowser")}
            onClick={() => void openExternal(item.link!)}
          />
        )}
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto px-5 pb-8">
        <header className="mx-auto flex max-w-[720px] flex-col gap-1 pt-2 pb-4">
          <p className="text-[13px] text-muted">
            {name}
            {item.author && item.author !== name ? ` · ${item.author}` : ""} ·{" "}
            <time dateTime={itemDate(item)}>{formatFullDate(itemDate(item), i18n.language)}</time>
          </p>
          <h1 id={`news-title-${item.id}`} className="text-[24px] leading-tight font-extrabold tracking-[-0.01em]">
            {item.title}
          </h1>
          {item.hasFullText && item.fullTextHtml && (
            <Button size="sm" variant="ghost" className="self-start" onClick={() => setFullText((v) => !v)}>
              {fullText ? t("news.showFeed") : t("news.showFullText")}
            </Button>
          )}
        </header>
        <div className="mx-auto max-w-[720px]">
          {item.emailId ? (
            <Newsletter accountId={accountId} emailId={item.emailId} />
          ) : (
            <ItemBody
              accountId={accountId}
              item={item}
              html={(fullText && item.fullTextHtml) || item.contentHtml || ""}
              from={name}
            />
          )}
        </div>
      </div>
    </article>
  );
}

function ItemBody({ accountId, item, html, from }: { accountId: string; item: NewsItem; html: string; from: string }) {
  const { t } = useT();
  const theme = useResolvedTheme();
  const { loaded, ready } = useNewsPictures(accountId, html);
  const body = useMemo(() => (ready ? withPictures(html, loaded) : null), [ready, html, loaded]);
  // Not rebuilt when only its read or starred mark changes: that would load the frame again.
  const message = useMemo(
    () => (body === null ? null : asMessage(item, accountId, body, from)),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [body, item.id, accountId, from],
  );
  // Feeds bring no colors of their own (the server drops styles): dark follows the app.
  const appearance = useMemo(
    () => (message ? resolveAppearance(message, theme === "dark", "dark") : null),
    [message, theme],
  );
  if (!html.trim()) return <p className="text-[15px] text-muted">{item.summary || t("news.noContent")}</p>;
  if (!message || !appearance) return <Spinner />;
  return <MessageBody message={message} allowRemote={false} appearance={appearance} />;
}

/** A newsletter is its mail: shown as the mail reader shows it, once it is synced here. */
function Newsletter({ accountId, emailId }: { accountId: string; emailId: string }) {
  const { t } = useT();
  const email = useNewsEmail(accountId, emailId);
  const target = email.data;
  const mail = useThread(target?.threadId ?? null);
  const thread = mail.data;
  const { data: accounts = [] } = useAccounts();
  const message = thread?.messages.find((m) => m.id === target?.messageId) ?? thread?.messages.at(-1);
  const failed = email.isLoadingError ? email : mail.isLoadingError ? mail : null;
  if (failed) return <LoadFailed message={t("reader.error.title")} onRetry={() => void failed.refetch()} />;
  if (email.isPending || (target && !thread)) return <Spinner />;
  if (!message) return <p className="text-[15px] text-muted">{t("news.newsletterMissing")}</p>;
  // `detail` gives it the reader's one "…" (print, save, block, KI …); MessageView brings its assistant.
  return <MessageView message={message} accounts={accounts} collapsed={false} onExpand={() => {}} detail={thread} />;
}
