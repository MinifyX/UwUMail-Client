import { Button, CHANNEL_ICONS, Icon, IconButton, ICONS, type IconProps, Tag } from "@uwusuite/design";
import clsx from "clsx";
import { useMemo, useState, type ReactNode } from "react";
import type { PrmApi, PrmChannel, PrmHandle } from "@/backend/prmChannels";
import type { ContactRecord } from "@/backend/types";
import { useT } from "@/i18n";
import { nextTime, parseDay } from "@/lib/birthdays";
import { todayKey } from "@/lib/calendarDates";
import { useIsPhone } from "@/lib/device";
import { ContactAvatar } from "../ContactAvatar";
import { daysOverdue, overdueContacts, relativeDay } from "../prm";
import { startCapture, startNewContact, useContactsUi } from "../state";
import { useContacts } from "../useContactsData";
import { speechAvailable } from "./CaptureSheet";
import { OpenChannelButton, useLater } from "./parts";
import { ROW_KINDS, SuggestionRow } from "./suggestions";
import {
  customChannels,
  mainChannel,
  useChannels,
  useHandles,
  usePrm2Api,
  usePrm2Run,
  useSuggestions,
} from "./usePrm2";

/** How many people "Melde dich mal" shows before "Alle". */
const SHOWN = 6;

const openContact = (id: string) => useContactsUi.setState({ selectedId: id, page: "all", view: "all" });

/** Heute: whom to get in touch with, what the server suggests, and the week's days. */
export function TodayPage({ className, header }: { className?: string; header?: ReactNode }) {
  const { t, i18n } = useT();
  const phone = useIsPhone();
  const api = usePrm2Api();
  const today = todayKey();
  const { data: contacts = [] } = useContacts();
  const later = useLater((s) => s.later);
  const overdue = useMemo(
    () => overdueContacts(contacts, today).filter((contact) => later[contact.id] !== today),
    [contacts, today, later],
  );
  const week = useMemo(() => thisWeek(contacts, today), [contacts, today]);
  const date = new Date().toLocaleDateString(i18n.language, { weekday: "long", day: "numeric", month: "long" });
  const birthdaySoon = week.find((day) => day.kind === "birthday");

  return (
    <section
      // Phones: the Screen's background, so no seam under its head.
      className={clsx("flex min-h-0 flex-col overflow-y-auto overscroll-contain", !phone && "bg-surface", className)}
      aria-labelledby="uwu-prm-today"
    >
      <div className={clsx("flex flex-col gap-5", phone ? "px-4 pt-2 pb-28" : "px-8 pt-6 pb-8")}>
        {header}
        {!phone && (
          <div className="flex flex-wrap items-end justify-between gap-3">
            <div className="min-w-0">
              <p className="text-meta font-semibold text-muted">{date}</p>
              <h1 id="uwu-prm-today" className="text-title leading-tight font-extrabold">
                {t("prm2.today.title")}
              </h1>
              <p className="text-body text-muted">
                {[
                  overdue.length > 0 && t("prm2.today.lead", { count: overdue.length }),
                  birthdaySoon &&
                    t("prm2.today.leadBirthday", {
                      name: birthdaySoon.contact.displayName,
                      when: relativeDay(birthdaySoon.date, today, i18n.language),
                    }),
                ]
                  .filter(Boolean)
                  .join(", ") || t("prm2.today.calm")}
              </p>
            </div>
            <Button icon={ICONS.addContact} onClick={() => startNewContact()}>
              {t("contacts.newContact")}
            </Button>
          </div>
        )}
        {phone && (
          <h2 id="uwu-prm-today" className="sr-only">
            {t("prm2.today.title")}
          </h2>
        )}
        <CaptureBar />
        <div className={clsx("grid gap-5", !phone && "xl:grid-cols-[minmax(0,1fr)_minmax(280px,360px)]")}>
          <div className="flex min-w-0 flex-col gap-5">
            <CheckInCard api={api} overdue={overdue} />
            <WeekCard week={week} today={today} />
          </div>
          <div className="flex min-w-0 flex-col gap-5">
            <SuggestionsCard api={api} contacts={contacts} />
          </div>
        </div>
      </div>
    </section>
  );
}

/** The one-line capture: type or speak, then the sheet shows what the AI found. */
function CaptureBar() {
  const { t } = useT();
  const [text, setText] = useState("");
  const submit = () => {
    startCapture([], text);
    setText("");
  };
  return (
    <form
      className="flex items-center gap-2 rounded-full border border-hairline bg-surface py-1.5 pr-1.5 pl-4 shadow-sm"
      onSubmit={(event) => {
        event.preventDefault();
        submit();
      }}
    >
      <Icon icon={ICONS.edit} className="shrink-0 text-accent-ink" />
      <input
        value={text}
        onChange={(event) => setText(event.target.value)}
        placeholder={t("prm2.capture.barPlaceholder")}
        aria-label={t("prm2.capture.title")}
        enterKeyHint="send"
        className="h-10 min-w-0 flex-1 bg-transparent text-body placeholder:text-muted focus:outline-none"
      />
      {speechAvailable() && (
        <IconButton icon={CHANNEL_ICONS.mic} label={t("prm2.capture.speak")} onClick={() => startCapture([], text)} />
      )}
      <Button type="submit" variant="primary" size="sm">
        {t("prm2.capture.save")}
      </Button>
    </form>
  );
}

export function Card({
  icon,
  title,
  action,
  children,
}: {
  icon: IconProps["icon"];
  title: string;
  action?: ReactNode;
  children: ReactNode;
}) {
  return (
    <section className="flex flex-col gap-2 rounded-[22px] border border-hairline bg-surface p-4 sm:p-5">
      <header className="flex items-center gap-2">
        <Icon icon={icon} className="shrink-0 text-accent-ink" />
        <h2 className="text-heading min-w-0 flex-1 font-extrabold">{title}</h2>
        {action}
      </header>
      {children}
    </section>
  );
}

function CheckInCard({ api, overdue }: { api: PrmApi | null; overdue: ContactRecord[] }) {
  const { t } = useT();
  const { data: channels = [] } = useChannels(api);
  const { data: handles = [] } = useHandles(api, {});
  return (
    <Card
      icon={ICONS.notifications}
      title={t("prm2.today.checkIn")}
      action={
        overdue.length > 0 && (
          <Button
            size="sm"
            variant="ghost"
            onClick={() => useContactsUi.setState({ page: "all", view: "overdue", selectedId: null })}
          >
            {t("prm2.today.all", { count: overdue.length })}
          </Button>
        )
      }
    >
      {overdue.length === 0 ? (
        <p className="py-2 text-body text-muted">{t("prm.noneOverdue")}</p>
      ) : (
        <ul className="flex flex-col" aria-label={t("prm2.today.checkIn")}>
          {overdue.slice(0, SHOWN).map((contact) => (
            <CheckInRow
              key={contact.id}
              api={api}
              contact={contact}
              channels={customChannels(channels)}
              handles={handles.filter((handle) => handle.contactId === contact.id)}
            />
          ))}
        </ul>
      )}
    </Card>
  );
}

/**
 * One person to get in touch with. "Später" is a button and, on touch screens, a swipe to the left
 * (a scroll-snap track: the row snaps back unless swiped past the middle).
 */
function CheckInRow({
  api,
  contact,
  channels,
  handles,
}: {
  api: PrmApi | null;
  contact: ContactRecord;
  channels: PrmChannel[];
  handles: PrmHandle[];
}) {
  const { t, i18n } = useT();
  const run = usePrm2Run();
  const snooze = useLater((s) => s.snooze);
  const today = todayKey();
  const prm = contact.prm!;
  const late = prm.stayInTouchDue ? daysOverdue(prm.stayInTouchDue, today) : 0;
  const main = mainChannel(handles, channels);
  const name = contact.displayName || t("contacts.nameless");
  const later = () => snooze(contact.id);

  return (
    <li className="relative overflow-hidden rounded-2xl">
      <div
        className="flex snap-x snap-mandatory [scrollbar-width:none] overflow-x-auto overscroll-x-none pointer-fine:overflow-x-hidden"
        onScroll={(event) => {
          const track = event.currentTarget;
          if (track.scrollLeft >= track.scrollWidth - track.clientWidth - 2) later();
        }}
      >
        <div className="flex w-full shrink-0 snap-start items-start gap-3 bg-surface px-2 py-3">
          <button type="button" onClick={() => openContact(contact.id)} className="shrink-0 rounded-full">
            <ContactAvatar contact={contact} />
            <span className="sr-only">{t("prm.openContact", { name })}</span>
          </button>
          <div className="flex min-w-0 flex-1 flex-col gap-1.5">
            <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
              <button
                type="button"
                onClick={() => openContact(contact.id)}
                className="text-body font-bold hover:underline"
              >
                {name}
              </button>
              <Tag tone="warning">{late > 0 ? t("prm2.today.over", { count: late }) : t("prm2.today.dueToday")}</Tag>
              <span className="min-w-0 truncate text-meta text-muted">
                {[
                  prm.stayInTouchDays && t("prm2.today.every", { count: prm.stayInTouchDays }),
                  prm.lastContact && relativeDay(prm.lastContact.date, today, i18n.language),
                ]
                  .filter(Boolean)
                  .join(" · ")}
              </span>
            </div>
            <div className="flex flex-wrap items-center gap-1.5">
              {main && <OpenChannelButton channel={main.channel} handle={main.handle.value} primary />}
              <Button
                size="sm"
                icon={ICONS.done}
                disabled={!api}
                onClick={() => void run(() => api!.checkIn([contact.id]), "prm2.toast.checkedIn")}
              >
                {t("prm2.today.checkedIn")}
              </Button>
              <IconButton icon={ICONS.reminder} size="sm" label={t("prm2.today.later", { name })} onClick={later} />
            </div>
          </div>
        </div>
        <div
          aria-hidden
          className="flex w-full shrink-0 snap-start items-center justify-end bg-accent-tint px-6 text-accent-ink pointer-fine:hidden"
        >
          <span className="flex items-center gap-2 font-bold">
            <Icon icon={ICONS.reminder} />
            {t("prm2.today.laterShort")}
          </span>
        </div>
      </div>
    </li>
  );
}

function SuggestionsCard({ api, contacts }: { api: PrmApi | null; contacts: ContactRecord[] }) {
  const { t } = useT();
  const { data: suggestions = [] } = useSuggestions(api);
  const { data: unassigned = [] } = useHandles(api, { unassigned: true });
  const rows = suggestions.filter((suggestion) => ROW_KINDS.has(suggestion.kind));
  if (!api || (rows.length === 0 && unassigned.length === 0)) return null;
  return (
    <Card icon={ICONS.ai} title={t("prm2.suggest.title")}>
      <ul className="flex flex-col divide-y divide-hairline">
        {rows.map((suggestion) => (
          <SuggestionRow
            key={suggestion.id}
            api={api}
            suggestion={suggestion}
            contact={contacts.find((contact) => contact.id === suggestion.contactId) ?? null}
          />
        ))}
        {unassigned.length > 0 && (
          <li className="flex flex-wrap items-center gap-3 py-3">
            <span
              className="flex size-10 shrink-0 items-center justify-center rounded-xl bg-canvas text-muted"
              aria-hidden
            >
              <Icon icon={ICONS.link} />
            </span>
            <p className="min-w-0 flex-1 text-body font-semibold">
              {t("prm2.assign.open", { count: unassigned.length })}
            </p>
            <Button size="sm" onClick={() => useContactsUi.setState({ page: "channels", selectedId: null })}>
              {t("prm2.assign.go")}
            </Button>
          </li>
        )}
      </ul>
    </Card>
  );
}

interface WeekDay {
  date: string;
  inDays: number;
  kind: "birthday" | "anniversary";
  age: number | null;
  contact: ContactRecord;
}

/** Birthdays and anniversaries of the next seven days, soonest first. */
function thisWeek(contacts: ContactRecord[], today: string): WeekDay[] {
  const days: WeekDay[] = [];
  for (const contact of contacts) {
    if (contact.prm?.archived) continue;
    for (const kind of ["birthday", "anniversary"] as const) {
      const day = parseDay(contact[kind]);
      if (!day) continue;
      const next = nextTime(day, today);
      if (next.inDays <= 7) days.push({ date: next.date, inDays: next.inDays, kind, age: next.age, contact });
    }
  }
  return days.sort((a, b) => a.inDays - b.inDays);
}

function WeekCard({ week, today }: { week: WeekDay[]; today: string }) {
  const { t, i18n } = useT();
  return (
    <Card icon={ICONS.calendar} title={t("prm2.today.week")}>
      {week.length === 0 ? (
        <p className="py-2 text-body text-muted">{t("prm2.today.weekEmpty")}</p>
      ) : (
        <ul className="flex flex-col">
          {week.map((day) => {
            const date = new Date(`${day.date}T12:00:00`);
            return (
              <li key={`${day.contact.id}-${day.kind}`}>
                <button
                  type="button"
                  onClick={() => openContact(day.contact.id)}
                  className="flex w-full items-center gap-3 rounded-2xl px-2 py-2.5 text-left hover:bg-canvas"
                >
                  <span className="flex w-10 shrink-0 flex-col items-center leading-tight">
                    <span className="text-meta font-semibold text-muted uppercase">
                      {date.toLocaleDateString(i18n.language, { weekday: "short" })}
                    </span>
                    <span className="text-heading font-extrabold tabular-nums">{date.getDate()}</span>
                  </span>
                  <Icon
                    icon={day.kind === "birthday" ? ICONS.birthday : ICONS.anniversary}
                    className="shrink-0 text-accent-ink"
                  />
                  <span className="flex min-w-0 flex-1 flex-col">
                    <span className="truncate text-body font-semibold">
                      {day.kind === "birthday"
                        ? day.age !== null
                          ? t("prm2.today.turns", { name: day.contact.displayName, count: day.age })
                          : t("prm2.today.birthday", { name: day.contact.displayName })
                        : t("prm2.today.anniversary", { name: day.contact.displayName })}
                    </span>
                    <span className="text-meta text-muted">{relativeDay(day.date, today, i18n.language)}</span>
                  </span>
                </button>
              </li>
            );
          })}
        </ul>
      )}
    </Card>
  );
}
