import { Button, Icon, ICONS, Select, Tag, TextInput } from "@uwusuite/design";
import { useId, useState } from "react";
import type { ContactRecord } from "@/backend/types";
import { useT } from "@/i18n";
import { todayKey } from "@/lib/calendarDates";
import { ContactAvatar } from "./ContactAvatar";
import { writeTo } from "./ContactDetail";
import { daysOverdue, formatDayKey, relativeDay, STAY_IN_TOUCH } from "./prm";
import { usePrmActions } from "./usePrmData";

const SOURCE_ICONS = {
  mail: ICONS.mail,
  event: ICONS.calendar,
  activity: ICONS.people,
  channel: ICONS.comment,
} as const;

/** Picture, names, tags, the last contact and how often to get in touch. */
export function PrmHeader({ contact }: { contact: ContactRecord }) {
  const { t, i18n } = useT();
  const prm = contact.prm!;
  const today = todayKey();
  const names = [contact.profile?.nicknames.join(", "), contact.profile?.pronouns].filter(Boolean).join(" · ");
  const subtitle = [contact.title, contact.organization !== contact.displayName ? contact.organization : ""]
    .filter(Boolean)
    .join(" · ");
  const firstEmail = contact.emails[0]?.address;
  const last = prm.lastContact;

  return (
    <div className="flex flex-col items-center gap-3 pt-2 pb-5 text-center">
      <ContactAvatar contact={contact} size="lg" />
      <div className="min-w-0">
        <h1 className="selectable text-title leading-tight font-extrabold break-words">
          {contact.displayName || t("contacts.nameless")}
        </h1>
        {names && <p className="selectable text-body text-muted">{names}</p>}
        {subtitle && <p className="selectable text-meta text-muted">{subtitle}</p>}
      </div>
      {prm.tags.length > 0 && (
        <ul className="flex flex-wrap justify-center gap-1.5" aria-label={t("prm.tags")}>
          {prm.tags.map((tag) => (
            <li key={tag}>
              <Tag tone="pink">#{tag}</Tag>
            </li>
          ))}
        </ul>
      )}
      <p className="flex items-center gap-1.5 text-meta text-muted">
        {last ? (
          <>
            <Icon icon={SOURCE_ICONS[last.source]} size="sm" />
            {t("prm.lastContact", {
              when: relativeDay(last.date, today, i18n.language),
              source: t(`prm.source.${last.source}`),
            })}
          </>
        ) : (
          t("prm.noContact")
        )}
      </p>
      <StayInTouch contact={contact} today={today} locale={i18n.language} />
      {firstEmail && (
        <Button variant="primary" size="sm" icon={ICONS.mail} onClick={() => writeTo(contact, firstEmail)}>
          {t("contacts.writeMail")}
        </Button>
      )}
    </div>
  );
}

/** The stay-in-touch select, a field for own days, and when the next hello is due. */
function StayInTouch({ contact, today, locale }: { contact: ContactRecord; today: string; locale: string }) {
  const { t } = useT();
  const id = useId();
  const { setPrivate } = usePrmActions();
  const days = contact.prm!.stayInTouchDays;
  const due = contact.prm!.stayInTouchDue;
  const preset =
    days === null ? "off" : STAY_IN_TOUCH.includes(days as (typeof STAY_IN_TOUCH)[number]) ? String(days) : "custom";
  const [custom, setCustom] = useState(preset === "custom");
  const [draft, setDraft] = useState(days?.toString() ?? "");
  const choice = custom ? "custom" : preset;
  const overdue = due ? daysOverdue(due, today) : null;

  const commit = () => {
    const value = Number(draft);
    if (Number.isInteger(value) && value >= 1 && value <= 730 && value !== days)
      void setPrivate(contact, { stayInTouchDays: value });
  };

  return (
    <div className="flex flex-col items-center gap-1">
      <div className="flex flex-wrap items-center justify-center gap-2">
        <label htmlFor={id} className="text-meta font-semibold">
          {t("prm.stayInTouch")}
        </label>
        <Select
          id={id}
          value={choice}
          className="h-11 w-auto"
          onChange={(event) => {
            const value = event.target.value;
            setCustom(value === "custom");
            if (value === "custom") return;
            void setPrivate(contact, { stayInTouchDays: value === "off" ? null : Number(value) });
          }}
        >
          <option value="off">{t("prm.every.off")}</option>
          {STAY_IN_TOUCH.map((value) => (
            <option key={value} value={value}>
              {t(`prm.every.d${value}`)}
            </option>
          ))}
          <option value="custom">{t("prm.every.custom")}</option>
        </Select>
        {choice === "custom" && (
          <TextInput
            type="number"
            inputMode="numeric"
            min={1}
            max={730}
            value={draft}
            aria-label={t("prm.customDays")}
            className="w-24"
            onChange={(event) => setDraft(event.target.value)}
            onBlur={commit}
            onKeyDown={(event) => event.key === "Enter" && commit()}
          />
        )}
      </div>
      {due && overdue !== null && (
        <p className={overdue >= 0 ? "text-meta font-semibold text-danger" : "text-meta text-muted"}>
          {overdue >= 0 ? t("prm.dueSince", { count: overdue }) : t("prm.dueOn", { date: formatDayKey(due, locale) })}
        </p>
      )}
    </div>
  );
}
