import { Icon, ICONS } from "@uwusuite/design";
import type { ContactEntry, ContactRecord } from "@/backend/types";
import { useT } from "@/i18n";
import { todayKey } from "@/lib/calendarDates";
import { Collapsed, EntryList, EntryRow, PrmSection } from "./PrmParts";
import { debtSums, formatDayKey, formatMoney, nextOccurrence } from "./prm";
import { useContactEntries, usePrmActions } from "./usePrmData";

type Of<K extends ContactEntry["kind"]> = Extract<ContactEntry, { kind: K }>;
const ofKind = <K extends ContactEntry["kind"]>(entries: ContactEntry[], kind: K) =>
  entries.filter((entry): entry is Of<K> => entry.kind === kind);
const GIFT_GROUPS = ["idea", "given", "received"] as const;

/** What lies ahead: reminders, tasks, gifts and debts. */
export function PlanTab({ contact }: { contact: ContactRecord }) {
  const { t, i18n } = useT();
  const { data: entries = [] } = useContactEntries(contact.id);
  const { saveEntry } = usePrmActions();
  const today = todayKey();
  const locale = i18n.language;
  const day = (date: string | null) => (date ? formatDayKey(date, locale) : undefined);

  // Upcoming first (soonest on top), then the ones that have passed, the latest of those first.
  const reminders = ofKind(entries, "reminder")
    .map((entry) => ({ entry, next: nextOccurrence(entry, today) }))
    .sort((a, b) => {
      const pastA = !a.next || a.next < today;
      const pastB = !b.next || b.next < today;
      if (pastA !== pastB) return pastA ? 1 : -1;
      return pastA ? (b.next ?? "").localeCompare(a.next ?? "") : a.next!.localeCompare(b.next!);
    });
  const tasks = ofKind(entries, "task").sort((a, b) => (a.date ?? "9999").localeCompare(b.date ?? "9999"));
  const gifts = ofKind(entries, "gift");
  const debts = ofKind(entries, "debt").sort((a, b) => (b.date ?? b.createdAt).localeCompare(a.date ?? a.createdAt));
  const sums = debtSums(debts);

  const taskRow = (entry: Of<"task">) => (
    <EntryRow
      key={entry.id}
      entry={entry}
      contactId={contact.id}
      title={<span className={entry.done ? "text-muted line-through" : undefined}>{entry.title}</span>}
      meta={day(entry.date)}
      before={
        <span className="flex size-11 shrink-0 items-center justify-center">
          <input
            type="checkbox"
            checked={entry.done}
            aria-label={t("prm.taskDone", { title: entry.title })}
            className="size-5 accent-pink"
            onChange={() => void saveEntry(entry, { ...entry, done: !entry.done })}
          />
        </span>
      }
    />
  );
  const debtRow = (entry: Of<"debt">) => (
    <EntryRow
      key={entry.id}
      entry={entry}
      contactId={contact.id}
      title={entry.title || t(`prm.debt.${entry.direction}`)}
      meta={[t(`prm.debt.${entry.direction}`), day(entry.date)].filter(Boolean).join(" · ")}
      side={formatMoney(entry.amount, locale)}
    />
  );

  return (
    <div className="flex flex-col gap-6">
      <PrmSection title={t("prm.section.reminders")} contact={contact} kind="reminder">
        <EntryList empty={t("prm.none")}>
          {reminders.map(({ entry, next }) => (
            <EntryRow
              key={entry.id}
              entry={entry}
              contactId={contact.id}
              title={entry.title}
              meta={
                <span className="flex items-center gap-1">
                  {entry.repeat && <Icon icon={ICONS.repeat} size="sm" label={t("prm.repeats")} />}
                  {[day(next), entry.time].filter(Boolean).join(" · ")}
                </span>
              }
              side={next && next < today ? t("prm.past") : undefined}
            />
          ))}
        </EntryList>
      </PrmSection>

      <PrmSection title={t("prm.section.tasks")} contact={contact} kind="task">
        <EntryList empty={t("prm.none")}>{tasks.filter((entry) => !entry.done).map(taskRow)}</EntryList>
        {tasks.some((entry) => entry.done) && (
          <Collapsed label={t("prm.doneCount", { count: tasks.filter((entry) => entry.done).length })}>
            <EntryList>{tasks.filter((entry) => entry.done).map(taskRow)}</EntryList>
          </Collapsed>
        )}
      </PrmSection>

      <PrmSection title={t("prm.section.gifts")} contact={contact} kind="gift">
        {gifts.length === 0 && <EntryList empty={t("prm.none")}>{[]}</EntryList>}
        {GIFT_GROUPS.map((direction) => {
          const group = gifts.filter((entry) => entry.direction === direction);
          if (group.length === 0) return null;
          return (
            <div key={direction} className="flex flex-col gap-0.5">
              <h3 className="px-3 pt-1 text-badge font-bold tracking-wide text-muted uppercase">
                {t(`prm.gift.${direction}`)}
              </h3>
              <EntryList>
                {group.map((entry) => (
                  <EntryRow
                    key={entry.id}
                    entry={entry}
                    contactId={contact.id}
                    title={entry.title}
                    meta={[entry.occasion, day(entry.date)].filter(Boolean).join(" · ") || undefined}
                    side={entry.price ? formatMoney(entry.price, locale) : undefined}
                  />
                ))}
              </EntryList>
            </div>
          );
        })}
      </PrmSection>

      <PrmSection title={t("prm.section.debts")} contact={contact} kind="debt">
        {sums.length > 0 && (
          <p className="px-3 pb-1 text-body font-semibold">
            {sums.map((sum) => t(`prm.debtSum.${sum.direction}`, { amount: formatMoney(sum, locale) })).join(" · ")}
          </p>
        )}
        <EntryList empty={t("prm.none")}>{debts.filter((entry) => !entry.settled).map(debtRow)}</EntryList>
        {debts.some((entry) => entry.settled) && (
          <Collapsed label={t("prm.settledCount", { count: debts.filter((entry) => entry.settled).length })}>
            <EntryList>{debts.filter((entry) => entry.settled).map(debtRow)}</EntryList>
          </Collapsed>
        )}
      </PrmSection>
    </div>
  );
}
