import clsx from "clsx";
import { Icon, ICONS, type IconProps } from "@uwusuite/design";
import { useState } from "react";
import { createPortal } from "react-dom";
import { useT } from "@/i18n";
import { useUi } from "@/state/ui";
import { useLongPressContextMenu } from "@/lib/longPress";
import { useFeedAccount, useFeedActions, useFeedTree } from "./useFeeds";

/** The head of the column: back to mail, what this list is, and where it lives. */
function Header({
  title,
  onBack,
  hint,
  hideEmpty,
  onToggleEmpty,
}: {
  title: string;
  onBack: () => void;
  hint?: string;
  hideEmpty: boolean;
  onToggleEmpty: () => void;
}) {
  const { t } = useT();
  return (
    <div className="flex items-center gap-1 px-1 pb-1">
      <button
        type="button"
        onClick={onBack}
        aria-label={t("feeds.backToMail")}
        title={t("feeds.backToMail")}
        className="grid size-8 shrink-0 place-items-center rounded-lg text-muted hover:bg-pink-tint focus-visible:shadow-focus focus-visible:outline-none"
      >
        <Icon icon={ICONS.back} size="sm" />
      </button>
      <span className="min-w-0 flex-1 truncate text-[13px] font-bold" title={hint}>
        {title}
      </span>
      <button
        type="button"
        onClick={onToggleEmpty}
        aria-pressed={hideEmpty}
        aria-label={t("feeds.hideEmpty")}
        title={t("feeds.hideEmpty")}
        className={clsx(
          "grid size-8 shrink-0 place-items-center rounded-lg focus-visible:shadow-focus focus-visible:outline-none",
          hideEmpty ? "bg-pink-tint text-pink-ink" : "text-muted hover:bg-pink-tint/50",
        )}
      >
        <Icon icon={ICONS.filter} size="sm" />
      </button>
    </div>
  );
}

/** One line of the sidebar: a view, a category or a feed, always with its unread count. */
function Line({
  label,
  count,
  active,
  icon,
  picture,
  level,
  title,
  onClick,
  onContextMenu,
  onLongPress,
  trailing,
}: {
  label: string;
  count?: number;
  active: boolean;
  icon?: IconProps["icon"];
  /** The feed's own favicon, when the server has one. */
  picture?: string | null;
  level: 0 | 1 | 2;
  title?: string;
  onClick: () => void;
  /** Right-click: mark this feed or category read. */
  onContextMenu?: (event: React.MouseEvent) => void;
  /** A long press opens the same menu on a touch screen. */
  onLongPress?: (x: number, y: number) => void;
  /** The chevron of a category, which opens it without choosing it. */
  trailing?: React.ReactNode;
}) {
  const longPress = useLongPressContextMenu(
    (x, y) => {
      const press = onLongPress;
      if (press) press(x, y);
    },
    { touch: true },
  );
  return (
    <div
      className={clsx(
        "group flex h-9 w-full min-w-0 items-center rounded-xl transition-colors",
        active ? "bg-pink-tint text-pink-ink" : "text-ink/85 hover:bg-pink-tint/50",
      )}
    >
      <button
        type="button"
        onClick={onClick}
        onContextMenu={onContextMenu}
        {...longPress.handlers}
        title={title}
        aria-current={active ? "page" : undefined}
        className={clsx(
          "flex h-9 min-w-0 flex-1 items-center gap-2.5 text-left text-[13.5px] focus-visible:outline-none",
          level === 0 && "pl-3",
          level === 1 && "pl-6",
          level === 2 && "pl-9",
        )}
      >
        {picture ? (
          <img src={picture} alt="" aria-hidden className="size-4 shrink-0 rounded" />
        ) : (
          icon && <Icon icon={icon} size="md" className={clsx("shrink-0", active ? "text-pink" : "text-muted")} />
        )}
        <span className={clsx("min-w-0 flex-1 truncate", active && "font-semibold")}>{label}</span>
        {count !== undefined && count > 0 && (
          <span
            className={clsx(
              "shrink-0 rounded-full px-1.5 text-[11px] font-bold tabular-nums",
              active ? "bg-pink text-white" : "bg-pink-tint text-pink-ink",
            )}
          >
            {count}
          </span>
        )}
      </button>
      {trailing}
    </div>
  );
}

/**
 * The Miniflux part of the mail sidebar, after the extension the design follows: the two fixed
 * views, then categories that open up to show their feeds. Choosing a feed shows its articles;
 * the chevron only opens a category, it doesn't choose it.
 */
export function FeedNav() {
  const { t } = useT();
  const close = () => useUi.getState().selectFeedView(null);
  const { account } = useFeedAccount();
  const view = useUi((s) => s.feedView);
  const select = useUi((s) => s.selectFeedView);
  const openSettings = useUi((s) => s.openSettings);
  const { data: tree } = useFeedTree(account?.id);
  // Categories start open; what the person closed stays closed for the session.
  const [closed, setClosed] = useState<Set<number>>(new Set());
  // A long list of feeds with nothing new is noise: they are hidden unless asked for.
  const [hideEmpty, setHideEmpty] = useState(true);
  // Right-click on a feed or a category: mark everything in it read.
  const [menu, setMenu] = useState<{
    x: number;
    y: number;
    feedId?: number;
    categoryId?: number;
    label: string;
    count: number;
  } | null>(null);
  const { markAll } = useFeedActions();

  if (!account) {
    return (
      <section className="flex flex-col gap-0.5">
        <p className="px-3 pb-1 text-[12px] font-bold tracking-wide text-muted uppercase">Miniflux</p>
        <Line
          label={t("feeds.connect")}
          active={false}
          level={0}
          icon={ICONS.add}
          onClick={() => openSettings("accounts")}
        />
      </section>
    );
  }

  const categories = tree?.categories ?? [];
  const visible = (tree?.feeds ?? []).filter((feed) => !hideEmpty || feed.unread > 0);
  const feeds = visible;
  const ofCategory = (id: number | null) => feeds.filter((feed) => feed.categoryId === id);
  const toggle = (id: number) =>
    setClosed((current) => {
      const next = new Set(current);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });

  return (
    <section className="flex flex-col gap-0.5" aria-label="Miniflux">
      <Header
        title={`Miniflux · ${account.name}`}
        onBack={close}
        hint={account.baseUrl}
        hideEmpty={hideEmpty}
        onToggleEmpty={() => setHideEmpty((current) => !current)}
      />
      <Line
        label={t("feeds.all")}
        count={tree?.unread ?? account.unread}
        active={view?.kind === "all"}
        level={0}
        icon={ICONS.allMailboxes}
        onClick={() => select({ kind: "all" })}
      />
      <Line
        label={t("feeds.starred")}
        active={view?.kind === "starred"}
        level={0}
        icon={ICONS.favorite}
        onClick={() => select({ kind: "starred" })}
      />
      {categories
        .filter((category) => !hideEmpty || category.unread > 0)
        .map((category) => {
          const isClosed = closed.has(category.id);
          const chosen = view?.kind === "category" && view.id === category.id;
          return (
            <div key={category.id} className="flex flex-col gap-0.5">
              <Line
                label={category.title}
                count={category.unread}
                active={chosen}
                level={1}
                onClick={() => {
                  select({ kind: "category", id: category.id, title: category.title });
                  if (isClosed) toggle(category.id);
                }}
                onContextMenu={(event) => {
                  event.preventDefault();
                  setMenu({
                    x: event.clientX,
                    y: event.clientY,
                    categoryId: category.id,
                    label: t("feeds.markCategoryRead"),
                    count: category.unread,
                  });
                }}
                onLongPress={(x, y) =>
                  setMenu({ x, y, categoryId: category.id, label: t("feeds.markCategoryRead"), count: category.unread })
                }
                trailing={
                  <button
                    type="button"
                    aria-label={t("feeds.toggleCategory", { name: category.title })}
                    aria-expanded={!isClosed}
                    onClick={() => toggle(category.id)}
                    className="mr-1 flex size-7 shrink-0 items-center justify-center rounded-lg text-muted hover:bg-pink-tint focus-visible:shadow-focus focus-visible:outline-none"
                  >
                    <Icon icon={isClosed ? ICONS.expand : ICONS.collapse} size="sm" />
                  </button>
                }
              />
              {!isClosed &&
                ofCategory(category.id)
                  .filter((feed) => !hideEmpty || feed.unread > 0)
                  .map((feed) => (
                    <Line
                      key={feed.id}
                      label={feed.title}
                      count={feed.unread}
                      level={2}
                      icon={ICONS.feed}
                      picture={feed.icon}
                      active={view?.kind === "feed" && view.id === feed.id}
                      title={feed.error ? t("feeds.feedError", { error: feed.error }) : (feed.siteUrl ?? feed.feedUrl)}
                      onClick={() => select({ kind: "feed", id: feed.id, title: feed.title, categoryId: category.id })}
                      onContextMenu={(event) => {
                        event.preventDefault();
                        setMenu({
                          x: event.clientX,
                          y: event.clientY,
                          feedId: feed.id,
                          label: t("feeds.markAllRead"),
                          count: feed.unread,
                        });
                      }}
                      onLongPress={(x, y) =>
                        setMenu({ x, y, feedId: feed.id, label: t("feeds.markAllRead"), count: feed.unread })
                      }
                    />
                  ))}
            </div>
          );
        })}
      {ofCategory(null).length > 0 && (
        <p className="px-3 pt-1 pb-0.5 text-[11.5px] font-semibold tracking-wide text-muted uppercase">
          {t("feeds.uncategorized")}
        </p>
      )}
      {ofCategory(null).map((feed) => (
        <Line
          key={feed.id}
          label={feed.title}
          count={feed.unread}
          level={2}
          icon={ICONS.feed}
          picture={feed.icon}
          active={view?.kind === "feed" && view.id === feed.id}
          title={feed.error ? t("feeds.feedError", { error: feed.error }) : (feed.siteUrl ?? feed.feedUrl)}
          onClick={() => select({ kind: "feed", id: feed.id, title: feed.title, categoryId: null })}
          onContextMenu={(event) => {
            event.preventDefault();
            setMenu({
              x: event.clientX,
              y: event.clientY,
              feedId: feed.id,
              label: t("feeds.markAllRead"),
              count: feed.unread,
            });
          }}
        />
      ))}
      {menu &&
        createPortal(
          <>
            <div
              className="fixed inset-0 z-40"
              onClick={() => setMenu(null)}
              onContextMenu={(event) => {
                event.preventDefault();
                setMenu(null);
              }}
            />
            <div
              className="fixed z-50 min-w-[220px] rounded-xl border border-hairline bg-surface p-1 shadow-float"
              style={{
                left: Math.min(menu.x, window.innerWidth - 240),
                top: Math.min(menu.y, window.innerHeight - 80),
              }}
              role="menu"
            >
              <button
                type="button"
                role="menuitem"
                className="flex h-9 w-full items-center gap-2 rounded-lg px-3 text-left text-[13px] hover:bg-pink-tint focus-visible:outline-none"
                onClick={() => {
                  setMenu(null);
                  if (menu.count === 0) return;
                  if (!window.confirm(t("feeds.markAllConfirm", { count: menu.count, view: menu.label }))) return;
                  markAll.mutate({ accountId: account.id, feedId: menu.feedId, categoryId: menu.categoryId });
                }}
              >
                <Icon icon={ICONS.done} size="sm" className="text-muted" />
                {menu.label}
              </button>
            </div>
          </>,
          document.body,
        )}
    </section>
  );
}
