import { Button, Icon, ICONS } from "@uwusuite/design";
import type { ContactEntry, ContactMail, ContactRecord } from "@/backend/types";
import { useT } from "@/i18n";
import { todayKey } from "@/lib/calendarDates";
import { useUi } from "@/state/ui";
import { EntryList, EntryRow } from "./PrmParts";
import { formatDayKey } from "./prm";
import { openEntry } from "./state";
import { useContactEntries, useContactMails } from "./usePrmData";

type Happening = Extract<ContactEntry, { kind: "activity" | "lifeEvent" }>;
type Item = { day: string; mail: ContactMail; entry?: undefined } | { day: string; entry: Happening; mail?: undefined };

function openMail(mail: ContactMail) {
  if (!mail.localId) return;
  useUi.getState().setSection("mail");
  useUi.getState().selectThread(`m:${mail.localId}`);
}

/** One timeline, newest first: mails, activities and life events, by month. */
export function HistoryTab({ contact }: { contact: ContactRecord }) {
  const { t, i18n } = useT();
  const { data: entries = [] } = useContactEntries(contact.id);
  const mails = useContactMails(contact.id);
  const loaded = mails.data?.pages.flatMap((page) => page.mails) ?? [];
  const mailItems: Item[] = loaded.map((mail) => ({ day: todayKey(new Date(mail.receivedAt)), mail }));
  // While older mail may come, entries older than the last loaded mail wait for it, so the order holds.
  const oldest = mails.hasNextPage ? mailItems.at(-1)?.day : undefined;
  const entryItems: Item[] = entries
    .filter((entry): entry is Happening => (entry.kind === "activity" || entry.kind === "lifeEvent") && !!entry.date)
    .filter((entry) => !oldest || entry.date! >= oldest)
    .map((entry) => ({ day: entry.date!, entry }));
  const items = [...mailItems, ...entryItems].sort((a, b) => b.day.localeCompare(a.day));
  const months = new Map<string, Item[]>();
  for (const item of items) months.set(item.day.slice(0, 7), [...(months.get(item.day.slice(0, 7)) ?? []), item]);
  const monthName = (month: string) =>
    new Date(`${month}-01T00:00:00Z`).toLocaleDateString(i18n.language, {
      month: "long",
      year: "numeric",
      timeZone: "UTC",
    });

  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-wrap gap-2">
        <Button
          size="sm"
          variant="secondary"
          icon={ICONS.add}
          onClick={() => openEntry({ kind: "activity", contactId: contact.id })}
        >
          {t("prm.kind.activity")}
        </Button>
        <Button
          size="sm"
          variant="secondary"
          icon={ICONS.add}
          onClick={() => openEntry({ kind: "lifeEvent", contactId: contact.id })}
        >
          {t("prm.kind.lifeEvent")}
        </Button>
      </div>
      {mails.isPending && <p className="px-3 text-meta text-muted">{t("prm.loading")}</p>}
      {!mails.isPending && items.length === 0 && <p className="px-3 text-meta text-muted">{t("prm.noHistory")}</p>}
      {[...months].map(([month, monthItems]) => (
        <section key={month} className="flex flex-col gap-1" aria-label={monthName(month)}>
          <h3 className="px-3 text-badge font-bold tracking-wide text-muted uppercase">{monthName(month)}</h3>
          <EntryList>
            {monthItems.map((item) =>
              item.mail ? (
                <li key={`m-${item.mail.id}`} className="rounded-2xl hover:bg-canvas">
                  <button
                    type="button"
                    onClick={() => openMail(item.mail)}
                    className="flex min-h-11 w-full min-w-0 items-start gap-3 rounded-2xl px-3 py-2 text-left"
                  >
                    <Icon
                      icon={ICONS.mail}
                      size="md"
                      className="mt-0.5 shrink-0 text-muted"
                      label={t("prm.source.mail")}
                    />
                    <span className="flex min-w-0 flex-1 flex-col">
                      <span className="truncate text-body font-semibold">
                        {item.mail.subject || t("prm.noSubject")}
                      </span>
                      <span className="truncate text-meta text-muted">
                        {[item.mail.fromName || item.mail.fromEmail, item.mail.preview].filter(Boolean).join(" – ")}
                      </span>
                    </span>
                    <span className="shrink-0 text-meta text-muted">
                      {formatDayKey(item.day, i18n.language, false)}
                    </span>
                  </button>
                </li>
              ) : (
                <EntryRow
                  key={item.entry.id}
                  entry={item.entry}
                  contactId={contact.id}
                  title={
                    <span className="flex items-start gap-3">
                      <Icon
                        icon={item.entry.kind === "activity" ? ICONS.people : ICONS.celebration}
                        size="md"
                        className="mt-0.5 shrink-0 text-muted"
                        label={t(`prm.kind.${item.entry.kind}`)}
                      />
                      <span className="min-w-0">
                        {item.entry.title}
                        {item.entry.text && (
                          <span className="line-clamp-2 block text-meta text-muted">{item.entry.text}</span>
                        )}
                      </span>
                    </span>
                  }
                  side={formatDayKey(item.day, i18n.language, false)}
                />
              ),
            )}
          </EntryList>
        </section>
      ))}
      {mails.hasNextPage && (
        <Button
          size="sm"
          variant="ghost"
          busy={mails.isFetchingNextPage}
          onClick={() => void mails.fetchNextPage()}
          className="self-center"
        >
          {t("prm.loadMore")}
        </Button>
      )}
    </div>
  );
}
