import { Button, Icon, IconButton, type IconProps, ICONS, TextInput } from "@uwusuite/design";
import { useState } from "react";
import { Avatar } from "@/components/ui/Avatar";
import { useT } from "@/i18n";
import { deviceTimeZone } from "@/lib/calendarDates";
import { showContact } from "../contacts/state";
import { BirthdayMark } from "./BirthdayMark";
import { describeRecurrence, eventColor, formatWhen } from "./format";
import { LinkedText } from "./LinkedText";
import { Popover } from "./Popover";
import { useCalendarUi } from "./state";
import { useCalendars, useEventActions } from "./useCalendarData";

/** Participants listed before "and N more". */
const SHOWN_PARTICIPANTS = 8;

function Detail({ icon: Glyph, children }: { icon: IconProps["icon"]; children: React.ReactNode }) {
  return (
    <div className="flex gap-3 text-[13.5px]">
      <Icon icon={Glyph} className="mt-0.5 shrink-0 text-muted" />
      <div className="min-w-0 flex-1">{children}</div>
    </div>
  );
}

/** What an event is, with edit and delete where that's allowed. */
export function EventPopover() {
  const { t } = useT();
  const popover = useCalendarUi((s) => s.popover);
  const close = useCalendarUi((s) => s.closePopover);
  const openEditor = useCalendarUi((s) => s.openEditor);
  const { data: calendars = [] } = useCalendars();
  const actions = useEventActions();
  if (!popover) return null;
  const { occurrence } = popover;
  const calendar = calendars.find((c) => c.id === occurrence.calendarId);
  const color = eventColor(occurrence, calendars);
  const title = occurrence.title || t("calendar.untitled");
  const zone = occurrence.timeZone && occurrence.timeZone !== deviceTimeZone() ? occurrence.timeZone : null;
  const birthday = occurrence.birthday ?? null;
  const prm = occurrence.prm ?? null;

  return (
    <Popover key={occurrence.id} anchor={popover.anchor} label={title} onClose={close}>
      <div className="flex items-center justify-end gap-0.5 px-2 pt-2">
        {!occurrence.readOnly && (
          <>
            <IconButton
              icon={ICONS.edit}
              label={t("calendar.edit")}
              onClick={() => openEditor({ occurrence })}
              data-autofocus
            />
            <IconButton
              icon={ICONS.delete}
              label={t("calendar.delete")}
              onClick={() => {
                close();
                void actions.remove(occurrence);
              }}
            />
          </>
        )}
        {occurrence.readOnly && calendar?.isLocal && !calendar.isBirthdays && (
          // An invitation kept on this device: answered from its mail, but it can go as a whole.
          <IconButton
            icon={ICONS.delete}
            label={t("calendar.delete")}
            onClick={() => {
              close();
              void actions.remove({ ...occurrence, recurrence: null });
            }}
          />
        )}
        <IconButton icon={ICONS.close} label={t("common.close")} onClick={close} />
      </div>
      <div className="flex flex-col gap-3 px-5 pb-5">
        <div className="flex gap-3">
          <span className="mt-1.5 size-3.5 shrink-0 rounded-[5px]" style={{ background: color }} aria-hidden />
          <div className="min-w-0">
            <h2 className="selectable text-[18px] leading-snug font-bold break-words">{title}</h2>
            <p className="text-[13px] text-muted">{formatWhen(occurrence)}</p>
          </div>
        </div>
        {birthday && (
          <div className="flex flex-wrap items-center gap-x-3 gap-y-2 rounded-2xl bg-accent-tint/40 px-3 py-2.5">
            <BirthdayMark occurrence={occurrence} className="size-5 text-accent-ink" />
            <span className="min-w-0 flex-1 text-[14px] font-semibold">
              {birthday.age === null
                ? birthday.name
                : birthday.kind === "birth"
                  ? `${birthday.name} · ${t("calendar.birthdays.turns", { count: birthday.age })}`
                  : `${birthday.name} · ${t("calendar.birthdays.years", { count: birthday.age })}`}
            </span>
            <Button
              size="sm"
              variant="ghost"
              icon={ICONS.contact}
              data-autofocus
              onClick={() => {
                close();
                showContact(birthday.contactId);
              }}
            >
              {t("calendar.birthdays.openContact")}
            </Button>
          </div>
        )}
        {prm && (
          <div className="flex flex-wrap items-center gap-x-3 gap-y-2 rounded-2xl bg-accent-tint/40 px-3 py-2.5">
            <Icon
              icon={prm.kind === "activity" ? ICONS.people : ICONS.notifications}
              className="size-5 text-accent-ink"
            />
            <span className="min-w-0 flex-1 text-[14px] font-semibold">{t(`calendar.prm.${prm.kind}`)}</span>
            {prm.contactId && (
              <Button
                size="sm"
                variant="ghost"
                icon={ICONS.contact}
                data-autofocus
                onClick={() => {
                  close();
                  showContact(prm.contactId!);
                }}
              >
                {t("calendar.prm.openContact")}
              </Button>
            )}
          </div>
        )}
        {occurrence.recurrence && !birthday && (
          <Detail icon={ICONS.repeat}>
            {describeRecurrence(occurrence.recurrence, t)}
            {!occurrence.recurrenceEditable && <span className="block text-muted">{t("calendar.repeat.complex")}</span>}
          </Detail>
        )}
        {zone && (
          <Detail icon={ICONS.time}>
            <span className="text-muted">{t("calendar.timeZone", { zone })}</span>
          </Detail>
        )}
        {occurrence.location && (
          <Detail icon={ICONS.location}>
            <span className="selectable break-words">
              <LinkedText text={occurrence.location} />
            </span>
          </Detail>
        )}
        {occurrence.description && (
          <Detail icon={ICONS.description}>
            <p className="selectable max-h-48 overflow-y-auto break-words whitespace-pre-wrap">
              <LinkedText text={occurrence.description} />
            </p>
          </Detail>
        )}
        {(occurrence.participants?.length ?? 0) > 0 && (
          <Detail icon={ICONS.people}>
            <ul aria-label={t("calendar.participants")} className="flex flex-col gap-1.5">
              {occurrence.participants!.slice(0, SHOWN_PARTICIPANTS).map((person, index) => (
                <li key={`${person.email}-${index}`} className="flex min-w-0 items-center gap-2">
                  <Avatar address={{ name: person.name, email: person.email || person.name }} size="sm" />
                  <span className="min-w-0 truncate">{person.name}</span>
                  <span className="shrink-0 text-[12px] text-muted">
                    {person.organizer ? t("calendar.organizer") : t(`calendar.answer.${person.status}`)}
                  </span>
                </li>
              ))}
              {occurrence.participants!.length > SHOWN_PARTICIPANTS && (
                <li className="text-[12px] text-muted">
                  {t("calendar.moreParticipants", { count: occurrence.participants!.length - SHOWN_PARTICIPANTS })}
                </li>
              )}
            </ul>
          </Detail>
        )}
        {calendar && (
          <Detail icon={ICONS.calendar}>
            {calendar.name}
            {calendar.sharedBy && (
              <span className="text-muted"> · {t("sharing.sharedBy", { name: calendar.sharedBy.name })}</span>
            )}
            {birthday ? (
              <span className="text-muted"> · {t("calendar.birthdays.fromContacts")}</span>
            ) : (
              occurrence.readOnly && <span className="text-muted"> · {t("calendar.readOnly")}</span>
            )}
          </Detail>
        )}
      </div>
    </Popover>
  );
}

/** A title for a new event right where it was clicked; "More options" opens the full editor. */
export function QuickCreate() {
  const { t } = useT();
  const quick = useCalendarUi((s) => s.quick);
  const close = useCalendarUi((s) => s.closeQuick);
  const openEditor = useCalendarUi((s) => s.openEditor);
  const { data: calendars = [] } = useCalendars();
  const actions = useEventActions();
  const [title, setTitle] = useState("");
  const [busy, setBusy] = useState(false);
  if (!quick) return null;
  const target = calendars.find((c) => c.isDefault && c.mayWrite) ?? calendars.find((c) => c.mayWrite);

  const save = async () => {
    if (!target) return;
    setBusy(true);
    const saved = await actions.create({
      calendarId: target.id,
      title: title.trim(),
      description: "",
      location: "",
      allDay: quick.allDay,
      start: quick.start,
      end: quick.end,
      timeZone: quick.allDay ? null : deviceTimeZone(),
      recurrence: null,
    });
    setBusy(false);
    if (saved) {
      setTitle("");
      close();
    }
  };

  return (
    <Popover
      key={`${quick.start}-${quick.end}`}
      anchor={quick.anchor}
      label={t("calendar.newEvent")}
      onClose={() => {
        setTitle("");
        close();
      }}
    >
      <form
        className="flex flex-col gap-3 p-5"
        onSubmit={(event) => {
          event.preventDefault();
          void save();
        }}
      >
        <TextInput
          value={title}
          onChange={(event) => setTitle(event.target.value)}
          placeholder={t("calendar.titlePlaceholder")}
          aria-label={t("calendar.eventTitle")}
          maxLength={500}
        />
        <p className="flex items-center gap-2 text-[13px] text-muted">
          <Icon icon={ICONS.time} className="shrink-0" />
          {formatWhen(quick)}
        </p>
        {target ? (
          <p className="flex items-center gap-2 text-[13px] text-muted">
            <span className="size-3 rounded-[4px]" style={{ background: target.color ?? undefined }} aria-hidden />
            {target.name}
          </p>
        ) : (
          <p className="text-[13px] text-danger-ink">{t("calendar.noWritableCalendar")}</p>
        )}
        <div className="flex justify-end gap-2">
          <Button
            variant="ghost"
            size="sm"
            onClick={() => {
              setTitle("");
              close();
            }}
          >
            {t("common.cancel")}
          </Button>
          <Button
            variant="ghost"
            size="sm"
            onClick={() => {
              openEditor({
                occurrence: null,
                draft: { start: quick.start, end: quick.end, allDay: quick.allDay, title },
              });
              setTitle("");
            }}
          >
            {t("calendar.moreOptions")}
          </Button>
          <Button type="submit" variant="primary" size="sm" busy={busy} disabled={!target}>
            {t("common.save")}
          </Button>
        </div>
      </form>
    </Popover>
  );
}
