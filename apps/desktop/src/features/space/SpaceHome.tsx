import { Button, GroupedList, ICONS, ListRow, ListSection, Skeleton, useDelayedVisible } from "@uwusuite/design";
import clsx from "clsx";
import type { ReactNode } from "react";
import type { SpaceTask } from "@/backend/types";
import { NyuScene, type SceneName } from "@/components/nyu/scenes";
import { SectionCard } from "@/components/ui/SectionCard";
import { useT } from "@/i18n";
import { addDays, clockOf, todayKey, type DateKey } from "@/lib/calendarDates";
import { useIsPhone } from "@/lib/device";
import { mobilePlatform as platform } from "../mobile/TabScreen";
import { useUi } from "@/state/ui";
import { useOccurrences } from "../calendar/useCalendarData";
import { LoadFailed } from "../receipts/ReceiptsView";
import { SpaceCaptureBar } from "./SpaceCaptureBar";
import { MoodPicker, PromptCard } from "./SpaceJournalExtras";
import { InboxNote, retryOf, TaskList } from "./SpaceView";
import { daysOnly, dueDay, dueToday, MOODS, spaceSetting, tasksOf, upcoming } from "./space";
import {
  useJournal,
  useSpaceActions,
  useSpaceNotes,
  useSpacePrompt,
  useSpaceSettings,
  useSpaceTasks,
  useSpaceUi,
} from "./useSpace";

/** An empty card or list: small Nyu and one line. Never for errors (they get a retry). */
export function NyuRow({ scene, text, className }: { scene: SceneName; text: string; className?: string }) {
  return (
    <div className={clsx("flex items-center gap-3", className)}>
      <span aria-hidden className="shrink-0">
        <NyuScene name={scene} className="h-16 w-auto" />
      </span>
      <p className="text-body text-muted">{text}</p>
    </div>
  );
}

/** Card actions: 44-px touch targets on a phone, compact on the desktop. */
const useActionSize = () => (useIsPhone() ? "md" : "sm");

/** The card's end: its actions, right-aligned. */
function CardActions({ children }: { children: ReactNode }) {
  return <div className="-mb-1 flex flex-wrap items-center justify-end gap-1 pt-1">{children}</div>;
}

/** Loading (a skeleton after a moment), failed (a retry, no Nyu), or the card's content. */
function CardState({
  loading,
  retry,
  children,
}: {
  loading: boolean;
  retry: (() => void) | null;
  children: ReactNode;
}) {
  const { t } = useT();
  const skeleton = useDelayedVisible(loading);
  if (loading) return skeleton ? <Skeleton lines={3} /> : null;
  if (retry) return <LoadFailed message={t("space.loadFailed")} onRetry={retry} />;
  return <>{children}</>;
}

/**
 * Heute: the capture bar and what matters today (due tasks, the inbox, the journal, the next days).
 * Phones add the "Mehr" list; the desktop has it in the sidebar.
 */
export function SpaceHome({ accountId }: { accountId: string }) {
  const { t, i18n } = useT();
  const phone = useIsPhone();
  const cards = (
    <>
      <DueCard accountId={accountId} />
      <InboxCard accountId={accountId} />
      <JournalCard accountId={accountId} />
      <UpcomingCard accountId={accountId} />
    </>
  );
  if (phone)
    return (
      <>
        <div className="flex flex-col gap-3 px-4 pt-1 pb-2">
          <SpaceCaptureBar accountId={accountId} />
          {cards}
        </div>
        <MoreList />
      </>
    );
  return (
    <div className="min-h-0 flex-1 overflow-y-auto">
      <div className="mx-auto flex max-w-[960px] flex-col gap-4 px-6 pt-6 pb-8">
        <header>
          <h1 className="text-title leading-tight font-extrabold">{t("space.area.home")}</h1>
          <p className="text-body text-muted">
            {new Date().toLocaleDateString(i18n.language, { weekday: "long", day: "numeric", month: "long" })}
          </p>
        </header>
        <SpaceCaptureBar accountId={accountId} />
        <div className="grid grid-cols-[repeat(auto-fit,minmax(340px,1fr))] items-start gap-3">{cards}</div>
      </div>
    </div>
  );
}

/** Rows from the app's lists inside a card: flush with its edges, no line under the last. */
const FLUSH = "-mx-2 [&_li:last-child]:border-b-0";

function DueCard({ accountId }: { accountId: string }) {
  const { t } = useT();
  const actionSize = useActionSize();
  const query = useSpaceTasks(accountId);
  const due = dueToday(query.data ?? [], todayKey());
  // "Alle" opens the "Für heute" list, which holds only that bucket (the card adds overdue and reminders).
  const listed = tasksOf(query.data ?? [], "today").length;
  const ui = useSpaceUi.getState;
  return (
    <SectionCard icon={ICONS.time} title={t("space.home.due")} count={due.length} busy={query.isLoading}>
      <CardState loading={query.isLoading} retry={retryOf(query)}>
        {due.length === 0 ? (
          <NyuRow scene="done" text={t("space.empty.today")} />
        ) : (
          <div className={FLUSH}>
            <TaskList accountId={accountId} tasks={due.slice(0, 6)} />
          </div>
        )}
      </CardState>
      <CardActions>
        <Button size={actionSize} variant="ghost" icon={ICONS.review} onClick={() => ui().setReview({})}>
          {t("space.home.dayReview")}
        </Button>
        {listed > 0 && (
          <Button size={actionSize} variant="ghost" onClick={() => ui().openList("today")}>
            {t("space.home.all", { count: listed })}
          </Button>
        )}
      </CardActions>
    </SectionCard>
  );
}

function InboxCard({ accountId }: { accountId: string }) {
  const { t } = useT();
  const actionSize = useActionSize();
  const notesQuery = useSpaceNotes(accountId, "inbox");
  const tasksQuery = useSpaceTasks(accountId);
  const actions = useSpaceActions(accountId);
  const sorting = useSpaceUi((s) => s.sorting);
  const notes = notesQuery.data ?? [];
  const tasks = tasksOf(tasksQuery.data ?? [], "inbox");
  const total = notes.length + tasks.length;
  const unsorted = notes.filter((note) => !sorting[note.id]).map((note) => note.id);
  const shownNotes = notes.slice(0, 3);
  const shownTasks = tasks.slice(0, 3 - shownNotes.length);
  const loading = notesQuery.isLoading || tasksQuery.isLoading;
  return (
    <SectionCard icon={ICONS.inbox} title={t("space.home.inbox")} count={total} busy={loading}>
      <CardState loading={loading} retry={retryOf(notesQuery, tasksQuery)}>
        {total === 0 ? (
          <NyuRow scene="inbox" text={t("space.inbox.empty")} />
        ) : (
          <>
            {shownNotes.length > 0 && (
              <ul
                aria-label={t("space.inbox.notes")}
                className="-mx-4 flex flex-col sm:-mx-5 [&>li:last-child]:border-b-0"
              >
                {shownNotes.map((note) => (
                  <InboxNote key={note.id} accountId={accountId} note={note} />
                ))}
              </ul>
            )}
            {shownTasks.length > 0 && (
              <div className={FLUSH}>
                <TaskList accountId={accountId} tasks={shownTasks} />
              </div>
            )}
          </>
        )}
      </CardState>
      {(unsorted.length > 1 || total > 0) && (
        <CardActions>
          {unsorted.length > 1 && (
            <Button
              size={actionSize}
              variant="ghost"
              icon={ICONS.ai}
              title={t("space.sort.aiNote")}
              onClick={() => void actions.process(unsorted)}
            >
              {t("space.inbox.sortAll")}
            </Button>
          )}
          <Button size={actionSize} variant="ghost" onClick={() => useSpaceUi.getState().openList("inbox")}>
            {t("space.home.all", { count: total })}
          </Button>
        </CardActions>
      )}
    </SectionCard>
  );
}

function JournalCard({ accountId }: { accountId: string }) {
  const { t } = useT();
  const actionSize = useActionSize();
  const today = todayKey();
  const query = useJournal(accountId);
  const { data: settings = {} } = useSpaceSettings(accountId);
  const actions = useSpaceActions(accountId);
  const entry = daysOnly(query.data ?? []).find((e) => e.date === today);
  const prompts = spaceSetting(settings, "space.journal.prompts") !== "off";
  const moods = spaceSetting(settings, "space.journal.mood") !== false;
  const { data: prompt } = useSpacePrompt(accountId, today, prompts && query.isSuccess && !entry);
  const write = () => useSpaceUi.getState().openJournal(null);
  return (
    <SectionCard icon={ICONS.notebook} title={t("space.home.journal")} busy={query.isLoading}>
      <CardState loading={query.isLoading} retry={retryOf(query)}>
        {entry ? (
          <button type="button" onClick={write} className="flex items-start gap-2 rounded-xl text-left">
            {entry.mood ? (
              <span aria-label={t(`space.journal.moods.${entry.mood}`)} className="text-[22px] leading-none">
                {MOODS[entry.mood - 1]}
              </span>
            ) : null}
            <span className="line-clamp-3 min-w-0 text-body break-words whitespace-pre-wrap">
              {entry.private ? t("space.journal.private") : entry.text || t("space.journal.placeholder")}
            </span>
          </button>
        ) : prompt || moods ? (
          <div className="flex flex-col gap-2">
            {prompt && <PromptCard prompt={prompt} />}
            {moods && (
              <MoodPicker mood={null} onChange={(mood) => void actions.saveJournal(today, undefined, { mood })} />
            )}
          </div>
        ) : (
          <NyuRow scene="pick" text={t("space.journal.placeholder")} />
        )}
      </CardState>
      <CardActions>
        <Button size={actionSize} variant="ghost" icon={ICONS.edit} onClick={write}>
          {t("space.home.write")}
        </Button>
      </CardActions>
    </SectionCard>
  );
}

/** The next seven days from tomorrow: events and tasks with a day, at most six. Hidden when there are none. */
function UpcomingCard({ accountId }: { accountId: string }) {
  const { t, i18n } = useT();
  const actionSize = useActionSize();
  const today = todayKey();
  const days = Array.from({ length: 7 }, (_, i) => addDays(today, i + 1));
  const eventsQuery = useOccurrences(days);
  const tasksQuery = useSpaceTasks(accountId);
  const events = eventsQuery.data ?? [];
  const tasks = tasksQuery.data ?? [];
  const loading = eventsQuery.isLoading || tasksQuery.isLoading;
  const retry = retryOf(tasksQuery, eventsQuery);
  const soon = upcoming(tasks, today);
  type Item = { day: DateKey; key: string; node: ReactNode };
  const items: Item[] = [];
  for (const day of days) {
    for (const event of events.filter((e) => e.start.slice(0, 10) <= day && e.end > `${day}T00:00:00`))
      items.push({
        day,
        key: `e:${event.id}:${day}`,
        node: (
          <Row
            color={event.color ?? undefined}
            time={event.allDay ? t("space.planner.allDay") : clockOf(event.start)}
            title={event.title}
            onClick={() => useUi.getState().setSection("calendar")}
          />
        ),
      });
    for (const task of soon.filter((task: SpaceTask) => dueDay(task) === day))
      items.push({
        day,
        key: `t:${task.id}`,
        node: (
          <Row
            time={task.due && task.due.length > 10 ? task.due.slice(11, 16) : ""}
            title={task.title || t("space.task.untitled")}
            onClick={() => useSpaceUi.getState().openTask(task.id)}
          />
        ),
      });
  }
  // Hidden only when both loaded and nothing is coming; a failed load shows a retry instead.
  if (!loading && !retry && items.length === 0) return null;
  const shown = items.slice(0, 6);
  const shownDays = [...new Set(shown.map((item) => item.day))];
  return (
    <SectionCard icon={ICONS.agenda} title={t("space.home.upcoming")} busy={loading}>
      <CardState loading={loading} retry={retry}>
        {shownDays.map((day) => (
          <div key={day}>
            <h3 className="text-meta font-semibold text-muted">
              {new Date(`${day}T12:00:00`).toLocaleDateString(i18n.language, {
                weekday: "short",
                day: "numeric",
                month: "short",
              })}
            </h3>
            <ul className="flex flex-col">
              {shown
                .filter((item) => item.day === day)
                .map((item) => (
                  <li key={item.key}>{item.node}</li>
                ))}
            </ul>
          </div>
        ))}
      </CardState>
      <CardActions>
        <Button
          size={actionSize}
          variant="ghost"
          icon={ICONS.overview}
          onClick={() => useSpaceUi.getState().setArea("planner")}
        >
          {t("space.home.openPlanner")}
        </Button>
      </CardActions>
    </SectionCard>
  );
}

function Row({ color, time, title, onClick }: { color?: string; time: string; title: string; onClick: () => void }) {
  return (
    <button type="button" onClick={onClick} className="flex min-h-11 w-full items-center gap-2 text-left text-body">
      <span
        aria-hidden
        className="h-4 w-1 shrink-0 rounded-full bg-accent"
        style={color ? { backgroundColor: color } : undefined}
      />
      <span className="min-w-16 shrink-0 whitespace-nowrap text-muted tabular-nums">{time}</span>
      <span className="min-w-0 truncate">{title}</span>
    </button>
  );
}

/** "Mehr" at the end of Heute on a phone: the pages that have no segment. */
function MoreList() {
  const { t } = useT();
  const ui = useSpaceUi.getState;
  return (
    <GroupedList platform={platform}>
      <ListSection header={t("space.top.more")}>
        <ListRow
          icon={ICONS.overview}
          iconTone="pink"
          title={t("space.area.planner")}
          onClick={() => ui().setArea("planner")}
        />
        <ListRow
          icon={ICONS.review}
          iconTone="warning"
          title={t("space.home.dayReview")}
          chevron={false}
          onClick={() => ui().setReview({})}
        />
        <ListRow
          icon={ICONS.history}
          iconTone="success"
          title={t("space.area.review")}
          onClick={() => ui().setArea("review")}
        />
        <ListRow
          icon={ICONS.ai}
          iconTone="neutral"
          title={t("space.area.processed")}
          onClick={() => ui().setArea("processed")}
        />
      </ListSection>
    </GroupedList>
  );
}
