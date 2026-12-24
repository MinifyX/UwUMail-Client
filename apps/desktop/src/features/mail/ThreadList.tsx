import clsx from "clsx";
import {
  Button,
  EmptyState,
  Icon,
  IconButton,
  ICONS,
  Menu as PopupMenu,
  type MenuItem,
  Pill,
  useFlip,
} from "@uwusuite/design";
import { Fragment, useEffect, useRef, useState, type CSSProperties } from "react";
import type { Address, LabelRef, ListFilter, ThreadSummary } from "@/backend/types";
import type { SceneName } from "@/components/nyu/scenes";
import { NyuScene } from "@/components/nyu/scenes";
import { useT } from "@/i18n";
import {
  flattenThreads,
  useAccounts,
  useFolders,
  useMessageActions,
  useThreadActions,
  useThreads,
  useVisibleAccounts,
} from "@/lib/queries";
import { canEmpty, useFolderEdit } from "@/state/folderEdit";
import { useBackupSearch, useBackupsFor } from "../backups/BackupSearch";
import { groupByDay } from "@/lib/dayGroups";
import { groupByLabel, labelGroups, labelRef, splitLabelSearch, type LabelEntry } from "@/lib/labelFilter";
import { useSettings } from "@/state/settings";
import { useUi } from "@/state/ui";
import { openDraftThread } from "../compose/openDraft";
import { LabelDot } from "../labels/LabelNav";
import { labelsFor, useLabelDirectory } from "../labels/useLabels";
import { WorkspaceSwitch } from "../workspaces/WorkspaceSwitch";
import { useWorkspaceName } from "../workspaces/workspaces";
import { codeFor } from "../verification/format";
import { useVerificationCodes } from "../verification/useVerificationCodes";
import { ApprovalsBanner } from "../approvals/ApprovalsBanner";
import { removeFromGroup, useGroupDialog, useSenderGroups } from "../groups/useSenderGroups";
import { ReportsBanner } from "../reports/ReportsBanner";
import { VacationBanner } from "./VacationBanner";
import { keepsMarks, marksShown, myName, useAssignActions, useAssignDialog } from "../assign/useAssign";
import { assigneeKeyword, DONE_KEYWORD, isDone } from "@/lib/assignment";
import type { AssignFilter } from "@/state/ui";
import { VerificationCodeBar } from "../verification/VerificationCodeBar";
import { MailSearch, SEARCH_INPUT_ID } from "./MailSearch";
import { SearchChips, SearchFilterButton } from "./SearchFilters";
import { useSelectionActions } from "./selection";
import { useSnoozedRows } from "./snooze";
import { ThreadRow } from "./ThreadRow";
import { useViewInfo } from "./view";

const FILTERS: ListFilter[] = ["all", "unread", "flagged", "attachments"];
const ASSIGN_FILTERS: AssignFilter[] = ["open", "mine", "done"];

const EMPTY_SCENES = {
  noAccount: "noAccount",
  workspace: "noAccount",
  offline: "offline",
  search: "search",
  inbox: "inbox",
  other: "emptyFolder",
} as const satisfies Record<string, SceneName>;

export { SEARCH_INPUT_ID };

interface ThreadListProps {
  variant: "simple" | "pro";
  className?: string;
  style?: CSSProperties;
  /** The search sits in the title bar (Windows, Linux), not in the list header. */
  searchInTitleBar?: boolean;
}

export function ThreadList({ variant, className, style, searchInTitleBar = false }: ThreadListProps) {
  const { t } = useT();
  const view = useUi((s) => s.view);
  const filter = useUi((s) => s.filter);
  const search = useUi((s) => s.search);
  const selectedThreadId = useUi((s) => s.selectedThreadId);
  const { setFilter, selectThread, setVisibleThreadIds, setFolderDrawerOpen, setAddAccountOpen, openSettings } =
    useUi.getState();
  const info = useViewInfo(view);
  const snoozedRows = useSnoozedRows(view);
  const { data: accounts = [] } = useAccounts();
  const { data: folders = [] } = useFolders();
  const emptiable = view.kind === "folder" ? folders.find((f) => f.id === view.folderId && canEmpty(f)) : undefined;
  const backupsFor = useBackupsFor(emptiable);
  const { accounts: shown, loaded: accountsLoaded } = useVisibleAccounts();
  const workspaceName = useWorkspaceName();
  const activeWorkspace = useSettings((s) => s.activeWorkspace);
  const { refresh } = useMessageActions();
  const threadActions = useThreadActions();
  const density = useSettings((s) => s.listDensity);
  const [refreshing, setRefreshing] = useState(false);
  const checked = useUi((s) => s.checkedThreadIds);
  const setChecked = useUi((s) => s.setCheckedThreadIds);
  const selection = useSelectionActions();
  // Where a Shift+click range starts, and where Shift+↑/↓ last got to.
  const cursor = useUi((s) => s.selectionCursor);
  const setAnchor = useUi((s) => s.setSelectionAnchor);

  const { entries: labelEntries, loaded: labelsLoaded } = useLabelDirectory();
  const labelFilter = useUi((s) => s.labelFilter);
  const setLabelFilter = useUi((s) => s.setLabelFilter);
  const groupedByLabel = useSettings((s) => s.groupByLabel);
  const updateSettings = useSettings((s) => s.update);
  // The label chips: the labels this view's mail can carry.
  const chipEntries =
    view.kind === "label"
      ? []
      : view.kind === "folder"
        ? labelsFor(labelEntries, view.accountId)
        : labelEntries.filter((entry) => shown.some((account) => entry.accountIds.includes(account.id)));
  const chipEntry = labelFilter
    ? chipEntries.find((entry) => entry.scope === labelFilter.scope && entry.label.id === labelFilter.labelId)
    : undefined;
  const { text: searchText, names: labelNames } = splitLabelSearch(search);
  // A shared mailbox whose server keeps marks gets the "open / mine / done" chips.
  const viewAccount = view.kind === "folder" ? accounts.find((a) => a.id === view.accountId) : undefined;
  const marked = marksShown(viewAccount) && keepsMarks(viewAccount);
  const assignFilter = useUi((s) => (marked ? s.assignFilter : null));
  const setAssignFilter = useUi((s) => s.setAssignFilter);
  const assignActions = useAssignActions();
  const markKeyword =
    assignFilter === "done"
      ? DONE_KEYWORD
      : assignFilter === "mine"
        ? assigneeKeyword(myName(accounts, viewAccount?.id))
        : null;
  const labelFilters: LabelRef[][] = [
    ...labelGroups(labelNames, labelEntries),
    ...(chipEntry ? [[labelRef(chipEntry)]] : []),
    ...(markKeyword && viewAccount ? [[{ keyword: markKeyword, accountIds: [viewAccount.id] }]] : []),
  ];
  // `label:` waits for the labels, rather than briefly finding nothing.
  const query = useThreads(view, filter, searchText, labelFilters, labelNames.length === 0 || labelsLoaded);
  // shortcut: "open" filters the pages loaded so far (the engine has no "without keyword" filter); a short page loads more by hand.
  const hidden = useUi((s) => s.hiddenThreadIds);
  const leaving = useUi((s) => s.leavingThreadIds);
  const everything = flattenThreads(query.data?.pages);
  // Mail dropped on a folder leaves at once; the server's answer follows.
  const loaded = everything.filter(
    (thread) =>
      (assignFilter !== "open" || !isDone(thread.keywords)) &&
      !hidden.includes(thread.id) &&
      !leaving.includes(thread.id),
  );
  useEffect(() => {
    if (hidden.length === 0) return;
    const there = new Set(everything.map((thread) => thread.id));
    const gone = hidden.filter((id) => !there.has(id));
    if (gone.length > 0) useUi.getState().showThreads(gone);
  });
  const sections = groupedByLabel ? groupByLabel(loaded, labelEntries) : null;
  const codes = useVerificationCodes();
  const threads = sections ? sections.flatMap((section) => section.items) : loaded;
  const ids = threads.map((thread) => thread.id).join("|");
  useEffect(() => {
    setVisibleThreadIds(ids ? ids.split("|") : []);
  }, [ids, setVisibleThreadIds]);

  const listRef = useRef<HTMLDivElement>(null);
  // Rows close the gap a move left, instead of jumping.
  useFlip(listRef, ids);
  // Keeps the row the keyboard moved to in sight.
  const focusRow = cursor ?? selectedThreadId;
  useEffect(() => {
    if (!focusRow) return;
    listRef.current?.querySelector(`[data-thread-id="${CSS.escape(focusRow)}"]`)?.scrollIntoView({ block: "nearest" });
  }, [focusRow]);

  const showAccount = shown.length > 1 && view.kind === "unified";
  const dragSource =
    view.kind === "folder" ? { folderId: view.folderId } : view.kind === "unified" ? { role: view.role } : {};
  const checkedThreads = threads.filter((thread) => checked.includes(thread.id));
  const anyUnread = checkedThreads.some((thread) => thread.unreadCount > 0);
  const allFlagged = checkedThreads.length > 0 && checkedThreads.every((thread) => thread.flagged);
  const runOnChecked = (action: (threadIds: string[]) => Promise<unknown>) => {
    const ids = checked;
    setChecked([]);
    void action(ids);
  };
  const { data: groups = [] } = useSenderGroups();
  const shownGroup = view.kind === "group" ? groups.find((group) => group.id === view.groupId) : undefined;
  // A right-click on a row: its actions, for the ticked rows when it is one of them.
  const [rowMenu, setRowMenu] = useState<{ x: number; y: number; threadIds: string[] } | null>(null);
  const rowMenuItems = (threadIds: string[]): MenuItem[] => {
    const rows = threads.filter((thread) => threadIds.includes(thread.id));
    const unread = rows.some((thread) => thread.unreadCount > 0);
    const done = () => setChecked([]);
    const senders = sendersOf(rows, accounts);
    // Assigning and done: rows of one shared mailbox whose server keeps them.
    const rowAccount = accounts.find((a) => a.id === rows[0]?.accountIds[0]);
    const markable =
      rowAccount &&
      marksShown(rowAccount) &&
      keepsMarks(rowAccount) &&
      rows.every((row) => row.accountIds.length === 1 && row.accountIds[0] === rowAccount.id);
    const allDone = rows.length > 0 && rows.every((row) => isDone(row.keywords));
    return [
      ...(markable
        ? [
            {
              label: t("assign.menu"),
              onSelect: () => useAssignDialog.getState().open(threadIds, rowAccount.id),
            },
            {
              label: allDone ? t("assign.markOpen") : t("assign.markDone"),
              onSelect: () => void assignActions.setDone(threadIds, !allDone).then(done),
            },
          ]
        : []),
      ...(senders.length === 0
        ? []
        : shownGroup
          ? [
              {
                label: t("groups.takeOut"),
                onSelect: () =>
                  void removeFromGroup(
                    shownGroup,
                    senders.map((sender) => sender.email),
                  ).then(done),
              },
            ]
          : [
              {
                label: t("groups.assign.action"),
                onSelect: () => useGroupDialog.getState().open({ kind: "assign", senders }),
              },
            ]),
      ...(labelEntries.length > 0 || labelsLoaded
        ? [{ label: t("labels.pick"), onSelect: () => useUi.getState().openLabeling({ threadIds }) }]
        : []),
      { label: t("reader.archive"), onSelect: () => void selection.archive(threadIds).then(done) },
      {
        label: unread ? t("list.markRead") : t("reader.markUnread"),
        onSelect: () => void selection.read(threadIds, unread).then(done),
      },
      {
        label: rows.every((thread) => thread.flagged) ? t("reader.unflag") : t("reader.flag"),
        onSelect: () => void selection.flag(threadIds, !rows.every((thread) => thread.flagged)).then(done),
      },
      { label: t("reader.move"), onSelect: () => void selection.move(threadIds, done) },
      { label: t("snooze.action"), onSelect: () => void selection.snooze(threadIds, done) },
      ...(info.isSnoozed
        ? [{ label: t("snooze.unsnooze"), onSelect: () => void selection.unsnooze(threadIds).then(done) }]
        : []),
      {
        label: info.isJunk ? t("reader.notSpam") : t("reader.spam"),
        onSelect: () => void selection.spam(threadIds, !info.isJunk).then(done),
      },
      {
        label: info.isTrash ? t("reader.deleteForever") : t("reader.trash"),
        danger: true,
        onSelect: () => void selection.trash(threadIds).then(done),
      },
    ];
  };
  const renderRow = (thread: ThreadSummary) => (
    <ThreadRow
      key={thread.id}
      thread={thread}
      variant={variant}
      density={density}
      selected={thread.id === selectedThreadId}
      accounts={accounts}
      showAccount={showAccount}
      actions={threadActions}
      checked={checked.includes(thread.id)}
      drag={{
        threads: (checked.includes(thread.id) ? checkedThreads : [thread]).map((item) => ({
          id: item.id,
          accountId: item.accountIds[0] ?? "",
        })),
        from: dragSource,
      }}
      inTrash={info.isTrash}
      inJunk={info.isJunk}
      snoozedUntil={snoozedRows?.get(thread.id)}
      code={codeFor(codes, thread.id)}
      onContextMenu={(event) => {
        event.preventDefault();
        const threadIds = checked.includes(thread.id) ? checked : [thread.id];
        setRowMenu({ x: event.clientX, y: event.clientY, threadIds });
      }}
      onSelect={(event) => {
        const anchor = useUi.getState().selectionAnchor ?? selectedThreadId;
        if (event.ctrlKey || event.metaKey) {
          setChecked(checked.includes(thread.id) ? checked.filter((id) => id !== thread.id) : [...checked, thread.id]);
          setAnchor(thread.id);
        } else if (event.shiftKey && anchor) {
          const order = threads.map((item) => item.id);
          const start = order.indexOf(anchor);
          const end = order.indexOf(thread.id);
          if (start >= 0) {
            const range = order.slice(Math.min(start, end), Math.max(start, end) + 1);
            setChecked([...new Set([...checked, ...range])]);
            // Shift+↑/↓ carry on from here.
            setAnchor(anchor, thread.id);
          }
        } else if (info.isDrafts) {
          setAnchor(thread.id);
          void openDraftThread(thread.id);
        } else {
          selectThread(thread.id);
        }
      }}
    />
  );

  const empty =
    accountsLoaded && accounts.length === 0
      ? "noAccount"
      : accountsLoaded && shown.length === 0
        ? "workspace"
        : search || chipEntry || assignFilter
          ? "search"
          : shown.length > 0 && shown.every((account) => account.status.state === "offline")
            ? "offline"
            : info.isInbox && filter === "all"
              ? "inbox"
              : "other";

  return (
    <section
      className={clsx("flex h-full min-w-0 flex-col bg-surface", className)}
      style={style}
      aria-label={info.title}
    >
      <header className={clsx("flex flex-col gap-3 pt-4", variant === "pro" ? "px-5 pb-3" : "px-4 pb-2")}>
        <div className="flex items-center gap-2">
          {variant === "simple" && (
            <>
              <IconButton
                icon={ICONS.menu}
                label={t("nav.menu")}
                onClick={() => setFolderDrawerOpen(true)}
                className="-ml-1"
              />
              {/* Pro shows it in the sidebar; Simple folds that away, so it stays here. */}
              <Button
                variant="primary"
                size="sm"
                icon={ICONS.compose}
                onClick={() => useUi.getState().openCompose({ mode: "new" })}
                className="mr-1 shrink-0"
              >
                {t("nav.compose")}
              </Button>
            </>
          )}
          <div className="min-w-0 flex-1">
            <h1 className="truncate text-[20px] leading-tight font-extrabold tracking-[-0.01em]">{info.title}</h1>
            {info.subtitle && <p className="truncate text-[12px] text-muted">{info.subtitle}</p>}
          </div>
          {emptiable && (
            <Button
              size="sm"
              variant="ghost"
              icon={ICONS.delete}
              disabled={emptiable.total === 0}
              onClick={() => useFolderEdit.getState().open({ kind: "empty", folder: emptiable })}
            >
              {emptiable.role === "junk" ? t("folders.emptyJunk") : t("folders.emptyTrash")}
            </Button>
          )}
          {backupsFor && (
            <Button
              size="sm"
              variant="ghost"
              icon={ICONS.restore}
              onClick={() => useBackupSearch.getState().open(backupsFor)}
            >
              {t("backups.open")}
            </Button>
          )}
          {labelEntries.length > 0 && (
            <IconButton
              icon={ICONS.labels}
              label={groupedByLabel ? t("labels.ungroup") : t("labels.group")}
              active={groupedByLabel}
              aria-pressed={groupedByLabel}
              onClick={() => updateSettings({ groupByLabel: !groupedByLabel })}
            />
          )}
          <IconButton
            icon={ICONS.refresh}
            label={t("list.refresh")}
            className={clsx(refreshing && "[&>svg]:animate-spin")}
            onClick={async () => {
              setRefreshing(true);
              await refresh();
              setRefreshing(false);
            }}
          />
        </div>

        {/* Pro has the switch in the sidebar; here the sidebar is folded away. */}
        {variant === "simple" && <WorkspaceSwitch />}

        {!searchInTitleBar && <MailSearch />}
        <SearchChips />

        {checked.length > 0 ? (
          <div
            className="flex h-9 items-center gap-0.5 rounded-full bg-accent-tint pr-1 pl-1 text-accent-ink"
            role="toolbar"
            aria-label={t("list.selected", { count: checked.length })}
          >
            <IconButton icon={ICONS.close} size="sm" label={t("list.clearSelection")} onClick={() => setChecked([])} />
            <span className="min-w-0 flex-1 truncate px-1 text-[13px] font-bold">
              {t("list.selected", { count: checked.length })}
            </span>
            <IconButton
              icon={ICONS.archive}
              size="sm"
              label={t("reader.archive")}
              onClick={() => runOnChecked(selection.archive)}
            />
            <IconButton
              icon={ICONS.delete}
              size="sm"
              label={info.isTrash ? t("reader.deleteForever") : t("reader.trash")}
              onClick={() => runOnChecked(selection.trash)}
            />
            <IconButton
              icon={ICONS.unread}
              size="sm"
              label={anyUnread ? t("list.markRead") : t("reader.markUnread")}
              onClick={() => runOnChecked((ids) => selection.read(ids, anyUnread))}
            />
            <IconButton
              icon={ICONS.favorite}
              size="sm"
              label={t("reader.flag")}
              onClick={() => runOnChecked((ids) => selection.flag(ids, !allFlagged))}
            />
            <IconButton
              icon={ICONS.move}
              size="sm"
              label={t("reader.move")}
              onClick={() => runOnChecked(selection.move)}
            />
            <IconButton
              icon={ICONS.label}
              size="sm"
              label={t("labels.pick")}
              onClick={() => useUi.getState().openLabeling({ threadIds: checked })}
            />
            <IconButton
              icon={info.isJunk ? ICONS.notSpam : ICONS.spam}
              size="sm"
              label={info.isJunk ? t("reader.notSpam") : t("reader.spam")}
              onClick={() => runOnChecked((ids) => selection.spam(ids, !info.isJunk))}
            />
          </div>
        ) : (
          <div className="uwu-scroller -mx-1 gap-2 px-1 pb-1" role="toolbar" aria-label={t("list.search")}>
            <SearchFilterButton senders={threads.flatMap((thread) => thread.participants)} />
            <span className="mx-0.5 h-5 w-px shrink-0 self-center bg-line" aria-hidden />
            {/* A shared mailbox's own filters come first: who has what is what its team looks for. */}
            {marked &&
              ASSIGN_FILTERS.map((item) => (
                <Pill
                  key={item}
                  active={assignFilter === item}
                  onClick={() => setAssignFilter(assignFilter === item ? null : item)}
                >
                  {t(`assign.filter.${item}`)}
                </Pill>
              ))}
            {marked && <span className="mx-0.5 h-5 w-px shrink-0 self-center bg-line" aria-hidden />}
            {FILTERS.map((item) => (
              <Pill key={item} active={filter === item} onClick={() => setFilter(item)}>
                {t(`filter.${item}`)}
              </Pill>
            ))}
            {chipEntries.length > 0 && <span className="mx-0.5 h-5 w-px shrink-0 self-center bg-line" aria-hidden />}
            {chipEntries.map((entry) => {
              const active = chipEntry === entry;
              return (
                <Pill
                  key={`${entry.scope}:${entry.label.id}`}
                  active={active}
                  title={entry.label.description || undefined}
                  onClick={() => setLabelFilter(active ? null : { scope: entry.scope, labelId: entry.label.id })}
                >
                  <LabelDot color={entry.label.color} />
                  {entry.label.name}
                </Pill>
              );
            })}
          </div>
        )}

        {shownGroup && (
          <p className="text-[12.5px] text-muted">
            {t("groups.hint", { count: shownGroup.rules.length })}
            {" · "}
            <button
              type="button"
              className="font-semibold text-accent-ink hover:underline"
              onClick={() => openSettings("groups")}
            >
              {t("groups.manage")}
            </button>
          </p>
        )}
        <ApprovalsBanner className="mt-2" />
        <ReportsBanner className="mt-2" />
        <VacationBanner className="mt-2" />
        <VerificationCodeBar codes={codes} className="-mx-1 px-1" />
      </header>

      <div
        ref={listRef}
        data-thread-list
        className={clsx(
          "flex min-h-0 flex-1 flex-col overflow-y-auto px-2 pb-4",
          density === "compact" ? "gap-px" : "gap-1",
          variant === "pro" && "border-t border-hairline pt-2",
        )}
      >
        {query.isPending ? (
          <p className="px-6 py-10 text-center text-[13px] text-muted">{t("list.loading")}</p>
        ) : threads.length === 0 ? (
          <EmptyState
            art={<NyuScene name={EMPTY_SCENES[empty]} />}
            compact={variant === "pro"}
            title={t(`list.empty.${empty}.title`, { name: workspaceName(activeWorkspace) })}
            body={t(`list.empty.${empty}.body`)}
            action={
              empty === "noAccount" ? (
                <Button variant="primary" icon={ICONS.add} onClick={() => setAddAccountOpen(true)}>
                  {t("nav.addAccount")}
                </Button>
              ) : (
                empty === "workspace" && (
                  <Button variant="primary" icon={ICONS.account} onClick={() => openSettings("accounts")}>
                    {t("workspace.assign")}
                  </Button>
                )
              )
            }
            className="h-full"
          />
        ) : (
          <>
            {sections
              ? sections.map((section) => (
                  <Fragment key={section.entry ? `${section.entry.scope}:${section.entry.label.id}` : "none"}>
                    <SectionHeading entry={section.entry} count={section.items.length} />
                    {section.items.map((thread) => renderRow(thread))}
                  </Fragment>
                ))
              : snoozedRows
                ? threads.map((thread) => renderRow(thread))
                : groupByDay(threads, (thread) => thread.lastDate).map((day, index) => (
                    <Fragment key={`${day.group}-${index}`}>
                      <h2 className="sticky top-0 z-[1] bg-surface px-3 pt-3 pb-1 text-[12px] font-bold text-muted">
                        {t(`list.day.${day.group}`)}
                      </h2>
                      {day.items.map((thread) => renderRow(thread))}
                    </Fragment>
                  ))}
            {rowMenu && (
              <div
                className="fixed z-40"
                style={{ left: rowMenu.x, top: rowMenu.y }}
                onContextMenu={(event) => event.preventDefault()}
              >
                <PopupMenu
                  open
                  onOpenChange={(open) => !open && setRowMenu(null)}
                  align={rowMenu.x > window.innerWidth - 240 ? "end" : "start"}
                  side={rowMenu.y > window.innerHeight - 300 ? "above" : "below"}
                  items={rowMenuItems(rowMenu.threadIds)}
                  trigger={() => <span className="block size-0" />}
                />
              </div>
            )}
            {query.hasNextPage && (
              <div className="flex justify-center p-4">
                <Button size="sm" busy={query.isFetchingNextPage} onClick={() => void query.fetchNextPage()}>
                  {t("list.loadMore")}
                </Button>
              </div>
            )}
          </>
        )}
      </div>
    </section>
  );
}

/** The heading of a section of the list grouped by label. */
function SectionHeading({ entry, count }: { entry: LabelEntry | null; count: number }) {
  const { t } = useT();
  return (
    <h2 className="sticky top-0 z-[1] flex items-center gap-2 bg-surface px-3 pt-3 pb-1 text-[12px] font-bold tracking-wide text-muted uppercase">
      {entry ? <LabelDot color={entry.label.color} /> : <Icon icon={ICONS.label} size="xs" />}
      <span className="min-w-0 truncate tracking-normal normal-case">
        {entry ? entry.label.name : t("labels.none")}
      </span>
      <span className="font-semibold tracking-normal text-muted">{count}</span>
    </h2>
  );
}

/** Who wrote the conversations: the first other person in each, once each. */
export function sendersOf(rows: ThreadSummary[], accounts: { email: string }[]): Address[] {
  const mine = new Set(accounts.map((account) => account.email.toLowerCase()));
  const found = new Map<string, Address>();
  for (const row of rows) {
    const sender = row.participants.find((p) => !mine.has(p.email.toLowerCase()));
    if (sender?.email && !found.has(sender.email.toLowerCase())) found.set(sender.email.toLowerCase(), sender);
  }
  return [...found.values()];
}
