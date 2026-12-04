import clsx from "clsx";
import { Icon, ICONS, type IconProps } from "@uwusuite/design";
import { useState } from "react";
import { useT } from "@/i18n";
import { useUi } from "@/state/ui";
import { useFeedAccount, useFeedTree } from "./useFeeds";

/** One clickable line of the sidebar, with its unread count. */
function Line({
  label,
  count,
  active,
  icon,
  indent,
  onClick,
  title,
}: {
  label: string;
  count?: number;
  active: boolean;
  icon: IconProps["icon"];
  indent?: boolean;
  onClick: () => void;
  title?: string;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      title={title}
      aria-current={active ? "page" : undefined}
      className={clsx(
        "group flex h-9 w-full min-w-0 items-center gap-3 rounded-xl text-left text-[13.5px] transition-colors",
        indent ? "pr-3 pl-9" : "px-3",
        active ? "bg-pink-tint font-semibold text-pink-ink" : "text-ink/85 hover:bg-pink-tint/50",
      )}
    >
      <Icon icon={icon} size="md" className={clsx("shrink-0", active ? "text-pink" : "text-muted")} />
      <span className="min-w-0 flex-1 truncate">{label}</span>
      {count !== undefined && count > 0 && (
        <span className="shrink-0 rounded-full bg-pink px-1.5 text-[11px] font-bold text-white">{count}</span>
      )}
    </button>
  );
}

/**
 * The Miniflux part of the mail sidebar: the three fixed views, then the categories and feeds the
 * server knows. Selecting one shows that list of articles instead of mail.
 */
export function FeedNav() {
  const { t } = useT();
  const { account } = useFeedAccount();
  const view = useUi((s) => s.feedView);
  const select = useUi((s) => s.selectFeedView);
  const openSettings = useUi((s) => s.openSettings);
  const { data: tree } = useFeedTree(account?.id);
  const [open, setOpen] = useState<Set<number>>(new Set());

  if (!account) {
    return (
      <section className="flex flex-col gap-0.5">
        <p className="px-3 pb-1 text-[12px] font-bold tracking-wide text-muted uppercase">Miniflux</p>
        <Line label={t("feeds.connect")} active={false} icon={ICONS.add} onClick={() => openSettings("accounts")} />
      </section>
    );
  }

  const categories = tree?.categories ?? [];
  const feeds = tree?.feeds ?? [];
  const toggle = (id: number) =>
    setOpen((current) => {
      const next = new Set(current);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });

  return (
    <section className="flex flex-col gap-0.5" aria-label="Miniflux">
      <p className="flex items-center gap-1.5 px-3 pb-1 text-[12px] font-bold tracking-wide text-muted uppercase">
        <Icon icon={ICONS.feed} size="sm" className="text-muted" />
        <span className="min-w-0 flex-1 truncate normal-case">Miniflux · {account.name}</span>
      </p>
      <Line
        label={t("feeds.unread")}
        count={tree?.unread ?? account.unread}
        active={view?.kind === "unread"}
        icon={ICONS.mail}
        onClick={() => select({ kind: "unread" })}
      />
      <Line
        label={t("feeds.starred")}
        active={view?.kind === "starred"}
        icon={ICONS.favorite}
        onClick={() => select({ kind: "starred" })}
      />
      <Line
        label={t("feeds.all")}
        active={view?.kind === "all"}
        icon={ICONS.allMailboxes}
        onClick={() => select({ kind: "all" })}
      />
      {categories.map((category) => (
        <div key={category.id} className="flex flex-col gap-0.5">
          <button
            type="button"
            onClick={() => {
              toggle(category.id);
              select({ kind: "category", id: category.id, title: category.title });
            }}
            className={clsx(
              "flex h-9 w-full min-w-0 items-center gap-2 rounded-xl px-3 text-left text-[13.5px] transition-colors",
              view?.kind === "category" && view.id === category.id
                ? "bg-pink-tint font-semibold text-pink-ink"
                : "text-ink/85 hover:bg-pink-tint/50",
            )}
          >
            <Icon
              icon={open.has(category.id) ? ICONS.expand : ICONS.collapse}
              size="sm"
              className="shrink-0 text-muted"
            />
            <span className="min-w-0 flex-1 truncate font-semibold">{category.title}</span>
            {category.unread > 0 && (
              <span className="shrink-0 rounded-full bg-pink px-1.5 text-[11px] font-bold text-white">
                {category.unread}
              </span>
            )}
          </button>
          {open.has(category.id) &&
            feeds
              .filter((feed) => feed.categoryId === category.id)
              .map((feed) => (
                <Line
                  key={feed.id}
                  label={feed.title}
                  count={feed.unread}
                  indent
                  icon={ICONS.feed}
                  active={view?.kind === "feed" && view.id === feed.id}
                  title={feed.error ?? feed.siteUrl ?? feed.feedUrl}
                  onClick={() => select({ kind: "feed", id: feed.id, title: feed.title, categoryId: category.id })}
                />
              ))}
        </div>
      ))}
      {feeds
        .filter((feed) => feed.categoryId === null || !categories.some((category) => category.id === feed.categoryId))
        .map((feed) => (
          <Line
            key={feed.id}
            label={feed.title}
            count={feed.unread}
            indent
            icon={ICONS.feed}
            active={view?.kind === "feed" && view.id === feed.id}
            title={feed.error ?? feed.siteUrl ?? feed.feedUrl}
            onClick={() => select({ kind: "feed", id: feed.id, title: feed.title, categoryId: null })}
          />
        ))}
    </section>
  );
}
