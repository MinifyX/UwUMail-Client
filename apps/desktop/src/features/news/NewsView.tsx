import {
  Badge,
  EmptyState,
  GroupedList,
  Icon,
  IconButton,
  ICONS,
  ListRow,
  ListSection,
  Menu,
  NavButton,
  Screen,
  Segmented,
  Select,
  type MobilePlatform,
} from "@uwusuite/design";
import clsx from "clsx";
import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import type { NewsCollection, NewsItem, NewsSource } from "@/backend/types";
import { NyuScene } from "@/components/nyu/scenes";
import { useT } from "@/i18n";
import { accountLabel } from "@/lib/accountLabel";
import { useBackLayer } from "@/lib/backStack";
import { isAndroid, useIsPhone } from "@/lib/device";
import { formatListDate } from "@/lib/format";
import { useHotkeys } from "@/lib/hotkeys";
import { openExternal } from "@/lib/platform";
import { useAccounts } from "@/lib/queries";
import { useUi } from "@/state/ui";
import { PickerSheet } from "../mobile/PickerSheet";
import { LoadFailed } from "@/components/ui/LoadFailed";
import { TabScreen } from "../mobile/TabScreen";
import { AddSourceDialog, CollectionDialog, EditSourceDialog } from "./NewsDialogs";
import { NewsReader } from "./NewsReader";
import { groupSources, itemDate, sameView, sourceName, type NewsView as View } from "./news";
import {
  useNewsAccount,
  useNewsAccounts,
  useNewsActions,
  useNewsCollections,
  useNewsImage,
  useNewsItems,
  useNewsSources,
  useNewsUi,
  useNewsUnread,
} from "./useNews";

type T = ReturnType<typeof useT>["t"];

const platform: MobilePlatform = isAndroid ? "android" : "ios";

/** The heading of a view: its source's or collection's name, or the fixed ones. */
function viewTitle(view: View, sources: NewsSource[], collections: NewsCollection[], t: T): string {
  if (view.kind === "source") {
    const source = sources.find((s) => s.id === view.id);
    return source ? sourceName(source) : t("news.view.all");
  }
  if (view.kind === "collection") return collections.find((c) => c.id === view.id)?.name ?? t("news.view.all");
  return t(`news.view.${view.kind}`);
}

/** Opens an item and marks it read, as the mail reader does. */
function useOpen(accountId: string | null) {
  const actions = useNewsActions(accountId);
  return (item: NewsItem) => {
    useNewsUi.getState().openItem(item.id);
    if (!item.isRead) void actions.setRead(item, true);
  };
}

/** j/k, m, s, Enter and o over the list, as in the mail list. */
function useNewsHotkeys(accountId: string | null, items: NewsItem[], enabled: boolean) {
  const actions = useNewsActions(accountId);
  const open = useOpen(accountId);
  const current = () => items.find((item) => item.id === useNewsUi.getState().itemId);
  const step = (delta: number) => {
    const index = items.findIndex((item) => item.id === useNewsUi.getState().itemId);
    const next = items[Math.max(0, Math.min(items.length - 1, index < 0 ? 0 : index + delta))];
    if (next) open(next);
  };
  useHotkeys(
    {
      j: () => step(1),
      k: () => step(-1),
      ArrowDown: () => step(1),
      ArrowUp: () => step(-1),
      Enter: () => {
        const item = current() ?? items[0];
        if (item) open(item);
      },
      m: () => {
        const item = current();
        if (item) void actions.setRead(item, !item.isRead);
      },
      s: () => {
        const item = current();
        if (item) void actions.setStarred(item, !item.isStarred);
      },
      o: () => {
        const link = current()?.link;
        if (link) void openExternal(link);
      },
      Escape: () => useNewsUi.getState().openItem(null),
      "g m": () => useUi.getState().setSection("mail"),
    },
    { enabled, repeat: ["j", "k", "ArrowDown", "ArrowUp"] },
  );
}

/** News in place of the mail: sources, the list and the reader; phones get one at a time. */
export function NewsView() {
  return useIsPhone() ? <PhoneNews /> : <DesktopNews />;
}

function DesktopNews() {
  const { t } = useT();
  const accountId = useNewsAccount();
  const view = useNewsUi((s) => s.view);
  const itemId = useNewsUi((s) => s.itemId);
  const { data: items = [] } = useNewsItems(accountId, view);
  useNewsHotkeys(accountId, items, true);
  return (
    <div className="flex min-h-0 flex-1 gap-3 py-2 pr-3 pb-3">
      <NewsSidebar
        accountId={accountId}
        className="w-[240px] shrink-0 rounded-[22px] border border-hairline bg-surface"
      />
      <ItemList
        accountId={accountId}
        className={clsx(
          "rounded-[22px] border border-hairline bg-surface",
          itemId ? "hidden w-[360px] shrink-0 lg:flex" : "min-w-0 flex-1 lg:max-w-[420px]",
        )}
      />
      <section
        aria-label={t("news.reader")}
        className={clsx(
          "min-w-0 flex-1 overflow-hidden rounded-[22px] border border-hairline bg-surface",
          !itemId && "max-lg:hidden",
        )}
      >
        {accountId && itemId ? (
          // Below lg the list is hidden while an item is open: a way back without a keyboard.
          <NewsReader
            key={itemId}
            accountId={accountId}
            itemId={itemId}
            onBack={() => useNewsUi.getState().openItem(null)}
            backClassName="lg:hidden"
          />
        ) : (
          <div className="grid h-full place-items-center">
            <EmptyState art={<NyuScene name="pick" />} title={t("news.pick")} />
          </div>
        )}
      </section>
    </div>
  );
}

/**
 * Phones: the tab's head (docs/mobile.md → Tab-Startseiten) with Ungelesen | Alle | Quellen above the
 * tab bar. A source, a collection or the starred ones open as their own page (Back returns to
 * the segment the user was on).
 */
function PhoneNews() {
  const { t } = useT();
  const accountId = useNewsAccount();
  const view = useNewsUi((s) => s.view);
  const itemId = useNewsUi((s) => s.itemId);
  const [onSources, setOnSources] = useState(false);
  const [managing, setManaging] = useState(false);
  // From the view alone: a notification or a dialog can open a source while Quellen isn't shown.
  const pushed = view.kind !== "all" && view.kind !== "unread";
  const { data: sources = [] } = useNewsSources(accountId);
  const { data: collections = [] } = useNewsCollections(accountId);
  useBackLayer(managing, () => setManaging(false));
  useBackLayer(itemId !== null, () => useNewsUi.getState().openItem(null));
  useBackLayer(pushed && itemId === null, () => useNewsUi.getState().setView({ kind: "unread" }));

  if (accountId && itemId)
    return (
      <NewsReader
        key={itemId}
        accountId={accountId}
        itemId={itemId}
        onBack={() => useNewsUi.getState().openItem(null)}
      />
    );
  if (pushed)
    return (
      <Screen
        title={viewTitle(view, sources, collections, t)}
        largeTitle
        trailing={<MarkAllRead accountId={accountId} />}
        onBack={() => useNewsUi.getState().setView({ kind: "unread" })}
        platform={platform}
        className="uwu-push-in"
      >
        <ItemList accountId={accountId} phone />
      </Screen>
    );
  return (
    <TabScreen
      title={t("nav.section.news")}
      trailing={
        onSources ? (
          <NavButton icon={ICONS.edit} label={t("news.manage")} platform={platform} onClick={() => setManaging(true)} />
        ) : (
          <MarkAllRead accountId={accountId} />
        )
      }
      segments={
        <Segmented
          size="large"
          label={t("news.sources")}
          value={onSources ? "sources" : view.kind === "all" ? "all" : "unread"}
          onChange={(next) => {
            setOnSources(next === "sources");
            useNewsUi.getState().setView({ kind: next === "all" ? "all" : "unread" });
          }}
          options={[
            { value: "unread", label: t("news.view.unread") },
            { value: "all", label: t("news.view.all") },
            { value: "sources", label: t("news.sources") },
          ]}
        />
      }
    >
      {onSources ? <SourceList accountId={accountId} /> : <ItemList accountId={accountId} phone />}
      {/* Adding, editing and sorting sources keep their home in the sidebar's menus. */}
      <PickerSheet open={managing} onClose={() => setManaging(false)} title={t("news.manage")}>
        <NewsSidebar accountId={accountId} inSheet onNavigate={() => setManaging(false)} />
      </PickerSheet>
    </TabScreen>
  );
}

/** "Mark all read" for the view on screen; "starred" has none (markAllRead would mark everything). */
function MarkAllRead({ accountId }: { accountId: string | null }) {
  const { t } = useT();
  const view = useNewsUi((s) => s.view);
  const { data: items = [], dataUpdatedAt } = useNewsItems(accountId, view);
  const actions = useNewsActions(accountId);
  if (view.kind === "starred") return null;
  return (
    <NavButton
      icon={ICONS.done}
      label={t("news.markAllRead")}
      platform={platform}
      disabled={!items.some((item) => !item.isRead)}
      onClick={() => void actions.markAllRead(view, new Date(dataUpdatedAt))}
    />
  );
}

/** Phones, "Quellen": the starred ones, the collections and the sources, like the mailboxes. */
function SourceList({ accountId }: { accountId: string | null }) {
  const { t } = useT();
  const { data: sources = [], isPending, isError, refetch } = useNewsSources(accountId);
  const { data: collections = [] } = useNewsCollections(accountId);
  const unread = useNewsUnread(accountId);
  if (isPending) return null;
  if (isError) return <LoadFailed message={t("news.loadFailed")} onRetry={() => void refetch()} />;
  const go = (next: View) => useNewsUi.getState().setView(next);
  const count = (n: number | undefined) => (n ? <Badge count={n} /> : undefined);
  return (
    <GroupedList platform={platform}>
      <ListSection>
        <ListRow
          icon={ICONS.favorite}
          iconTone="warning"
          title={t("news.view.starred")}
          chevron
          onClick={() => go({ kind: "starred" })}
        />
      </ListSection>
      {collections.length > 0 && (
        <ListSection header={t("news.collections")}>
          {collections.map((c) => (
            <ListRow
              key={c.id}
              icon={ICONS.collection}
              iconTone="pink"
              title={c.name}
              trailing={count(unread.byCollection.get(c.id))}
              chevron
              onClick={() => go({ kind: "collection", id: c.id })}
            />
          ))}
        </ListSection>
      )}
      {groupSources(sources).map(({ folder, sources: group }) => (
        <ListSection key={folder ?? ""} header={folder ?? t("news.sources")}>
          {group.map((source) => (
            <ListRow
              key={source.id}
              icon={<SourceIcon accountId={accountId} source={source} />}
              iconTone="none"
              title={sourceName(source)}
              trailing={count(unread.bySource.get(source.id))}
              chevron
              onClick={() => go({ kind: "source", id: source.id })}
            />
          ))}
        </ListSection>
      ))}
      {sources.length === 0 && (
        <ListSection>
          <ListRow title={t("news.source.none")} />
        </ListSection>
      )}
    </GroupedList>
  );
}

function Count({ n }: { n: number }) {
  return n > 0 ? <span className="ml-auto text-[12px] font-semibold text-muted tabular-nums">{n}</span> : null;
}

function NavRow({
  active,
  icon,
  label,
  count,
  onClick,
  menu,
  warning,
}: {
  active: boolean;
  icon: ReactNode;
  label: string;
  count?: number;
  onClick: () => void;
  menu?: ReactNode;
  warning?: string;
}) {
  return (
    <li className="group flex items-center gap-0.5">
      <button
        type="button"
        aria-current={active ? "page" : undefined}
        onClick={onClick}
        className={clsx(
          "flex h-9 min-w-0 flex-1 items-center gap-2 rounded-xl px-2.5 text-left text-[13.5px] transition-colors",
          active ? "bg-accent-tint font-semibold text-accent-ink" : "text-ink hover:bg-hairline",
        )}
      >
        <span className="flex size-5 shrink-0 items-center justify-center">{icon}</span>
        <span className="min-w-0 flex-1 truncate">{label}</span>
        {warning && (
          <span title={warning} className="shrink-0 text-warning">
            <Icon icon={ICONS.warning} size="sm" />
            <span className="sr-only">{warning}</span>
          </span>
        )}
        <Count n={count ?? 0} />
      </button>
      {menu}
    </li>
  );
}

function SourceIcon({ accountId, source }: { accountId: string | null; source: NewsSource }) {
  const icon = useNewsImage(accountId, source.iconUrl);
  return icon ? (
    <img src={icon} alt="" className="size-4 rounded-[4px] object-cover" />
  ) : (
    <Icon icon={source.kind === "mail" ? ICONS.mail : ICONS.feed} size="sm" className="text-muted" />
  );
}

/** All, unread, starred, the collections and the sources (in their folders). */
export function NewsSidebar({
  accountId,
  className,
  inSheet = false,
  onNavigate,
}: {
  accountId: string | null;
  className?: string;
  inSheet?: boolean;
  onNavigate?: () => void;
}) {
  const { t } = useT();
  const view = useNewsUi((s) => s.view);
  const { data: newsAccounts = [] } = useNewsAccounts();
  const { data: accounts = [] } = useAccounts();
  const { data: sources = [] } = useNewsSources(accountId);
  const { data: collections = [] } = useNewsCollections(accountId);
  const unread = useNewsUnread(accountId);
  const actions = useNewsActions(accountId);
  const [adding, setAdding] = useState(false);
  const [editing, setEditing] = useState<NewsSource | null>(null);
  const [collection, setCollection] = useState<NewsCollection | "new" | null>(null);
  const go = (next: View) => {
    useNewsUi.getState().setView(next);
    onNavigate?.();
  };
  const row = (
    next: View,
    icon: ReactNode,
    label: string,
    count?: number,
    extra?: Partial<Parameters<typeof NavRow>[0]>,
  ) => (
    <NavRow
      key={"id" in next ? next.id : next.kind}
      active={sameView(view, next)}
      icon={icon}
      label={label}
      count={count}
      onClick={() => go(next)}
      {...extra}
    />
  );
  const more = (
    label: string,
    items: { label: string; icon: typeof ICONS.edit; onSelect: () => void; danger?: boolean }[],
  ) => (
    <Menu
      align="end"
      items={items}
      trigger={(menu) => (
        <IconButton
          icon={ICONS.more}
          size="sm"
          label={label}
          onClick={menu.toggle}
          aria-haspopup={menu["aria-haspopup"]}
          aria-expanded={menu["aria-expanded"]}
          aria-controls={menu["aria-controls"]}
          className={clsx(!inSheet && "opacity-0 group-focus-within:opacity-100 group-hover:opacity-100")}
        />
      )}
    />
  );

  return (
    <nav aria-label={t("news.sources")} className={clsx("flex min-h-0 flex-col overflow-y-auto p-2", className)}>
      {newsAccounts.length > 1 && (
        <Select
          aria-label={t("news.account")}
          value={accountId ?? ""}
          onChange={(event) => useNewsUi.getState().setAccount(event.target.value)}
          className="mb-2"
        >
          {newsAccounts.map(({ accountId: id }) => {
            const account = accounts.find((a) => a.id === id);
            return (
              <option key={id} value={id}>
                {account ? accountLabel(account) : id}
              </option>
            );
          })}
        </Select>
      )}
      <ul className="flex flex-col gap-0.5">
        {row({ kind: "all" }, <Icon icon={ICONS.feed} size="sm" />, t("news.view.all"))}
        {row({ kind: "unread" }, <Icon icon={ICONS.unread} size="sm" />, t("news.view.unread"), unread.all)}
        {row({ kind: "starred" }, <Icon icon={ICONS.favorite} size="sm" />, t("news.view.starred"))}
      </ul>

      <Heading label={t("news.collections")} add={t("news.collection.add")} onAdd={() => setCollection("new")} />
      <ul className="flex flex-col gap-0.5">
        {collections.map((c) =>
          row(
            { kind: "collection", id: c.id },
            <Icon icon={ICONS.collection} size="sm" />,
            c.name,
            unread.byCollection.get(c.id),
            {
              menu: more(t("news.collection.more", { name: c.name }), [
                { label: t("news.collection.edit"), icon: ICONS.edit, onSelect: () => setCollection(c) },
                {
                  label: t("news.collection.remove"),
                  icon: ICONS.delete,
                  danger: true,
                  onSelect: () => void actions.removeCollection(c.id),
                },
              ]),
            },
          ),
        )}
      </ul>

      <Heading label={t("news.sources")} add={t("news.source.add")} onAdd={() => setAdding(true)} />
      {groupSources(sources).map(({ folder, sources: group }) => (
        <div key={folder ?? ""} className="flex flex-col">
          {folder && (
            <p className="flex items-center gap-1.5 px-2.5 pt-2 pb-1 text-[12px] font-semibold text-muted">
              <Icon icon={ICONS.folder} size="sm" />
              {folder}
            </p>
          )}
          <ul className="flex flex-col gap-0.5">
            {group.map((s) =>
              row(
                { kind: "source", id: s.id },
                <SourceIcon accountId={accountId} source={s} />,
                sourceName(s),
                unread.bySource.get(s.id),
                {
                  warning: s.lastError ? t("news.source.failing", { error: s.lastError }) : undefined,
                  menu: more(t("news.source.more", { name: sourceName(s) }), [
                    { label: t("news.source.edit"), icon: ICONS.edit, onSelect: () => setEditing(s) },
                  ]),
                },
              ),
            )}
          </ul>
        </div>
      ))}
      {sources.length === 0 && <p className="px-2.5 py-2 text-[13px] text-muted">{t("news.source.none")}</p>}

      <AddSourceDialog accountId={accountId} open={adding} onClose={() => setAdding(false)} />
      {editing && <EditSourceDialog accountId={accountId} source={editing} onClose={() => setEditing(null)} />}
      {collection && (
        <CollectionDialog
          accountId={accountId}
          collection={collection === "new" ? null : collection}
          sources={sources}
          onClose={() => setCollection(null)}
        />
      )}
    </nav>
  );
}

function Heading({ label, add, onAdd }: { label: string; add: string; onAdd: () => void }) {
  return (
    <div className="mt-4 flex items-center gap-1 pr-0.5 pl-2.5">
      <h2 className="min-w-0 flex-1 truncate text-[12px] font-semibold tracking-wide text-muted uppercase">{label}</h2>
      <IconButton icon={ICONS.add} size="sm" label={add} onClick={onAdd} />
    </div>
  );
}

function ItemList({
  accountId,
  className,
  phone = false,
}: {
  accountId: string | null;
  className?: string;
  /** Inside a phone Screen: no own heading (the Screen has it), the page scrolls. */
  phone?: boolean;
}) {
  const { t, i18n } = useT();
  const view = useNewsUi((s) => s.view);
  const itemId = useNewsUi((s) => s.itemId);
  const { data: items = [], isLoading, dataUpdatedAt } = useNewsItems(accountId, view);
  const { data: sources = [] } = useNewsSources(accountId);
  const { data: collections = [] } = useNewsCollections(accountId);
  const actions = useNewsActions(accountId);
  const open = useOpen(accountId);
  const byId = useMemo(() => new Map(sources.map((s) => [s.id, s])), [sources]);
  const title = viewTitle(view, sources, collections, t);
  const listRef = useRef<HTMLUListElement>(null);
  // The open item stays in sight when j/k moves past the edge.
  useEffect(() => {
    listRef.current?.querySelector('[aria-current="true"]')?.scrollIntoView({ block: "nearest" });
  }, [itemId]);

  return (
    <section aria-label={title} className={clsx("flex min-h-0 flex-col", className)}>
      <header className={clsx("flex items-center gap-2 px-4 pt-3 pb-2", phone && "hidden")}>
        <h1 className="min-w-0 flex-1 truncate text-[20px] leading-tight font-extrabold tracking-[-0.01em]">{title}</h1>
        {/* markAllRead knows no "starred": there it would mark everything. */}
        {view.kind !== "starred" && (
          <IconButton
            icon={ICONS.done}
            label={t("news.markAllRead")}
            disabled={!items.some((item) => !item.isRead)}
            onClick={() => void actions.markAllRead(view, new Date(dataUpdatedAt))}
          />
        )}
      </header>
      {!isLoading && items.length === 0 ? (
        <EmptyState
          art={<NyuScene name={sources.length === 0 ? "welcome" : "done"} />}
          title={t(sources.length === 0 ? "news.empty.noSources" : `news.empty.${view.kind}`)}
          body={sources.length === 0 ? t("news.empty.noSourcesBody") : undefined}
        />
      ) : (
        <ul ref={listRef} className={clsx("px-2 pb-3", !phone && "min-h-0 flex-1 overflow-y-auto")}>
          {items.map((item) => (
            <li key={item.id}>
              <ItemRow
                accountId={accountId}
                item={item}
                source={byId.get(item.sourceId)}
                active={item.id === itemId}
                date={formatListDate(itemDate(item), i18n.language, t("common.yesterday"))}
                onOpen={() => open(item)}
              />
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

function ItemRow({
  accountId,
  item,
  source,
  active,
  date,
  onOpen,
}: {
  accountId: string | null;
  item: NewsItem;
  source: NewsSource | undefined;
  active: boolean;
  date: string;
  onOpen: () => void;
}) {
  const { t } = useT();
  const picture = useNewsImage(accountId, item.imageUrl);
  return (
    <button
      type="button"
      aria-current={active ? "true" : undefined}
      onClick={onOpen}
      className={clsx(
        "flex w-full gap-3 rounded-2xl px-3 py-2.5 text-left transition-colors",
        active ? "bg-accent-tint" : "hover:bg-hairline",
      )}
    >
      <span className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span className="flex items-center gap-1.5 text-[12px] text-muted">
          {!item.isRead && <span className="size-2 shrink-0 rounded-full bg-accent" aria-hidden />}
          <span className="min-w-0 truncate">{source ? sourceName(source) : ""}</span>
          <span aria-hidden>·</span>
          <time dateTime={itemDate(item)} className="shrink-0">
            {date}
          </time>
          {item.isStarred && <Icon icon={ICONS.favorite} size="sm" className="ml-auto shrink-0 text-accent-ink" />}
        </span>
        <span className={clsx("line-clamp-2 text-[14px] leading-snug", item.isRead ? "font-medium" : "font-bold")}>
          {item.title}
        </span>
        {item.summary && <span className="line-clamp-2 text-[13px] text-muted">{item.summary}</span>}
        <span className="sr-only">
          {[!item.isRead && t("news.unread"), item.isStarred && t("news.starred")].filter(Boolean).join(", ")}
        </span>
      </span>
      {picture && <img src={picture} alt="" className="size-16 shrink-0 rounded-xl object-cover" />}
    </button>
  );
}
