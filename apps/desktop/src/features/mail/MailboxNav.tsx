import clsx from "clsx";
import { LogoSymbol } from "@/components/ui/Logo";
import {
  Badge,
  Button,
  Icon,
  IconButton,
  type IconProps,
  ICONS,
  Menu,
  type MenuEntry,
  useDragAutoScroll,
  useDropTarget,
  Wordmark,
} from "@uwusuite/design";
import { useQueryClient, type QueryClient } from "@tanstack/react-query";
import { useEffect, useRef, useState, type CSSProperties } from "react";
import { backend } from "@/backend/backend";
import type { Account, Folder, MailboxView } from "@/backend/types";
import { AccountDot } from "@/components/ui/Avatar";
import { useT } from "@/i18n";
import { accountAddress, folderRefOf, hasRef, hiddenFromUnified, resolveRefs } from "@/lib/arrangement";
import { useAccounts, useFolders, useMessageActions, useVisibleAccounts } from "@/lib/queries";
import { moveAccount, setFolderListed, setHiddenFromUnified, topLevel, useUnifiedTally } from "@/state/arrangement";
import { canEmpty, useFolderEdit } from "@/state/folderEdit";
import { nestAccounts, takesSharedMailboxes, useSharedMailboxes } from "@/state/sharedMailboxes";
import { toast } from "@/state/toasts";
import { type FolderRef, useSettings } from "@/state/settings";
import { useUi } from "@/state/ui";
import { LabelNav } from "../labels/LabelNav";
import { WorkspaceSwitch } from "../workspaces/WorkspaceSwitch";
import { searchSharedMailboxes } from "../accounts/SharedMailboxDialogs";
import { useWorkspaceName } from "../workspaces/workspaces";
import { buildFolderTree, countsUnread, isExchangeClutter, type FolderNode } from "./folderTree";
import { useSelectionActions } from "./selection";
import { takesThreadDrag, type ThreadDrag } from "./threadDrag";
import { folderDisplayPath } from "../rules/folderPath";
import { ScheduledNavItem } from "../compose/ScheduledSends";
import { folderIcon, folderLabel, sameView, UNIFIED_ICONS } from "./view";
import { accountLabel, sharedMailboxLabel } from "@/lib/accountLabel";
import { markAllRead, viewScope } from "./markAllRead";

const UNIFIED_ROLES = ["inbox", "unread", "flagged", "drafts", "sent"] as const;

interface NavItemProps {
  icon: IconProps["icon"];
  label: string;
  count?: number;
  active: boolean;
  onClick: () => void;
  /** Shown on hover, e.g. which mailbox a favorite folder is in. */
  title?: string;
  /** What else can be done with it, behind "…" and the context menu. */
  menu?: { label: string; items: MenuEntry[] };
}

function NavItem({ icon: Glyph, label, count, active, onClick, title, menu }: NavItemProps) {
  const [menuOpen, setMenuOpen] = useState(false);
  const button = (
    <button
      type="button"
      onClick={onClick}
      title={title}
      aria-current={active ? "page" : undefined}
      className={clsx(
        "group flex h-9 w-full min-w-0 items-center gap-3 rounded-xl px-3 text-left text-[13.5px] transition-colors",
        menu && "flex-1",
        active ? "bg-accent-tint font-semibold text-accent-ink" : "text-ink/85 hover:bg-accent-tint/50",
      )}
    >
      <Icon icon={Glyph} size="md" className={clsx("shrink-0", active ? "text-accent" : "text-muted")} />
      <span className="min-w-0 flex-1 truncate">{label}</span>
      {count !== undefined && count > 0 && <Badge count={count} />}
    </button>
  );
  if (!menu) return button;
  return (
    <div
      className="group relative flex items-center"
      onContextMenu={(event) => {
        event.preventDefault();
        setMenuOpen(true);
      }}
    >
      {button}
      <Menu
        open={menuOpen}
        onOpenChange={setMenuOpen}
        align="end"
        className="mr-1"
        items={menu.items}
        trigger={({ toggle, ...aria }) => (
          <IconButton
            icon={ICONS.more}
            size="sm"
            label={menu.label}
            onClick={toggle}
            className={clsx("absolute right-1 size-7!", HOVER_ONLY)}
            {...aria}
          />
        )}
      />
    </div>
  );
}

const INDENT = 16;

/** Shows on hover and keyboard focus; always on touch screens, which have no hover. */
const HOVER_ONLY =
  "opacity-0 group-hover:opacity-100 focus-visible:opacity-100 aria-expanded:opacity-100 [@media(hover:none)]:opacity-100";

interface FolderPlace {
  favorite: boolean;
  hidden: boolean;
  /** Taken into the unified inbox. */
  unified: boolean;
}

/**
 * What can be done with a folder: marking it read, pinning it to the favorites, taking it into
 * the unified inbox, hiding it; new folder inside; rename and delete for folders people made;
 * emptying trash and junk.
 */
function folderMenuItems(
  folder: Folder,
  account: Account,
  ref: FolderRef,
  place: FolderPlace,
  t: (key: string) => string,
  client: QueryClient,
): MenuEntry[] {
  const edit = useFolderEdit.getState();
  const items: MenuEntry[] = [];
  if (folder.selectable) {
    items.push({
      label: t("markAllRead.folder"),
      icon: ICONS.done,
      onSelect: () =>
        void markAllRead(client, {
          kind: "view",
          view: { kind: "folder", accountId: account.id, folderId: folder.id },
        }),
    });
    items.push({
      label: place.favorite ? t("folders.unfavorite") : t("folders.favorite"),
      icon: ICONS.favorite,
      onSelect: () => setFolderListed("favoriteFolders", ref, !place.favorite),
    });
    if (folder.role !== "inbox") {
      items.push({
        label: place.unified ? t("folders.leaveUnified") : t("folders.joinUnified"),
        icon: ICONS.allMailboxes,
        onSelect: () => setFolderListed("unifiedFolders", ref, !place.unified),
      });
    }
  }
  if (folder.role !== "inbox") {
    items.push({
      label: place.hidden ? t("folders.unhide") : t("folders.hide"),
      icon: place.hidden ? ICONS.show : ICONS.hide,
      onSelect: () => setFolderListed("hiddenFolders", ref, !place.hidden),
    });
  }
  items.push("separator", {
    label: t("folders.newInside"),
    onSelect: () => edit.open({ kind: "create", accountId: folder.accountId, parent: folder }),
  });
  if (!folder.role) {
    items.push(
      { label: t("folders.rename"), onSelect: () => edit.open({ kind: "rename", folder }) },
      { label: t("folders.delete"), danger: true, onSelect: () => edit.open({ kind: "delete", folder }) },
    );
  }
  if (canEmpty(folder)) {
    items.push({
      label: folder.role === "junk" ? t("folders.emptyJunk") : t("folders.emptyTrash"),
      onSelect: () => edit.open({ kind: "empty", folder }),
    });
  }
  return items;
}

function NavGlyph({ icon, active }: { icon: IconProps["icon"]; active: boolean }) {
  return <Icon icon={icon} size="md" className={clsx("shrink-0", active ? "text-accent" : "text-muted")} />;
}

function FolderItem({ node, account, insideHidden }: { node: FolderNode; account: Account; insideHidden?: boolean }) {
  const { t } = useT();
  const view = useUi((s) => s.view);
  const setView = useUi((s) => s.setView);
  const collapsed = useSettings((s) => s.collapsedFolders.includes(node.folder.id));
  const toggleFolder = useSettings((s) => s.toggleFolder);
  const { folder, depth, children } = node;
  const hasChildren = children.length > 0;
  const target: MailboxView = { kind: "folder", accountId: account.id, folderId: folder.id };
  const active = sameView(view, target);
  const icon = folder.selectable ? folderIcon(folder) : ICONS.folderOpen;
  // A collapsed folder also shows what's unread inside it.
  const count = hasChildren && collapsed ? node.unreadInside : countsUnread(folder) ? folder.unread : 0;
  const label = folderLabel(folder, t);
  const selection = useSelectionActions();
  const actions = useMessageActions();
  const [menuOpen, setMenuOpen] = useState(false);
  const client = useQueryClient();
  const { data: folders = [] } = useFolders();
  const ref = folderRefOf(folder, account, folders);
  const place: FolderPlace = {
    favorite: useSettings((s) => hasRef(s.favoriteFolders, ref)),
    hidden: useSettings((s) => hasRef(s.hiddenFolders, ref)),
    unified: useSettings((s) => hasRef(s.unifiedFolders, ref)),
  };
  const showHidden = useSettings((s) => s.showHiddenFolders);
  const drop = useDropTarget<ThreadDrag>({
    // A read-only shared mailbox takes no mail.
    accepts: (drag) => takesThreadDrag(drag, folder, account),
    onDrop: (drag) => {
      const threadIds = drag.threads.filter((thread) => thread.accountId === account.id).map((thread) => thread.id);
      const { hideThreads, showThreads, setCheckedThreadIds } = useUi.getState();
      hideThreads(threadIds);
      setCheckedThreadIds([]);
      const restore = () => showThreads(threadIds);
      const name = folderDisplayPath(folder, folders, (f) => folderLabel(f, t));
      void selection.messagesOf(threadIds).then(
        (messages) => {
          const here = messages.filter((message) => message.accountId === account.id).map((message) => message.id);
          if (here.length === 0) {
            restore();
            toast(t("move.mixedAccounts"), "error");
            return;
          }
          return actions.move(here, { id: folder.id, name }, { count: threadIds.length, restore });
        },
        (error: unknown) => {
          restore();
          toast(error instanceof Error ? error.message : String(error), "error");
        },
      );
    },
    // A collapsed folder opens when the mail rests on it, so its subfolders can take it.
    onSpringOpen: hasChildren && collapsed ? () => toggleFolder(folder.id) : undefined,
  });
  // A hidden folder takes its subfolders with it.
  if (place.hidden && !showHidden) return null;
  // Steps back in a quieter color: a see-through row would drop its text below a readable contrast.
  const stepsBack = place.hidden || insideHidden;

  return (
    <li role="treeitem" aria-expanded={hasChildren ? !collapsed : undefined} aria-selected={active}>
      <div
        {...drop.props}
        onContextMenu={(event) => {
          event.preventDefault();
          setMenuOpen(true);
        }}
        className={clsx(
          "group relative flex h-9 items-center rounded-xl transition-colors",
          active
            ? "bg-accent-tint font-semibold text-accent-ink"
            : clsx("hover:bg-accent-tint/50", stepsBack ? "text-muted" : "text-ink/85"),
        )}
        style={{ paddingLeft: 6 + depth * INDENT }}
      >
        {hasChildren ? (
          <button
            type="button"
            onClick={() => toggleFolder(folder.id)}
            aria-label={t("nav.toggleFolder", { name: label })}
            title={t("nav.toggleFolder", { name: label })}
            className="grid size-5 shrink-0 place-items-center rounded-md text-muted hover:bg-accent-tint-strong hover:text-ink"
          >
            <Icon icon={ICONS.expand} size="xs" className={clsx("transition-transform", collapsed && "-rotate-90")} />
          </button>
        ) : (
          <span className="size-5 shrink-0" aria-hidden />
        )}
        <button
          type="button"
          onClick={() => (folder.selectable ? setView(target) : toggleFolder(folder.id))}
          aria-current={active ? "page" : undefined}
          className="flex h-full min-w-0 flex-1 items-center gap-2.5 pr-3 pl-1 text-left text-[13.5px]"
        >
          <NavGlyph icon={icon} active={active} />
          <span className="min-w-0 flex-1 truncate">{label}</span>
          {count > 0 && <Badge count={count} />}
        </button>
        <Menu
          open={menuOpen}
          onOpenChange={setMenuOpen}
          align="end"
          items={folderMenuItems(folder, account, ref, place, t, client)}
          trigger={({ toggle, ...aria }) => (
            // Over the row's end, like the unified views': the name keeps its room.
            <IconButton
              icon={ICONS.more}
              size="sm"
              label={t("folders.more", { name: label })}
              onClick={toggle}
              className={clsx("absolute right-1 size-7!", HOVER_ONLY)}
              {...aria}
            />
          )}
        />
      </div>
      {hasChildren && !collapsed && (
        <ul role="group" className="flex flex-col gap-0.5 pt-0.5">
          {children.map((child) => (
            <FolderItem key={child.folder.id} node={child} account={account} insideHidden={stepsBack} />
          ))}
        </ul>
      )}
    </li>
  );
}

/**
 * What can be done with a mailbox: marking it read, leaving it out of the unified views, showing
 * its hidden folders; new folder; for a Microsoft 365 account its shared mailboxes; removing a
 * shared one.
 */
function accountMenuItems(
  account: Account,
  t: (key: string) => string,
  client: QueryClient,
  { leftOut, hasHidden, showHidden }: { leftOut: boolean; hasHidden: boolean; showHidden: boolean },
): MenuEntry[] {
  const shared = useSharedMailboxes.getState();
  const items: MenuEntry[] = [
    {
      label: t("markAllRead.account"),
      icon: ICONS.done,
      onSelect: () => void markAllRead(client, { kind: "account", accountId: account.id }),
    },
    {
      label: leftOut ? t("unified.include") : t("unified.leaveOut"),
      icon: ICONS.allMailboxes,
      onSelect: () => setHiddenFromUnified(account, !leftOut),
    },
  ];
  if (hasHidden) {
    items.push({
      label: showHidden ? t("folders.hideHidden") : t("folders.showHidden"),
      icon: showHidden ? ICONS.hide : ICONS.show,
      onSelect: () => useSettings.getState().update({ showHiddenFolders: !showHidden }),
    });
  }
  items.push("separator", {
    label: t("folders.new"),
    onSelect: () => useFolderEdit.getState().open({ kind: "create", accountId: account.id, parent: null }),
  });
  if (takesSharedMailboxes(account)) {
    items.push(
      { label: t("shared.add"), onSelect: () => shared.open({ kind: "add", parent: account }) },
      { label: t("shared.searchAgain"), onSelect: () => void searchSharedMailboxes(account, client) },
    );
  }
  if (account.parentId) {
    items.push({ label: t("shared.remove"), danger: true, onSelect: () => shared.open({ kind: "remove", account }) });
  }
  return items;
}

/** Syncing, offline or failing, next to a mailbox's name; nothing while all is well. */
function AccountStatusIcon({ state, label }: { state: Account["status"]["state"]; label?: string }) {
  if (state === "syncing")
    return <Icon icon={ICONS.loading} size="xs" className="animate-spin text-accent" label={label} />;
  if (state === "offline") return <Icon icon={ICONS.offline} size="xs" className="text-warning-ink" label={label} />;
  if (state === "error") return <Icon icon={ICONS.error} size="xs" className="text-danger-ink" label={label} />;
  return null;
}

/** `node` and everything below it one level further in, under a shared mailbox or "More folders". */
function indented(node: FolderNode): FolderNode {
  return { ...node, depth: node.depth + 1, children: node.children.map(indented) };
}

/**
 * Exchange's folders for calendar, contacts, notes, journal and the like: they hold no mail over
 * IMAP, so they wait folded at the end of the mailbox instead of filling the list.
 */
function MoreFolders({ nodes, account }: { nodes: FolderNode[]; account: Account }) {
  const { t } = useT();
  const [open, setOpen] = useState(false);
  const depth = nodes[0]?.depth ?? 0;
  return (
    <li role="treeitem" aria-expanded={open} aria-selected={false}>
      <button
        type="button"
        onClick={() => setOpen(!open)}
        title={t("folders.moreFoldersHint")}
        className="flex h-9 w-full items-center gap-2.5 rounded-xl pr-3 text-left text-[13.5px] text-muted transition-colors hover:bg-accent-tint/50 hover:text-ink"
        style={{ paddingLeft: 6 + depth * INDENT }}
      >
        <span className="grid size-5 shrink-0 place-items-center">
          <Icon icon={ICONS.expand} size="xs" className={clsx("transition-transform", !open && "-rotate-90")} />
        </span>
        <span className="min-w-0 flex-1 truncate pl-1">{t("folders.moreFolders", { count: nodes.length })}</span>
      </button>
      {open && (
        <ul role="group" className="flex flex-col gap-0.5 pt-0.5">
          {nodes.map((node) => (
            <FolderItem key={node.folder.id} node={indented(node)} account={account} />
          ))}
        </ul>
      )}
    </li>
  );
}

/** What a dragged mailbox heading carries: the mailbox's id. */
const ACCOUNT_DRAG = "application/x-uwumail-account";

/**
 * A mailbox heading during a mail drag: it takes no mail itself (dimmed), but a folded one opens
 * when the mail rests on it. Mailbox reordering keeps its own handlers.
 */
function useHeadingDrop(open: boolean, expand: () => void) {
  const { props } = useDropTarget<ThreadDrag>({
    accepts: () => false,
    onDrop: () => {},
    onSpringOpen: open ? undefined : expand,
  });
  return { ref: props.ref, "data-uwu-drop": props["data-uwu-drop"] };
}

function AccountSection({
  account,
  shared = [],
  folders,
  nested = false,
  onReorder,
}: {
  account: Account;
  /** Its shared mailboxes, shown inside it. */
  shared?: Account[];
  folders: Folder[];
  /** A shared mailbox inside its account. */
  nested?: boolean;
  /** Dragging the heading reorders the mailboxes. */
  onReorder?: (moved: string, target: Account) => void;
}) {
  const open = useSettings((s) => s.expandedAccounts.includes(account.id));
  const toggle = useSettings((s) => s.toggleAccount);
  const [menuOpen, setMenuOpen] = useState(false);
  const [dropping, setDropping] = useState(false);
  const heading = useHeadingDrop(open, () => toggle(account.id));
  const { t } = useT();
  const client = useQueryClient();
  const leftOut = useSettings((s) => hiddenFromUnified(account, s.unifiedHidden));
  const showHidden = useSettings((s) => s.showHiddenFolders);
  const address = accountAddress(account);
  const hasHidden = useSettings((s) => s.hiddenFolders.some((ref) => ref.account === address));
  const { status } = account;
  const statusLabel =
    status.state === "syncing"
      ? t("status.syncing")
      : status.state === "offline"
        ? t("status.offline")
        : status.state === "error"
          ? `${t("status.error", { account: account.email })}: ${status.message}`
          : undefined;
  const tree = buildFolderTree(folders.filter((f) => f.accountId === account.id));
  // Exchange's calendar, contacts, notes and such go into "More folders" at the end.
  const main = tree.filter((node) => !isExchangeClutter(node));
  const more = tree.filter(isExchangeClutter);
  const inbox = folders.find((f) => f.accountId === account.id && f.role === "inbox");
  const view = useUi((s) => s.view);
  const setView = useUi((s) => s.setView);
  const inboxActive = !!inbox && sameView(view, { kind: "folder", accountId: account.id, folderId: inbox.id });
  // A folded mailbox still tells what's unread in its inbox and its shared mailboxes' inboxes.
  const foldedUnread = folders
    .filter((f) => f.role === "inbox" && (f.accountId === account.id || shared.some((s) => s.id === f.accountId)))
    .reduce((sum, f) => sum + f.unread, 0);

  return (
    <section className="flex flex-col gap-0.5">
      <div
        className={clsx(
          "group flex items-center",
          nested ? "rounded-xl transition-colors" : "rounded-lg",
          nested && (inboxActive ? "bg-accent-tint" : "hover:bg-accent-tint/50"),
          dropping && "ring-2 ring-accent",
        )}
        {...heading}
        onContextMenu={(event) => {
          event.preventDefault();
          setMenuOpen(true);
        }}
        draggable={onReorder !== undefined}
        onDragStart={(event) => {
          if (!onReorder) return;
          event.dataTransfer.setData(ACCOUNT_DRAG, account.id);
          event.dataTransfer.effectAllowed = "move";
        }}
        onDragOver={(event) => {
          if (!onReorder || !event.dataTransfer.types.includes(ACCOUNT_DRAG)) return;
          event.preventDefault();
          event.dataTransfer.dropEffect = "move";
          setDropping(true);
        }}
        onDragLeave={() => setDropping(false)}
        onDrop={(event) => {
          setDropping(false);
          const moved = event.dataTransfer.getData(ACCOUNT_DRAG);
          if (!onReorder || !moved) return;
          event.preventDefault();
          if (moved !== account.id) onReorder(moved, account);
        }}
      >
        {nested ? (
          // A shared mailbox reads like a folder: its name opens its inbox, the arrow its folders.
          <>
            <button
              type="button"
              onClick={() => toggle(account.id)}
              aria-expanded={open}
              aria-label={t("nav.toggleFolder", { name: sharedMailboxLabel(account) })}
              title={t("nav.toggleFolder", { name: sharedMailboxLabel(account) })}
              className="ml-1.5 grid size-5 shrink-0 place-items-center rounded-md text-muted hover:bg-accent-tint-strong hover:text-ink"
            >
              <Icon icon={ICONS.expand} size="xs" className={clsx("transition-transform", !open && "-rotate-90")} />
            </button>
            <button
              type="button"
              onClick={() => inbox && setView({ kind: "folder", accountId: account.id, folderId: inbox.id })}
              aria-current={inboxActive ? "page" : undefined}
              title={statusLabel ?? t("shared.of", { email: account.email })}
              className={clsx(
                "flex h-9 min-w-0 flex-1 items-center gap-2.5 rounded-xl pr-2 pl-1 text-left text-[13.5px]",
                inboxActive ? "font-semibold text-accent-ink" : "text-ink/85",
              )}
            >
              <NavGlyph icon={ICONS.people} active={inboxActive} />
              <span className="min-w-0 flex-1 truncate">{sharedMailboxLabel(account)}</span>
              <AccountStatusIcon state={status.state} label={statusLabel} />
              {!open && (inbox?.unread ?? 0) > 0 && <Badge count={inbox!.unread} />}
            </button>
          </>
        ) : (
          <button
            type="button"
            onClick={() => toggle(account.id)}
            aria-expanded={open}
            title={statusLabel ?? account.email}
            className="flex h-8 min-w-0 flex-1 items-center gap-2 rounded-lg px-3 text-[12px] font-bold tracking-wide text-muted uppercase hover:text-ink"
          >
            <AccountDot color={account.color} />
            <span className="min-w-0 flex-1 truncate text-left tracking-normal normal-case">
              {accountLabel(account)}
            </span>
            <AccountStatusIcon state={status.state} label={statusLabel} />
            {!open && foldedUnread > 0 && <Badge count={foldedUnread} />}
            <Icon icon={ICONS.expand} size="xs" className={clsx("transition-transform", !open && "-rotate-90")} />
          </button>
        )}
        <Menu
          open={menuOpen}
          onOpenChange={setMenuOpen}
          align="end"
          className="mr-1"
          items={accountMenuItems(account, t, client, { leftOut, hasHidden, showHidden })}
          trigger={({ toggle, ...aria }) => (
            <IconButton
              icon={ICONS.more}
              size="sm"
              label={t("shared.accountMenu", { email: account.email })}
              onClick={toggle}
              className={clsx("mr-1 size-7!", HOVER_ONLY)}
              {...aria}
            />
          )}
        />
      </div>
      {open && (
        <>
          <ul role="tree" aria-label={account.email} className="flex flex-col gap-0.5">
            {(nested ? main.map((node) => indented(node)) : main).map((node) => (
              <FolderItem key={node.folder.id} node={node} account={account} />
            ))}
            {more.length > 0 && (
              <MoreFolders nodes={nested ? more.map((node) => indented(node)) : more} account={account} />
            )}
          </ul>
          {shared.length > 0 && (
            <div className="mt-1 flex flex-col gap-0.5" role="group" aria-label={t("shared.title")}>
              <p className="px-3 pt-1 pb-0.5 text-[11px] font-bold tracking-wide text-muted uppercase">
                {t("shared.title")}
              </p>
              {shared.map((mailbox) => (
                <AccountSection key={mailbox.id} account={mailbox} folders={folders} nested />
              ))}
            </div>
          )}
        </>
      )}
    </section>
  );
}

/** Counts arriving mail so Nyu in the logo hops once each time. Syncs without new mail don't count. */
function useNewMailHops() {
  const [hops, setHops] = useState(0);
  useEffect(
    () =>
      backend().subscribe((event) => {
        if (event.type === "mail:received") setHops((count) => count + 1);
      }),
    [],
  );
  return hops;
}

export function MailboxNav({
  className,
  style,
  workspaceSwitch = false,
}: {
  className?: string;
  style?: CSSProperties;
  workspaceSwitch?: boolean;
}) {
  const { t } = useT();
  const hops = useNewMailHops();
  const scroller = useRef<HTMLDivElement>(null);
  // The folder tree scrolls while a dragged mail rests near its top or bottom.
  useDragAutoScroll(scroller);
  const { accounts } = useVisibleAccounts();
  const { data: allFolders = [] } = useFolders();
  const workspaces = useSettings((s) => s.workspaces);
  const activeWorkspace = useSettings((s) => s.activeWorkspace);
  const workspaceName = useWorkspaceName();
  const view = useUi((s) => s.view);
  const setView = useUi((s) => s.setView);
  const openCompose = useUi((s) => s.openCompose);
  const openSettings = useUi((s) => s.openSettings);
  const setAddAccountOpen = useUi((s) => s.setAddAccountOpen);

  const { data: everyAccount = [] } = useAccounts();
  const client = useQueryClient();
  const order = useSettings((s) => s.accountsOrder);
  const favoriteRefs = useSettings((s) => s.favoriteFolders);
  const tally = useUnifiedTally();

  const folders = allFolders.filter((f) => accounts.some((account) => account.id === f.accountId));
  // The unified inbox's count: without the mailboxes left out of it, with the folders it takes in.
  const unreadInboxes = folders
    .filter((f) => !tally.leftOut.includes(f.accountId))
    .filter((f) => f.role === "inbox" || tally.extraFolderIds.includes(f.id))
    .reduce((sum, f) => sum + f.unread, 0);
  const favorites = resolveRefs(favoriteRefs, accounts, folders).filter((folder) => folder.selectable);
  const ordered = topLevel(accounts, order);
  const reorder = (moved: string, target: Account) => {
    const account = everyAccount.find((each) => each.id === moved);
    if (account) moveAccount(everyAccount, account, target);
  };
  // Where no switch sits above, the heading tells which workspace this is.
  const heading = workspaces
    ? (!workspaceSwitch || accounts.length > 1) && workspaceName(activeWorkspace)
    : accounts.length > 1 && t("nav.unified");

  return (
    <nav className={clsx("flex h-full flex-col gap-4 px-3 pt-4 pb-3", className)} style={style}>
      <div className="flex items-center justify-between px-2">
        <Wordmark
          product="Mail"
          icon={<LogoSymbol className="h-[1.3em] w-auto" />}
          className="text-[19px]"
          hop={hops}
        />
      </div>

      {workspaceSwitch && <WorkspaceSwitch onCanvas className="-mt-1" />}

      <Button
        variant="primary"
        size="lg"
        icon={ICONS.compose}
        onClick={() => openCompose({ mode: "new" })}
        className="w-full"
      >
        {t("nav.compose")}
      </Button>

      <div ref={scroller} className="-mx-1 flex min-h-0 flex-1 flex-col gap-5 overflow-y-auto px-1">
        <section className="flex flex-col gap-0.5">
          {heading && <p className="px-3 pb-1 text-[12px] font-bold tracking-wide text-muted uppercase">{heading}</p>}
          {UNIFIED_ROLES.map((role) => {
            const target: MailboxView = { kind: "unified", role };
            const label = t(`nav.${role}`);
            return (
              <NavItem
                key={role}
                icon={UNIFIED_ICONS[role]}
                label={label}
                count={role === "inbox" ? unreadInboxes : undefined}
                active={sameView(view, target)}
                onClick={() => setView(target)}
                menu={
                  role === "drafts"
                    ? undefined
                    : {
                        label: t("folders.more", { name: label }),
                        items: [
                          {
                            label: t("markAllRead.view"),
                            icon: ICONS.done,
                            onSelect: () => void markAllRead(client, viewScope(client, target)),
                          },
                        ],
                      }
                }
              />
            );
          })}
          <ScheduledNavItem />
        </section>

        {favorites.length > 0 && (
          <section className="flex flex-col gap-0.5" aria-label={t("nav.favorites")}>
            <p className="px-3 pb-1 text-[12px] font-bold tracking-wide text-muted uppercase">{t("nav.favorites")}</p>
            {favorites.map((folder) => {
              const account = accounts.find((each) => each.id === folder.accountId)!;
              const target: MailboxView = { kind: "folder", accountId: folder.accountId, folderId: folder.id };
              const label = folder.role ? t(`folder.${folder.role}`) : folder.name;
              return (
                <NavItem
                  key={folder.id}
                  icon={folderIcon(folder)}
                  label={accounts.length > 1 ? `${label} · ${accountLabel(account)}` : label}
                  title={account.email}
                  count={countsUnread(folder) ? folder.unread : undefined}
                  active={sameView(view, target)}
                  onClick={() => setView(target)}
                  menu={{
                    label: t("folders.more", { name: label }),
                    items: [
                      {
                        label: t("markAllRead.folder"),
                        icon: ICONS.done,
                        onSelect: () => void markAllRead(client, { kind: "view", view: target }),
                      },
                      {
                        label: t("folders.unfavorite"),
                        icon: ICONS.favorite,
                        onSelect: () =>
                          setFolderListed("favoriteFolders", folderRefOf(folder, account, folders), false),
                      },
                    ],
                  }}
                />
              );
            })}
          </section>
        )}

        <LabelNav />

        {nestAccounts(ordered.flatMap((top) => [top, ...accounts.filter((a) => a.parentId === top.id)])).map(
          ({ account, shared }) => (
            <AccountSection
              key={account.id}
              account={account}
              shared={shared}
              onReorder={reorder}
              folders={folders.filter((f) => f.accountId === account.id || shared.some((s) => s.id === f.accountId))}
            />
          ),
        )}
      </div>

      <div className="flex flex-col gap-0.5 border-t border-hairline pt-3">
        <NavItem icon={ICONS.add} label={t("nav.addAccount")} active={false} onClick={() => setAddAccountOpen(true)} />
        <NavItem icon={ICONS.settings} label={t("nav.settings")} active={false} onClick={() => openSettings()} />
      </div>
    </nav>
  );
}
