import clsx from "clsx";
import { Button, Icon, IconButton, ICONS, Menu, Spinner } from "@uwusuite/design";
import { useId, useState } from "react";
import { NyuThinking } from "@/components/nyu/NyuThinking";
import { armedActivation } from "@/components/ui/armed";
import { useT } from "@/i18n";
import type { DetectedEvent } from "@/lib/dates";
import { keepFocus } from "@/lib/focus";
import { reminderPresets } from "@/lib/snooze";
import { toast } from "@/state/toasts";
import { EstimateTip } from "../assist/estimate";
import { Popover } from "../calendar/Popover";
import type { Anchor } from "../calendar/state";
import { useDismissedDates } from "./dismissed";
import { swappedDay, whenLabel } from "./format";
import { isUpcoming, type MailEvents } from "./useMailEvents";

/** Where an appointment came from, when it wasn't simply the mail's text. */
function SourceBadge({ event }: { event: DetectedEvent }) {
  const { t } = useT();
  if (event.source === "text" && !event.refined) return null;
  const ai = event.source === "ai" || event.refined;
  const Glyph = ai ? ICONS.ai : ICONS.image;
  return (
    <span className="inline-flex shrink-0 items-center gap-1 rounded-full bg-accent-tint px-2 py-0.5 align-middle text-[11.5px] font-semibold text-accent-ink">
      <Icon icon={Glyph} size="xs" />
      {ai ? t("dates.fromAssistant") : t("dates.fromPicture")}
    </span>
  );
}

/** What makes a find doubtful, said plainly: another reading of the day, or a weekday that doesn't fit. */
function Doubts({ event, locale }: { event: DetectedEvent; locale: string }) {
  const { t } = useT();
  const swapped = event.ambiguous ? swappedDay(event, locale) : null;
  if (!swapped && !event.weekdayMismatch) return null;
  return (
    <span className="flex items-start gap-1 text-[12px] text-warning-ink">
      <Icon icon={ICONS.warning} size="xs" className="mt-0.5 shrink-0" />
      <span>
        {swapped ? t("dates.ambiguous", { other: swapped }) : null}
        {swapped && event.weekdayMismatch ? " " : null}
        {event.weekdayMismatch ? t("dates.weekdayMismatch") : null}
      </span>
    </span>
  );
}

function titleOf(event: DetectedEvent, untitled: string): string {
  return event.title || untitled;
}

/** "Fri, 20 Oct", or "Due Fri, 20 Oct" for a deadline. */
function When({ event, locale }: { event: DetectedEvent; locale: string }) {
  const { t } = useT();
  const when = whenLabel(event, locale);
  return <span className="font-bold">{event.deadline ? t("dates.deadline", { when }) : when}</span>;
}

/**
 * "Remind me" for a deadline: puts the conversation away until a day before at 8 (or the latest
 * time still ahead), the arrow offers the other times.
 */
function RemindButton({ event, onRemind }: { event: DetectedEvent; onRemind: (at: Date) => void }) {
  const { t, i18n } = useT();
  const presets = reminderPresets(event.start, event.allDay, new Date());
  const first = presets.find((choice) => choice.preset === "dayBefore") ?? presets[presets.length - 1];
  if (!first) return null;
  const format = (date: Date) =>
    date.toLocaleString(i18n.language, {
      weekday: "short",
      day: "numeric",
      month: "short",
      hour: "2-digit",
      minute: "2-digit",
    });
  return (
    <span className="inline-flex items-center gap-0.5">
      <Button
        size="sm"
        variant="secondary"
        icon={ICONS.reminder}
        title={t("dates.remindHint", { time: format(first.at) })}
        onClick={() => onRemind(first.at)}
      >
        {t("dates.remind")}
      </Button>
      {presets.length > 1 && (
        <Menu
          align="end"
          items={presets.map((choice) => ({
            label: `${t(`dates.remindAt.${choice.preset}`)} · ${format(choice.at)}`,
            icon: ICONS.time,
            onSelect: () => onRemind(choice.at),
          }))}
          trigger={({ toggle, ...aria }) => (
            <IconButton icon={ICONS.expand} size="sm" label={t("dates.remindChoose")} onClick={toggle} {...aria} />
          )}
        />
      )}
    </span>
  );
}

/** The bar goes away with its button: the focus moves on to the mail it was over. */
function putAway(messageId: string) {
  const mail = document.activeElement?.closest("article");
  const giveBack = keepFocus(() => mail);
  useDismissedDates.getState().dismiss(messageId);
  giveBack();
}

interface EventsBarProps {
  messageId: string;
  /** The mail's mailbox, whose assistant reads it. */
  accountId: string;
  found: MailEvents;
  onAdd: (event: DetectedEvent) => void;
  /** Puts the mail away until `at`, for a deadline. */
  onRemind: (at: Date) => void;
}

/**
 * Above the mail: "📅 6.–9. Okt. · Pixel Days — In Kalender". Several appointments fold into
 * "3 Termine erkannt". Put away per mail. The assistant only reads the mail on a click here, unless
 * the person switched that on for every mail.
 */
export function EventsBar({ messageId, accountId, found, onAdd, onRemind }: EventsBarProps) {
  const { t, i18n } = useT();
  const dismissed = useDismissedDates((s) => s.ids.includes(messageId));
  const [expanded, setExpanded] = useState(false);
  const listId = useId();
  const events = found.events.filter((event) => isUpcoming(event));
  const estimate = {
    accountId,
    method: "Assist/extractEvents" as const,
    args: { emailId: messageId, includeImages: found.includeImages },
  };
  if (dismissed) return null;
  if (events.length === 0) {
    // Asked for by a click: what the assistant is doing, or that it found nothing.
    if (!found.asked || !found.canRefine) return null;
    return <SearchStatus messageId={messageId} found={found} estimate={estimate} />;
  }
  const locale = i18n.language;
  const untitled = t("calendar.untitled");
  const single = events.length === 1 ? events[0]! : null;

  const dismiss = () => {
    putAway(messageId);
    toast(t("dates.dismissed"), "info", undefined, {
      action: { label: t("dates.undoDismiss"), run: () => useDismissedDates.getState().restore(messageId) },
    });
  };

  const refine = found.canRefine && !found.refined && (
    <EstimateTip request={estimate} hint={t("dates.refineHint")}>
      <Button
        size="sm"
        variant="ghost"
        icon={ICONS.ai}
        busy={found.refining}
        busyIndicator={<NyuThinking size="sm" fallback={<Spinner />} />}
        onClick={found.refine}
      >
        {found.refineFailed ? t("dates.refineAgain") : t("dates.refine")}
      </Button>
    </EstimateTip>
  );

  return (
    <section
      aria-label={t("dates.barLabel")}
      className="flex flex-col gap-2 rounded-2xl border border-hairline bg-canvas px-4 py-2.5 text-[13px]"
    >
      <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
        <Icon icon={single?.deadline ? ICONS.reminder : ICONS.addEvent} className="shrink-0 text-accent" />
        {single ? (
          <p className="flex min-w-[min(100%,14rem)] flex-1 flex-col gap-0.5">
            <span className="flex flex-wrap items-center gap-x-1.5 gap-y-1">
              <When event={single} locale={locale} />
              <span aria-hidden className="text-muted">
                ·
              </span>
              <span className="min-w-0 break-words">{titleOf(single, untitled)}</span>
              <SourceBadge event={single} />
            </span>
            <Doubts event={single} locale={locale} />
          </p>
        ) : (
          <button
            type="button"
            aria-expanded={expanded}
            aria-controls={listId}
            onClick={() => setExpanded(!expanded)}
            className="flex min-w-[min(100%,12rem)] flex-1 items-center gap-1.5 rounded-lg text-left font-bold hover:text-accent-ink focus-visible:shadow-focus focus-visible:outline-none"
          >
            {events.every((event) => event.deadline)
              ? t("dates.deadlinesFound", { count: events.length })
              : t("dates.found", { count: events.length })}
            <Icon icon={ICONS.expand} size="xs" className={clsx("transition-transform", expanded && "rotate-180")} />
          </button>
        )}
        <span className="ml-auto flex flex-wrap items-center justify-end gap-1.5">
          {refine}
          {found.refineFailed && (
            <span role="status" className="text-[12px] text-muted">
              {t("dates.refineFailed")}
            </span>
          )}
          {single?.deadline && <RemindButton event={single} onRemind={onRemind} />}
          {single && found.calendars && (
            <Button size="sm" variant={single.deadline ? "ghost" : "secondary"} onClick={() => onAdd(single)}>
              {t("dates.add")}
            </Button>
          )}
          <IconButton
            icon={ICONS.close}
            size="sm"
            label={t("dates.dismiss")}
            title={t("dates.dismiss")}
            onClick={dismiss}
          />
        </span>
      </div>
      {!single && expanded && (
        <ul id={listId} className="flex animate-fade flex-col divide-y divide-hairline border-t border-hairline">
          {events.map((event) => (
            <li
              key={`${event.source}:${event.key}:${event.from}`}
              className="flex flex-wrap items-center gap-x-3 gap-y-1.5 py-2"
            >
              <span className="flex min-w-[min(100%,14rem)] flex-1 flex-col gap-0.5">
                <span className="flex flex-wrap items-center gap-x-1.5 gap-y-1">
                  <When event={event} locale={locale} />
                  <span aria-hidden className="text-muted">
                    ·
                  </span>
                  <span className="min-w-0 break-words">{titleOf(event, untitled)}</span>
                  <SourceBadge event={event} />
                </span>
                <Doubts event={event} locale={locale} />
              </span>
              {event.deadline && (
                <span className="ml-auto">
                  <RemindButton event={event} onRemind={onRemind} />
                </span>
              )}
              {found.calendars && (
                <Button
                  size="sm"
                  variant={event.deadline ? "ghost" : "secondary"}
                  className={event.deadline ? undefined : "ml-auto"}
                  aria-label={t("dates.addNamed", { title: titleOf(event, untitled), when: whenLabel(event, locale) })}
                  onClick={() => onAdd(event)}
                >
                  {t("dates.add")}
                </Button>
              )}
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

/** The bar while the assistant looks for appointments nobody found by rules, and its answer. */
function SearchStatus({
  messageId,
  found,
  estimate,
}: {
  messageId: string;
  found: MailEvents;
  estimate: Parameters<typeof EstimateTip>[0]["request"];
}) {
  const { t } = useT();
  return (
    <section
      aria-label={t("dates.barLabel")}
      className="flex flex-wrap items-center gap-x-3 gap-y-2 rounded-2xl border border-hairline bg-canvas px-4 py-2.5 text-[13px]"
    >
      <Icon icon={ICONS.findEvent} className="shrink-0 text-accent" />
      <p role="status" aria-live="polite" className="min-w-[min(100%,14rem)] flex-1 text-muted">
        {found.refining ? (
          <span className="inline-flex items-center gap-2">
            <span
              className="size-3 animate-spin rounded-full border-2 border-current border-t-transparent"
              aria-hidden
            />
            {t("dates.searching")}
          </span>
        ) : found.refineFailed ? (
          <span className="text-danger-ink">{t("dates.refineFailed")}</span>
        ) : (
          t("dates.noneFound")
        )}
      </p>
      <span className="ml-auto flex flex-wrap items-center justify-end gap-1.5">
        {found.refineFailed && !found.refining && (
          <EstimateTip request={estimate}>
            <Button size="sm" variant="ghost" icon={ICONS.ai} onClick={found.refine}>
              {t("dates.refineAgain")}
            </Button>
          </EstimateTip>
        )}
        <IconButton
          icon={ICONS.close}
          size="sm"
          label={t("dates.dismiss")}
          title={t("dates.dismiss")}
          onClick={() => putAway(messageId)}
        />
      </span>
    </section>
  );
}

interface DatePopoverProps {
  event: DetectedEvent;
  anchor: Anchor;
  onAdd: (event: DetectedEvent) => void;
  onClose: () => void;
}

/** What a date underlined in the mail was read as, and the way into the calendar. */
export function DatePopover({ event, anchor, onAdd, onClose }: DatePopoverProps) {
  const { t, i18n } = useT();
  const locale = i18n.language;
  const title = titleOf(event, t("calendar.untitled"));
  // The Enter that opened this on a date must not also add it, and then save it in the editor
  // (webmail security-audit W-40).
  const [shownAt] = useState(() => performance.now());
  return (
    <Popover anchor={anchor} label={t("dates.popoverLabel", { title })} onClose={onClose}>
      <div className="relative flex flex-col gap-3 p-5">
        <div className="flex items-start gap-3 pr-8">
          <Icon icon={ICONS.addEvent} size="lg" className="mt-0.5 shrink-0 text-accent" />
          <div className="flex min-w-0 flex-1 flex-col gap-1">
            <p className="text-[12px] font-bold tracking-wide text-muted uppercase">{t("dates.popoverHeading")}</p>
            <p className="text-[15px] font-bold break-words">
              {title} <SourceBadge event={event} />
            </p>
            <p className="text-[13.5px]">{whenLabel(event, locale)}</p>
            {event.location && (
              <p className="flex items-start gap-1.5 text-[13px] text-muted">
                <Icon icon={ICONS.location} size="xs" className="mt-0.5 shrink-0" />
                <span className="min-w-0 break-words">{event.location}</span>
              </p>
            )}
            <Doubts event={event} locale={locale} />
            {!isUpcoming(event) && <p className="text-[12.5px] text-muted">{t("dates.over")}</p>}
          </div>
        </div>
        <Button
          variant="primary"
          icon={ICONS.addEvent}
          data-autofocus
          {...armedActivation(shownAt, () => onAdd(event))}
        >
          {t("dates.addLong")}
        </Button>
        {/* After the main button, so that one takes the focus first. */}
        <IconButton
          icon={ICONS.close}
          size="sm"
          label={t("common.close")}
          onClick={onClose}
          className="absolute top-3 right-3"
        />
      </div>
    </Popover>
  );
}
