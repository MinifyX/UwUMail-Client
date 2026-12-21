import { Button, IconButton, ICONS, Tag, TextArea, Toggle } from "@uwusuite/design";
import clsx from "clsx";
import { useEffect, useRef, useState, type ReactNode } from "react";
import type { JournalEntry, SpaceLink } from "@/backend/types";
import { useT } from "@/i18n";
import { addDays, clockOf, todayKey, type DateKey } from "@/lib/calendarDates";
import { useUi } from "@/state/ui";
import { useOccurrences } from "../calendar/useCalendarData";
import { PaneHeader, TaskList } from "./SpaceView";
import { JournalPhotos, MoodPicker, PromptCard } from "./SpaceJournalExtras";
import { SpaceLinks } from "./SpaceLinks";
import { daysOnly, draftOf, dueDay, MAX_TEXT, setDraft, yearsLabel, spaceSetting, weekDays } from "./space";
import { useJournal, useSpaceActions, useSpacePrompt, useSpaceSettings, useSpaceTasks, useSpaceUi } from "./useSpace";

const dayLabel = (day: DateKey, language: string, options: Intl.DateTimeFormatOptions) =>
  new Date(`${day}T12:00:00`).toLocaleDateString(language, options);

/** A week, day by day: the calendar's events, the tasks due and the journal entry of each day. */
export function PlannerPane({ accountId, title, leading }: { accountId: string; title: string; leading?: ReactNode }) {
  const { t, i18n } = useT();
  const [week, setWeek] = useState(0);
  const days = weekDays(week);
  const today = todayKey();
  const { data: events = [] } = useOccurrences(days);
  const { data: tasks = [] } = useSpaceTasks(accountId);
  const { data: journal = [] } = useJournal(accountId);
  return (
    <>
      <PaneHeader title={title} leading={leading}>
        <IconButton icon={ICONS.previous} label={t("space.planner.previous")} onClick={() => setWeek(week - 1)} />
        <Button variant="secondary" size="sm" disabled={week === 0} onClick={() => setWeek(0)}>
          {t("space.planner.thisWeek")}
        </Button>
        <IconButton icon={ICONS.next} label={t("space.planner.next")} onClick={() => setWeek(week + 1)} />
      </PaneHeader>
      <ol className="min-h-0 flex-1 overflow-y-auto">
        {days.map((day) => {
          const dayEvents = events.filter((event) => event.start.slice(0, 10) <= day && event.end > `${day}T00:00:00`);
          // Overdue tasks show on today, so nothing open is lost before this week.
          const due = tasks.filter((task) => {
            const at = dueDay(task);
            return at === day || (day === today && at !== null && at < today);
          });
          const entry = daysOnly(journal).find((e) => e.date === day);
          return (
            <li key={day} aria-current={day === today ? "date" : undefined} className="border-b border-hairline">
              <h2
                className={clsx(
                  "sticky top-0 bg-surface px-4 pt-3 pb-1 text-[13px] font-semibold",
                  day === today ? "text-accent-ink" : "text-muted",
                )}
              >
                {dayLabel(day, i18n.language, { weekday: "long", day: "numeric", month: "long" })}
                {day === today && ` · ${t("space.planner.today")}`}
              </h2>
              {dayEvents.length === 0 && due.length === 0 && !entry && (
                <p className="px-4 pb-3 text-[13px] text-muted">{t("space.planner.free")}</p>
              )}
              {dayEvents.length > 0 && (
                <ul aria-label={t("space.planner.events")} className="flex flex-col gap-1 px-4 pb-2">
                  {dayEvents.map((event) => (
                    <li key={event.id} className="flex items-center gap-2 text-[13.5px]">
                      <span
                        aria-hidden
                        className="h-4 w-1 shrink-0 rounded-full bg-accent"
                        style={event.color ? { backgroundColor: event.color } : undefined}
                      />
                      <span className="w-12 shrink-0 text-muted tabular-nums">
                        {event.allDay ? t("space.planner.allDay") : clockOf(event.start)}
                      </span>
                      <button
                        type="button"
                        className="min-w-0 truncate text-left hover:underline"
                        onClick={() => useUi.getState().setSection("calendar")}
                      >
                        {event.title}
                      </button>
                    </li>
                  ))}
                </ul>
              )}
              {due.length > 0 && <TaskList accountId={accountId} tasks={due} />}
              {entry && (
                <button
                  type="button"
                  onClick={() => useSpaceUi.getState().openJournal(day)}
                  className="mx-4 mb-3 flex max-w-full items-center gap-2 text-left text-[13px] text-muted hover:text-ink"
                >
                  <span className="shrink-0 font-semibold">{t("space.area.journal")}:</span>
                  <span className="min-w-0 truncate">{entry.private ? t("space.journal.private") : entry.text}</span>
                </button>
              )}
            </li>
          );
        })}
      </ol>
    </>
  );
}

/** One entry per day: the open day to write in, and the days written before. */
export function JournalPane({ accountId, title, leading }: { accountId: string; title: string; leading?: ReactNode }) {
  const { t, i18n } = useT();
  const today = todayKey();
  const date = useSpaceUi((s) => s.journalDate) ?? today;
  const { data: journal = [], isSuccess } = useJournal(accountId);
  const entry = daysOnly(journal).find((e) => e.date === date);
  const go = (day: DateKey) => useSpaceUi.getState().openJournal(day === today ? null : day);
  return (
    <>
      <PaneHeader title={title} leading={leading}>
        <IconButton icon={ICONS.previous} label={t("space.journal.previous")} onClick={() => go(addDays(date, -1))} />
        <Button variant="secondary" size="sm" disabled={date === today} onClick={() => go(today)}>
          {t("space.planner.today")}
        </Button>
        <IconButton
          icon={ICONS.next}
          label={t("space.journal.next")}
          disabled={date >= today}
          onClick={() => go(addDays(date, 1))}
        />
      </PaneHeader>
      <div className="flex min-h-0 flex-1 max-md:flex-col">
        <div className="flex min-w-0 flex-1 flex-col gap-3 p-4">
          <h2 className="text-[15px] font-semibold">
            {dayLabel(date, i18n.language, { weekday: "long", day: "numeric", month: "long", year: "numeric" })}
          </h2>
          {isSuccess && <JournalEditor key={date} accountId={accountId} date={date} entry={entry} />}
        </div>
        {journal.length > 0 && (
          <nav
            aria-label={t("space.journal.days")}
            className="overflow-y-auto border-hairline max-md:max-h-48 max-md:border-t md:w-[260px] md:border-l"
          >
            <ul className="flex flex-col p-2">
              {journal.map((e) => (
                <li key={e.id}>
                  <button
                    type="button"
                    aria-current={!e.review && e.date === date ? "date" : undefined}
                    onClick={() => (e.review ? useSpaceUi.getState().openYearReview({ id: e.id }) : go(e.date))}
                    className={clsx(
                      "flex w-full flex-col rounded-xl px-2.5 py-1.5 text-left",
                      !e.review && e.date === date ? "bg-accent-tint text-accent-ink" : "hover:bg-hairline",
                    )}
                  >
                    <span className="flex items-center gap-1.5 text-[13px] font-semibold">
                      {dayLabel(e.date, i18n.language, {
                        weekday: "short",
                        day: "numeric",
                        month: "short",
                        year: "numeric",
                      })}
                      {e.review && <Tag tone="pink">{t("space.yearReview.badge")}</Tag>}
                    </span>
                    <span className="truncate text-[12px] text-muted">
                      {e.review
                        ? t("space.yearReview.title", { years: yearsLabel(e.review.years) })
                        : e.private
                          ? t("space.journal.private")
                          : e.text || "…"}
                    </span>
                  </button>
                </li>
              ))}
            </ul>
          </nav>
        )}
      </div>
    </>
  );
}

/**
 * Saves a second after typing stops and when the field is left; nothing is written for an empty new
 * day. Text that couldn't be written stays as a draft on this device and comes back here.
 */
function JournalEditor({ accountId, date, entry }: { accountId: string; date: DateKey; entry?: JournalEntry }) {
  const { t } = useT();
  const actions = useSpaceActions(accountId);
  const { data: settings = {} } = useSpaceSettings(accountId);
  const today = todayKey();
  const prompts = spaceSetting(settings, "space.journal.prompts") !== "off";
  // Today's prompt; an entry keeps the one it answers.
  const { data: dayPrompt } = useSpacePrompt(accountId, date, prompts && !entry?.prompt && date === today);
  const prompt = entry?.prompt ?? (prompts && date === today ? dayPrompt : null) ?? null;
  const [mood, setMood] = useState(entry?.mood ?? null);
  // Photos and links as this editor last wrote them: the query only follows after a refetch, and a
  // list built on an older one would delete the photos added since.
  const [lists, setLists] = useState({ photos: entry?.photos ?? [], links: entry?.links ?? [] });
  const listsNow = useRef(lists);
  const waiting = useRef(0);
  // A newer entry (another device, a refetch) wins while nothing of this editor waits.
  useEffect(() => {
    if (waiting.current > 0) return;
    setMood(entry?.mood ?? null);
    listsNow.current = { photos: entry?.photos ?? [], links: entry?.links ?? [] };
    setLists(listsNow.current);
  }, [entry?.mood, entry?.photos, entry?.links]);
  const draftKey = `${accountId}:journal:${date}`;
  const [text, setText] = useState(() => draftOf(draftKey) ?? entry?.text ?? "");
  // What the server has; null after a failed write, so the next save tries again.
  const saved = useRef<string | null>(entry?.text ?? "");
  // The entry's id, also right after this editor made it; saves wait for each other, so a day gets one.
  const entryId = useRef(entry?.id);
  const queue = useRef<Promise<unknown>>(Promise.resolve());
  const timer = useRef<number | undefined>(undefined);
  // `patch` as a function is read when the write's turn comes, so it sends the newest lists.
  const write = (patch: Partial<JournalEntry> | (() => Partial<JournalEntry>)) => {
    waiting.current += 1;
    const done = queue.current.then(async () => {
      const fields = typeof patch === "function" ? patch() : patch;
      const result = await actions.saveJournal(date, entryId.current ?? entry?.id, fields);
      waiting.current -= 1;
      if (!result) return result;
      entryId.current = result.id;
      const sent = fields.photos;
      if (sent && result.photos) {
        // The server's ids for the uploads just sent; a merged day (other length) takes its list.
        const ids = new Map(sent.map((id, index) => [id, result.photos![index]!]));
        const photos =
          sent.length === result.photos.length ? listsNow.current.photos.map((id) => ids.get(id) ?? id) : result.photos;
        changeLists({ ...listsNow.current, photos });
      }
      return result;
    });
    queue.current = done;
    return done;
  };
  const changeLists = (next: { photos: string[]; links: SpaceLink[] }) => {
    listsNow.current = next;
    setLists(next);
  };
  const writeList = <K extends "photos" | "links">(key: K, update: (now: (typeof lists)[K]) => (typeof lists)[K]) => {
    changeLists({ ...listsNow.current, [key]: update(listsNow.current[key]) });
    return write(() => ({ [key]: listsNow.current[key] }));
  };
  const latest = useRef(text);
  const save = () => {
    window.clearTimeout(timer.current);
    const now = latest.current;
    if (now === saved.current) return;
    saved.current = now;
    // The first text of the day remembers the prompt it was written to.
    const answered = prompt && !entry?.prompt && now.trim() ? { prompt } : {};
    void write({ text: now, ...answered }).then((result) => {
      if (!result) {
        if (saved.current === now) saved.current = null;
        setDraft(draftKey, latest.current);
        return;
      }
      setDraft(draftKey, null);
      // Another device had made the day: its text is now above this one's.
      if (result.before) {
        saved.current = result.before + now;
        latest.current = result.before + latest.current;
        setText(latest.current);
      }
    });
  };
  // Leaving the day (or Space) saves what is still waiting.
  const saveOnLeave = useRef(save);
  useEffect(() => {
    saveOnLeave.current = save;
  });
  useEffect(() => () => saveOnLeave.current(), []);
  return (
    <>
      {spaceSetting(settings, "space.journal.mood") !== false && (
        <MoodPicker
          mood={mood}
          onChange={(value) => {
            setMood(value);
            void write({ mood: value });
          }}
        />
      )}
      {prompt && <PromptCard prompt={prompt} />}
      <TextArea
        aria-label={t("space.journal.text")}
        placeholder={t("space.journal.placeholder")}
        value={text}
        maxLength={MAX_TEXT}
        className="min-h-60 flex-1 resize-none py-3"
        onChange={(event) => {
          setText(event.target.value);
          latest.current = event.target.value;
          window.clearTimeout(timer.current);
          timer.current = window.setTimeout(save, 1000);
        }}
        onBlur={save}
      />
      <Toggle
        checked={entry?.private ?? false}
        disabled={!entry}
        onChange={(value) => void write({ private: value })}
        label={t("space.journal.privateLabel")}
        description={t("space.journal.privateDesc")}
      />
      {spaceSetting(settings, "space.journal.photos") !== false && (
        <JournalPhotos accountId={accountId} photos={lists.photos} onChange={(update) => writeList("photos", update)} />
      )}
      <SpaceLinks
        accountId={accountId}
        links={lists.links}
        onChange={(links) => void writeList("links", () => links)}
      />
    </>
  );
}
