import {
  Button,
  Fab,
  GroupedList,
  Icon,
  IconButton,
  ICONS,
  ListRow,
  ListSection,
  Menu,
  NavButton,
  Screen,
  SearchBar,
  Segmented,
  Select,
  TextInput,
  type RowTone,
} from "@uwusuite/design";
import { useQueryClient } from "@tanstack/react-query";
import clsx from "clsx";
import { useContext, useEffect, useMemo, useRef, useState, type FormEvent, type ReactNode } from "react";
import { backend } from "@/backend/backend";
import type { SpaceBucket, SpaceLink, SpaceNote, SpaceResult, SpaceTask } from "@/backend/types";
import { ArmedButton } from "@/components/ui/ArmedButton";
import { Dialog } from "@/components/ui/Dialog";
import { useT } from "@/i18n";
import { accountLabel } from "@/lib/accountLabel";
import { addDays, addMinutes, todayKey, withClock } from "@/lib/calendarDates";
import { useIsPhone } from "@/lib/device";
import { queryKeys, useAccounts } from "@/lib/queries";
import { useUi } from "@/state/ui";
import { useCalendarUi, type EditorRequest } from "../calendar/state";
import { useContacts } from "../contacts/useContactsData";
import { mobilePlatform as platform, TabHeadContext, TabScreen } from "../mobile/TabScreen";
import { LoadFailed } from "../receipts/ReceiptsView";
import { SpaceCaptureBar } from "./SpaceCaptureBar";
import { NyuRow, SpaceHome } from "./SpaceHome";
import { JournalPane, PlannerPane } from "./SpacePlanner";
import { NotesPane } from "./SpaceNotes";
import { ReviewDialog } from "./SpaceReview";
import { YearReviewPane } from "./SpaceYearReview";
import { TaskDialog } from "./TaskDialog";
import {
  dayFromToday,
  daysOnly,
  dueDay,
  MAX_TITLE,
  MORE_AREAS,
  resultLabels,
  TASK_AREAS,
  tasksOf,
  topOf,
  withLink,
  type SpaceArea,
  type SpaceList,
  type SpaceTop,
} from "./space";
import {
  sortErrorText,
  useJournal,
  useSpaceAccount,
  useSpaceAccounts,
  useSpaceActions,
  useSpaceNotes,
  useSpaceTasks,
  useSpaceUi,
} from "./useSpace";

type IconOf = (typeof ICONS)[keyof typeof ICONS];

/** The task lists under "Aufgaben", each with its icon and tile colour (as Mail's mailbox list). */
export const LIST_LOOK: Record<SpaceList, { icon: IconOf; tone: RowTone }> = {
  inbox: { icon: ICONS.inbox, tone: "pink" },
  today: { icon: ICONS.time, tone: "warning" },
  soon: { icon: ICONS.agenda, tone: "pink" },
  planned: { icon: ICONS.calendar, tone: "success" },
  someday: { icon: ICONS.bookmark, tone: "neutral" },
};

const AREA_ICONS: Record<SpaceArea, IconOf> = {
  home: ICONS.lightTheme,
  ...Object.fromEntries(Object.entries(LIST_LOOK).map(([id, look]) => [id, look.icon])),
  planner: ICONS.overview,
  journal: ICONS.notebook,
  review: ICONS.history,
  notes: ICONS.note,
  processed: ICONS.ai,
} as Record<SpaceArea, IconOf>;

/** Space in place of the mail: the areas on the left, the open one beside; phones get one at a time. */
export function SpaceView() {
  return useIsPhone() ? <PhoneSpace /> : <DesktopSpace />;
}

/** The task opened from a reminder or a list, over whatever area is open. */
function OpenTask({ accountId }: { accountId: string | null }) {
  const taskId = useSpaceUi((s) => s.taskId);
  const { data: tasks } = useSpaceTasks(accountId);
  const task = tasks?.find((t) => t.id === taskId);
  // Done or deleted meanwhile: forget it, so it doesn't pop up later.
  useEffect(() => {
    if (taskId && tasks && !task) useSpaceUi.getState().openTask(null);
  }, [taskId, tasks, task]);
  if (!accountId || !task) return null;
  return (
    <TaskDialog key={task.id} accountId={accountId} task={task} onClose={() => useSpaceUi.getState().openTask(null)} />
  );
}

/** How many open things a task list holds; the inbox counts its notes too. */
export function useListCounts(accountId: string | null) {
  const { data: tasks = [] } = useSpaceTasks(accountId);
  const { data: inbox = [] } = useSpaceNotes(accountId, "inbox");
  return (list: SpaceList) => tasksOf(tasks, list).length + (list === "inbox" ? inbox.length : 0);
}

function DesktopSpace() {
  const accountId = useSpaceAccount();
  return (
    <div className="flex min-h-0 flex-1 gap-3 py-2 pr-3 pb-3">
      <OpenTask accountId={accountId} />
      <ReviewDialog accountId={accountId} />
      <SpaceSidebar
        accountId={accountId}
        className="w-[220px] shrink-0 rounded-[22px] border border-hairline bg-surface"
      />
      <section className="flex min-w-0 flex-1 flex-col overflow-hidden rounded-[22px] border border-hairline bg-surface">
        <AreaPane accountId={accountId} />
      </section>
    </div>
  );
}

/**
 * Space on a phone (docs/mobile.md → Tab-Startseiten): the avatar, search and "+" up top, "Space" as
 * the large title, the four areas as segments above the tab bar. Lists, "Mehr" pages, a note and
 * the search are pushed over it, without the segments.
 */
function PhoneSpace() {
  const { t } = useT();
  const accountId = useSpaceAccount();
  const area = useSpaceUi((s) => s.area);
  const tasksList = useSpaceUi((s) => s.tasksList);
  const noteId = useSpaceUi((s) => s.noteId);
  const [search, setSearch] = useState<string | null>(null);
  const client = useQueryClient();
  const top: SpaceTop = topOf(area) ?? "home";
  const more = (MORE_AREAS as readonly SpaceArea[]).includes(area);
  const list = top === "tasks" ? tasksList : null;
  const note = area === "notes" && noteId !== null;
  const root = !more && !list && !note && search === null;
  const segments = useMemo(
    () =>
      root ? (
        <Segmented<SpaceTop>
          size="large"
          label={t("nav.section.space")}
          value={top}
          onChange={(next) => useSpaceUi.getState().setArea(next === "tasks" ? "inbox" : next)}
          options={[
            { value: "home", label: t("space.area.home") },
            { value: "tasks", label: t("space.top.tasks") },
            { value: "notes", label: t("space.area.notes") },
            { value: "journal", label: t("space.area.journal") },
          ]}
        />
      ) : null,
    [root, top, t],
  );
  const accountRows = useSpaceAccountRows(accountId);

  const dialogs = (
    <>
      <OpenTask accountId={accountId} />
      <ReviewDialog accountId={accountId} />
    </>
  );
  if (!accountId) return dialogs;
  if (!root) {
    const back = () =>
      search !== null
        ? setSearch(null)
        : note
          ? useSpaceUi.getState().openNote(null)
          : list
            ? useSpaceUi.getState().openList(null)
            : useSpaceUi.getState().setArea("home");
    return (
      <>
        {dialogs}
        <Screen
          key={search !== null ? "search" : `${area}:${list ?? ""}:${note}`}
          title={search !== null ? t("space.search.title") : list ? t(`space.area.${list}`) : t(`space.area.${area}`)}
          onBack={back}
          trailing={
            list === "today" && search === null ? (
              <NavButton
                icon={ICONS.review}
                label={t("space.review.open")}
                platform={platform}
                onClick={() => useSpaceUi.getState().setReview({})}
              />
            ) : undefined
          }
          platform={platform}
          className="uwu-push-in"
        >
          {search !== null ? (
            <SpaceSearch accountId={accountId} text={search} onText={setSearch} onDone={() => setSearch(null)} />
          ) : (
            <AreaPane accountId={accountId} />
          )}
        </Screen>
      </>
    );
  }
  return (
    <>
      {dialogs}
      <TabScreen
        title={t("nav.section.space")}
        segments={segments}
        accountRows={accountRows}
        trailing={
          <>
            <NavButton
              icon={ICONS.search}
              label={t("space.search.title")}
              platform={platform}
              onClick={() => setSearch("")}
            />
            {platform === "ios" && (
              <NavButton
                icon={ICONS.add}
                label={t("space.capture.open")}
                platform={platform}
                onClick={() => useUi.getState().setCaptureOpen(true)}
              />
            )}
          </>
        }
        onRefresh={() => client.invalidateQueries({ queryKey: queryKeys.space })}
      >
        {top === "home" ? (
          <SpaceHome accountId={accountId} />
        ) : top === "tasks" ? (
          <TaskLists accountId={accountId} />
        ) : (
          <AreaPane accountId={accountId} />
        )}
      </TabScreen>
      {platform === "android" && (
        <Fab icon={ICONS.add} label={t("space.capture.open")} onClick={() => useUi.getState().setCaptureOpen(true)} />
      )}
    </>
  );
}

/** With more than one Space: which mailbox's, in the account sheet behind the avatar. */
function useSpaceAccountRows(accountId: string | null) {
  const { t } = useT();
  const { data: spaceAccounts = [] } = useSpaceAccounts();
  const { data: accounts = [] } = useAccounts();
  const closeAccounts = useContext(TabHeadContext)?.closeAccounts;
  return useMemo(
    () =>
      spaceAccounts.length > 1 ? (
        <ListSection header={t("space.account")}>
          {spaceAccounts.map(({ accountId: id }) => {
            const account = accounts.find((a) => a.id === id);
            return (
              <ListRow
                key={id}
                icon={ICONS.notebook}
                iconTone="pink"
                title={account ? accountLabel(account) : id}
                selected={id === accountId}
                chevron={false}
                onClick={() => {
                  closeAccounts?.();
                  useSpaceUi.getState().setAccount(id);
                }}
              />
            );
          })}
        </ListSection>
      ) : null,
    [spaceAccounts, accounts, accountId, closeAccounts, t],
  );
}

/** "Aufgaben" on a phone: the lists, like Mail's mailboxes. */
function TaskLists({ accountId }: { accountId: string }) {
  const { t } = useT();
  const count = useListCounts(accountId);
  return (
    <GroupedList platform={platform}>
      <ListSection>
        {TASK_AREAS.map((list) => (
          <ListRow
            key={list}
            icon={LIST_LOOK[list].icon}
            iconTone={LIST_LOOK[list].tone}
            title={t(`space.area.${list}`)}
            value={count(list) > 0 ? count(list) : undefined}
            chevron
            onClick={() => useSpaceUi.getState().openList(list)}
          />
        ))}
      </ListSection>
    </GroupedList>
  );
}

/** Search on a phone: open tasks whose title or notes hold the text, and the notes that do. */
function SpaceSearch({
  accountId,
  text,
  onText,
  onDone,
}: {
  accountId: string;
  text: string;
  onText: (text: string) => void;
  onDone: () => void;
}) {
  const { t } = useT();
  const box = useRef<HTMLDivElement>(null);
  const query = text.trim().toLowerCase();
  const { data: tasks = [] } = useSpaceTasks(accountId);
  const { data: notes = [] } = useSpaceNotes(accountId, "note", text.trim());
  useEffect(() => box.current?.querySelector("input")?.focus(), []);
  const found = query
    ? tasks.filter((task) => !task.done && `${task.title}\n${task.notes}`.toLowerCase().includes(query))
    : [];
  const shownNotes = query ? notes : [];
  return (
    <div className="flex flex-col gap-2">
      <div ref={box} className="px-4 pt-1">
        <SearchBar inline value={text} onChange={onText} placeholder={t("space.search.placeholder")} />
      </div>
      {query && found.length === 0 && shownNotes.length === 0 ? (
        <p className="px-4 py-6 text-center text-body text-muted">{t("space.search.empty")}</p>
      ) : (
        <GroupedList platform={platform}>
          {found.length > 0 && (
            <ListSection header={t("space.top.tasks")}>
              {found.map((task) => (
                <ListRow
                  key={task.id}
                  icon={ICONS.done}
                  iconTone="warning"
                  title={task.title || t("space.task.untitled")}
                  subtitle={task.notes.split("\n")[0] || undefined}
                  onClick={() => useSpaceUi.getState().openTask(task.id)}
                />
              ))}
            </ListSection>
          )}
          {shownNotes.length > 0 && (
            <ListSection header={t("space.area.notes")}>
              {shownNotes.map((n) => (
                <ListRow
                  key={n.id}
                  icon={ICONS.note}
                  iconTone="pink"
                  title={n.text.split("\n")[0] || t("space.notes.untitled")}
                  onClick={() => {
                    onDone();
                    useSpaceUi.getState().setArea("notes");
                    useSpaceUi.getState().openNote(n.id);
                  }}
                />
              ))}
            </ListSection>
          )}
        </GroupedList>
      )}
    </div>
  );
}

/** The areas with how many open things each holds: Heute, the task lists, notes, journal, "Mehr". */
function SpaceSidebar({ accountId, className }: { accountId: string | null; className?: string }) {
  const { t } = useT();
  const area = useSpaceUi((s) => s.area);
  const { data: spaceAccounts = [] } = useSpaceAccounts();
  const { data: accounts = [] } = useAccounts();
  const count = useListCounts(accountId);
  const row = (id: SpaceArea, n = 0) => (
    <li key={id}>
      <button
        type="button"
        aria-current={area === id ? "page" : undefined}
        onClick={() => useSpaceUi.getState().setArea(id)}
        className={clsx(
          "flex h-9 w-full min-w-0 items-center gap-2 rounded-xl px-2.5 text-left text-[13.5px] transition-colors",
          area === id ? "bg-accent-tint font-semibold text-accent-ink" : "text-ink hover:bg-hairline",
        )}
      >
        <Icon icon={AREA_ICONS[id]} size="sm" />
        <span className="min-w-0 flex-1 truncate">{t(`space.area.${id}`)}</span>
        {n > 0 && <span className="text-[12px] font-semibold text-muted tabular-nums">{n}</span>}
      </button>
    </li>
  );
  const heading = (label: string) => (
    <h2 className="px-2.5 pt-4 pb-1 text-[12px] font-bold tracking-wide text-muted uppercase">{label}</h2>
  );
  return (
    <nav aria-label={t("nav.section.space")} className={clsx("flex min-h-0 flex-col overflow-y-auto p-2", className)}>
      {spaceAccounts.length > 1 && (
        <Select
          aria-label={t("space.account")}
          value={accountId ?? ""}
          onChange={(event) => useSpaceUi.getState().setAccount(event.target.value)}
          className="mb-2"
        >
          {spaceAccounts.map(({ accountId: id }) => {
            const account = accounts.find((a) => a.id === id);
            return (
              <option key={id} value={id}>
                {account ? accountLabel(account) : id}
              </option>
            );
          })}
        </Select>
      )}
      <Button variant="primary" className="mb-2" onClick={() => useUi.getState().setCaptureOpen(true)}>
        <Icon icon={ICONS.add} size="sm" />
        {t("space.capture.open")}
      </Button>
      <ul className="flex flex-col gap-0.5">{row("home")}</ul>
      {heading(t("space.top.tasks"))}
      <ul className="flex flex-col gap-0.5">{TASK_AREAS.map((id) => row(id, count(id)))}</ul>
      <ul className="mt-3 flex flex-col gap-0.5">
        {row("notes")}
        {row("journal")}
      </ul>
      {heading(t("space.top.more"))}
      <ul className="flex flex-col gap-0.5">{MORE_AREAS.map((id) => row(id))}</ul>
    </nav>
  );
}

/** The header every area shares: its name and actions; on a phone the page's bar has the name, so only the actions. */
export function PaneHeader({ title, children }: { title: string; children?: ReactNode }) {
  const phone = useIsPhone();
  if (phone) return children ? <div className="flex items-center justify-end gap-2 px-4 pb-2">{children}</div> : null;
  return (
    <header className="flex min-h-14 shrink-0 items-center gap-2 border-b border-hairline px-4 py-2">
      <h1 className="min-w-0 flex-1 truncate text-[17px] font-semibold">{title}</h1>
      {children}
    </header>
  );
}

function AreaPane({ accountId }: { accountId: string | null }) {
  const { t } = useT();
  const area = useSpaceUi((s) => s.area);
  if (!accountId) return null;
  const title = t(`space.area.${area}`);
  switch (area) {
    case "home":
      return <SpaceHome accountId={accountId} />;
    case "inbox":
      return <InboxPane accountId={accountId} title={title} />;
    case "planner":
      return <PlannerPane accountId={accountId} title={title} />;
    case "journal":
      return <JournalPane accountId={accountId} title={title} />;
    case "review":
      return <YearReviewPane accountId={accountId} title={title} />;
    case "notes":
      return <NotesPane accountId={accountId} title={title} />;
    case "processed":
      return <ProcessedPane accountId={accountId} title={title} />;
    default:
      return <TaskPane accountId={accountId} bucket={area} title={title} />;
  }
}

type Loaded = { isError: boolean; data?: unknown; refetch: () => Promise<unknown> };

/** A retry when a list couldn't be loaded and has nothing to show, else null: a failed load is no "all done". */
export function retryOf(...queries: Loaded[]): (() => void) | null {
  if (!queries.some((query) => query.isError && query.data === undefined)) return null;
  return () => queries.forEach((query) => void query.refetch());
}

/** Captured notes waiting to be sorted, and tasks without a bucket. */
function InboxPane({ accountId, title }: { accountId: string; title: string }) {
  const { t } = useT();
  const notesQuery = useSpaceNotes(accountId, "inbox");
  const tasksQuery = useSpaceTasks(accountId);
  const { data: notes = [], isLoading } = notesQuery;
  const { data: tasks = [] } = tasksQuery;
  const retry = retryOf(notesQuery, tasksQuery);
  const actions = useSpaceActions(accountId);
  const sorting = useSpaceUi((s) => s.sorting);
  const phone = useIsPhone();
  const open = tasksOf(tasks, "inbox");
  const unsorted = notes.filter((note) => !sorting[note.id]).map((note) => note.id);
  return (
    <>
      <PaneHeader title={title}>
        {unsorted.length > 1 &&
          (phone ? (
            <IconButton
              icon={ICONS.ai}
              label={t("space.inbox.sortAll")}
              onClick={() => void actions.process(unsorted)}
            />
          ) : (
            <Button
              variant="secondary"
              size="sm"
              title={t("space.sort.aiNote")}
              onClick={() => void actions.process(unsorted)}
            >
              <Icon icon={ICONS.ai} size="sm" />
              {t("space.inbox.sortAll")}
            </Button>
          ))}
      </PaneHeader>
      <div className="flex min-h-0 flex-1 flex-col overflow-y-auto">
        <div className="border-b border-hairline p-4">
          <SpaceCaptureBar accountId={accountId} />
        </div>
        {notes.length > 0 && (
          <ul aria-label={t("space.inbox.notes")} className="flex flex-col">
            {notes.map((note) => (
              <InboxNote key={note.id} accountId={accountId} note={note} />
            ))}
          </ul>
        )}
        {open.length > 0 && <TaskList accountId={accountId} tasks={open} />}
        {!isLoading &&
          notes.length === 0 &&
          open.length === 0 &&
          (retry ? (
            <LoadFailed message={t("space.loadFailed")} onRetry={retry} />
          ) : (
            <NyuRow scene="inbox" text={t("space.inbox.empty")} className="p-4" />
          ))}
      </div>
    </>
  );
}

export function InboxNote({ accountId, note }: { accountId: string; note: SpaceNote }) {
  const { t, i18n } = useT();
  const actions = useSpaceActions(accountId);
  const { data: journal = [] } = useJournal(accountId);
  const sorting = useSpaceUi((s) => !!s.sorting[note.id]);
  const phone = useIsPhone();
  const today = todayKey();
  const into = (target: SpaceBucket | "note" | "journal") =>
    void actions.sortNote(note, target, { date: today, entry: daysOnly(journal).find((e) => e.date === today) });
  return (
    <li className="group flex items-start gap-3 border-b border-hairline px-4 py-3">
      <Icon icon={ICONS.note} size="sm" className="mt-0.5 shrink-0 text-muted" />
      <div className="min-w-0 flex-1">
        <p className="text-[14px] break-words whitespace-pre-wrap">{note.text}</p>
        <p className="mt-0.5 text-[12px] text-muted">
          {new Date(note.createdAt).toLocaleString(i18n.language, { dateStyle: "medium", timeStyle: "short" })}
        </p>
        {sorting ? (
          <p role="status" className="mt-1 flex items-center gap-1.5 text-[12px] font-semibold text-accent-ink">
            <Icon icon={ICONS.ai} size="sm" />
            {t("space.sort.sorting")}
          </p>
        ) : (
          note.sortError && <p className="mt-1 text-[12px] text-muted">{sortErrorText(note.sortError)}</p>
        )}
      </div>
      <Menu
        align="end"
        items={[
          {
            label: t(note.sortError ? "space.sort.again" : "space.sort.ai"),
            icon: ICONS.ai,
            onSelect: () => void actions.process([note.id]),
          },
          { note: t("space.sort.aiNote") },
          { label: t("space.sort.today"), icon: ICONS.time, onSelect: () => into("today") },
          { label: t("space.sort.soon"), icon: ICONS.agenda, onSelect: () => into("soon") },
          { label: t("space.sort.planned"), icon: ICONS.calendar, onSelect: () => into("planned") },
          { label: t("space.sort.someday"), icon: ICONS.bookmark, onSelect: () => into("someday") },
          { label: t("space.sort.note"), icon: ICONS.note, onSelect: () => into("note") },
          { label: t("space.sort.journal"), icon: ICONS.notebook, onSelect: () => into("journal") },
          {
            label: t("space.delete"),
            icon: ICONS.delete,
            danger: true,
            onSelect: () => void actions.deleteNote(note.id),
          },
        ]}
        trigger={(menu) => (
          <Button
            variant="secondary"
            size={phone ? "md" : "sm"}
            onClick={menu.toggle}
            aria-haspopup={menu["aria-haspopup"]}
            aria-expanded={menu["aria-expanded"]}
            aria-controls={menu["aria-controls"]}
          >
            {t("space.sort.open")}
          </Button>
        )}
      />
    </li>
  );
}

/** Today, soon, planned or someday: a field for a new task and the open ones. */
function TaskPane({ accountId, bucket, title }: { accountId: string; bucket: SpaceBucket; title: string }) {
  const { t } = useT();
  const tasksQuery = useSpaceTasks(accountId);
  const { data: tasks = [], isLoading } = tasksQuery;
  const retry = retryOf(tasksQuery);
  const actions = useSpaceActions(accountId);
  const [text, setText] = useState("");
  const phone = useIsPhone();
  const open = tasksOf(tasks, bucket);
  const add = async (event: FormEvent) => {
    event.preventDefault();
    const name = text.trim();
    if (!name) return;
    // Planned needs a day: tomorrow, which the task's dialog moves.
    const fields = bucket === "planned" ? { title: name, due: dayFromToday(1) } : { title: name, bucket };
    if (await actions.createTask(fields)) setText("");
  };
  return (
    <>
      <PaneHeader title={title}>
        {/* On a phone it is a button in the page's bar (PhoneSpace). */}
        {bucket === "today" && !phone && (
          <IconButton
            icon={ICONS.review}
            label={t("space.review.open")}
            onClick={() => useSpaceUi.getState().setReview({})}
          />
        )}
      </PaneHeader>
      <form className="flex gap-2 border-b border-hairline p-4" onSubmit={(e) => void add(e)}>
        <TextInput
          aria-label={t("space.task.new")}
          placeholder={t("space.task.newPlaceholder")}
          value={text}
          maxLength={MAX_TITLE}
          onChange={(event) => setText(event.target.value)}
        />
        <Button variant="primary" type="submit" disabled={!text.trim()}>
          {t("space.task.add")}
        </Button>
      </form>
      <div className="min-h-0 flex-1 overflow-y-auto">
        {open.length > 0 ? (
          <TaskList accountId={accountId} tasks={open} />
        ) : (
          !isLoading &&
          (retry ? (
            <LoadFailed message={t("space.loadFailed")} onRetry={retry} />
          ) : (
            <NyuRow scene="done" text={t(`space.empty.${bucket}`)} className="p-4" />
          ))
        )}
      </div>
    </>
  );
}

/** Tasks with a box to tick off; a click opens the task. Subtasks sit under their parent. */
export function TaskList({ accountId, tasks }: { accountId: string; tasks: SpaceTask[] }) {
  const { t } = useT();
  const ids = new Set(tasks.map((task) => task.id));
  const top = tasks.filter((task) => !task.parentId || !ids.has(task.parentId));
  const children = (id: string) => tasks.filter((task) => task.parentId === id);
  const rows = top.flatMap((task) => [
    { task, depth: 0 },
    ...children(task.id).map((child) => ({ task: child, depth: 1 })),
  ]);
  return (
    <>
      <ul aria-label={t("space.tasks")} className="flex flex-col">
        {rows.map(({ task, depth }) => (
          <TaskRow
            key={task.id}
            accountId={accountId}
            task={task}
            depth={depth}
            onOpen={() => useSpaceUi.getState().openTask(task.id)}
          />
        ))}
      </ul>
    </>
  );
}

export function TaskRow({
  accountId,
  task,
  depth,
  onOpen,
}: {
  accountId: string;
  task: SpaceTask;
  depth: number;
  onOpen: () => void;
}) {
  const { t, i18n } = useT();
  const actions = useSpaceActions(accountId);
  const day = dueDay(task);
  const overdue = day !== null && day < todayKey();
  return (
    <li className={clsx("flex items-center gap-1 border-b border-hairline pr-2", depth > 0 ? "pl-10" : "pl-2")}>
      <label className="flex size-11 shrink-0 cursor-pointer items-center justify-center">
        <input
          type="checkbox"
          checked={task.done}
          aria-label={t("space.task.done", { title: task.title })}
          className="size-5 accent-[var(--uwu-accent)]"
          onChange={() => void actions.complete(task)}
        />
      </label>
      <button
        type="button"
        onClick={onOpen}
        className="flex min-h-11 min-w-0 flex-1 flex-col justify-center py-2 text-left"
      >
        <span className="truncate text-[14px]">{task.title || t("space.task.untitled")}</span>
        {(day || task.notes || task.alert) && (
          <span className="flex gap-2 text-[12px] text-muted">
            {day && (
              <span className={clsx(overdue && "font-semibold text-danger")}>
                {overdue && `${t("space.home.overdue")} · `}
                {new Date(`${day}T12:00:00`).toLocaleDateString(i18n.language, {
                  weekday: "short",
                  day: "numeric",
                  month: "short",
                })}
                {task.due && task.due.length > 10 ? ` ${task.due.slice(11, 16)}` : ""}
              </span>
            )}
            {task.alert && (
              <span className="flex shrink-0 items-center gap-0.5" title={t("space.task.alert")}>
                <Icon icon={ICONS.reminder} size="sm" />
                <span className="sr-only">{t("space.task.alert")}</span>
                {task.alert.slice(0, 10) !== (day ?? todayKey())
                  ? `${new Date(`${task.alert.slice(0, 10)}T12:00:00`).toLocaleDateString(i18n.language, { day: "numeric", month: "short" })} `
                  : ""}
                {task.alert.slice(11, 16)}
              </span>
            )}
            {task.notes && <span className="min-w-0 truncate">{task.notes.split("\n")[0]}</span>}
          </span>
        )}
      </button>
      <IconButton icon={ICONS.edit} size="sm" label={t("space.task.edit", { title: task.title })} onClick={onOpen} />
    </li>
  );
}

/** Notes the AI sorted, newest first, each with what it made and "Undo". */
function ProcessedPane({ accountId, title }: { accountId: string; title: string }) {
  const { t, i18n } = useT();
  const notesQuery = useSpaceNotes(accountId, "processed");
  const tasksQuery = useSpaceTasks(accountId);
  const { data: notes = [], isLoading } = notesQuery;
  const { data: tasks = [] } = tasksQuery;
  const retry = retryOf(notesQuery, tasksQuery);
  const actions = useSpaceActions(accountId);
  const [undoing, setUndoing] = useState<string | null>(null);
  return (
    <>
      <PaneHeader title={title} />
      <Dialog open={undoing !== null} onClose={() => setUndoing(null)} width="sm">
        {undoing && (
          <div className="flex flex-col items-center gap-3 px-6 pt-2 pb-6 text-center">
            <h2 className="text-[18px] font-extrabold text-balance">{t("space.sort.undoTitle")}</h2>
            <p className="text-[13px] text-muted">{t("space.sort.undoBody")}</p>
            <div className="flex flex-wrap justify-center gap-2 pt-1">
              <ArmedButton
                variant="danger"
                autoFocus
                onClick={() => {
                  setUndoing(null);
                  void actions.undo(undoing);
                }}
              >
                {t("space.undo")}
              </ArmedButton>
              <Button variant="ghost" onClick={() => setUndoing(null)}>
                {t("common.cancel")}
              </Button>
            </div>
          </div>
        )}
      </Dialog>
      <div className="flex min-h-0 flex-1 flex-col overflow-y-auto">
        {notes.length > 0 ? (
          <ul aria-label={title} className="flex flex-col">
            {notes.map((note) => (
              <li key={note.id} className="flex items-start gap-3 border-b border-hairline px-4 py-3">
                <Icon icon={ICONS.ai} size="sm" className="mt-0.5 shrink-0 text-muted" />
                <div className="min-w-0 flex-1">
                  <p className="text-[14px] break-words whitespace-pre-wrap">{note.text}</p>
                  <p className="mt-0.5 text-[12px] text-muted">
                    {new Date(note.updatedAt).toLocaleString(i18n.language, {
                      dateStyle: "medium",
                      timeStyle: "short",
                    })}
                  </p>
                  <ResultList accountId={accountId} note={note} tasks={tasks} />
                </div>
                <Button variant="secondary" size="sm" onClick={() => setUndoing(note.id)}>
                  <Icon icon={ICONS.undo} size="sm" />
                  {t("space.undo")}
                </Button>
              </li>
            ))}
          </ul>
        ) : (
          !isLoading &&
          (retry ? (
            <LoadFailed message={t("space.loadFailed")} onRetry={retry} />
          ) : (
            <NyuRow scene="inbox" text={t("space.processed.empty")} className="p-4" />
          ))
        )}
      </div>
    </>
  );
}

/**
 * What the AI made of a note; an open task opens on a click, a suggested event opens the calendar's
 * editor filled in (it has no participants, so nobody gets invited).
 */
function ResultList({ accountId, note, tasks }: { accountId: string; note: SpaceNote; tasks: SpaceTask[] }) {
  const { t } = useT();
  const results = note.results ?? [];
  const labels = resultLabels(results, tasks, t);
  if (!labels.some((label) => label !== null)) return null;
  const chip =
    "inline-flex min-h-7 items-center gap-1 rounded-full bg-accent-tint px-2.5 py-1 text-left text-[12px] font-semibold text-accent-ink";
  return (
    <ul aria-label={t("space.processed.results")} className="mt-1.5 flex flex-wrap gap-1.5">
      {results.map((result, index) => {
        const label = labels[index];
        if (label === null || label === undefined) return null;
        const open =
          result.type === "SpaceTask" && tasks.some((task) => task.id === result.id)
            ? () => useSpaceUi.getState().openTask(result.id)
            : result.type === "EventSuggestion"
              ? () =>
                  useCalendarUi.getState().openEditor({ occurrence: null, draft: suggestionDraft(result, accountId) })
              : null;
        const linkTask = result.type === "SpaceTask" ? tasks.find((task) => task.id === result.id) : undefined;
        const suggested = linkTask && result.type === "SpaceTask" ? (result.suggestedLinks ?? []) : [];
        return (
          <li key={index} className="contents">
            {suggested.map((link) => (
              <SuggestedLink key={`${link.type}:${link.id}`} accountId={accountId} task={linkTask!} link={link} />
            ))}
            {open ? (
              <button
                type="button"
                className={clsx(chip, "hover:underline")}
                title={result.type === "EventSuggestion" ? t("space.result.addEvent") : undefined}
                onClick={open}
              >
                {result.type === "EventSuggestion" && <Icon icon={ICONS.add} size="sm" />}
                {label}
              </button>
            ) : (
              <span className={chip}>{label}</span>
            )}
          </li>
        );
      })}
    </ul>
  );
}

/** A contact the AI found for a task's person: a click links them, as long as it isn't linked yet. */
function SuggestedLink({ accountId, task, link }: { accountId: string; task: SpaceTask; link: SpaceLink }) {
  const { t } = useT();
  const actions = useSpaceActions(accountId);
  const { data: contacts = [] } = useContacts();
  const contact = contacts.find((c) => c.id === backend().prmContactPrefix(accountId) + link.id);
  if (link.type !== "contact" || task.links?.some((l) => l.type === link.type && l.id === link.id)) return null;
  const name = contact?.displayName ?? t("space.links.type.contact");
  return (
    <button
      type="button"
      className="inline-flex min-h-7 items-center gap-1 rounded-full border border-dashed border-accent px-2.5 py-1 text-[12px] font-semibold text-accent-ink hover:bg-accent-tint"
      onClick={() => void actions.setLinks("SpaceTask", task.id, withLink(task.links, link))}
    >
      <Icon icon={ICONS.link} size="sm" />
      {t("space.links.suggested", { name, title: task.title })}
    </button>
  );
}

/** A suggested event as a new event's first values; a day alone is all-day, no end is an hour. */
function suggestionDraft(
  result: Extract<SpaceResult, { type: "EventSuggestion" }>,
  accountId: string,
): NonNullable<EditorRequest["draft"]> {
  const allDay = result.start.length === 10;
  const start = allDay ? withClock(result.start, "00:00") : result.start;
  const end = allDay
    ? withClock(addDays(result.end?.slice(0, 10) ?? result.start, 1), "00:00")
    : (result.end ?? addMinutes(start, 60));
  return { start, end, allDay, title: result.title, description: result.notes ?? "", accountId };
}
