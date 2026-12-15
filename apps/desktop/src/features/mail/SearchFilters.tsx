import { Button, Icon, ICONS, Menu, Pill, TextInput } from "@uwusuite/design";
import { useState, type FormEvent } from "react";
import { Dialog } from "@/components/ui/Dialog";
import { i18n, useT } from "@/i18n";
import type { Address } from "@/backend/types";
import {
  parseSearch,
  partTerm,
  searchParts,
  withPart,
  withoutPart,
  type SearchPart,
  type SearchQuery,
} from "@/lib/searchQuery";
import { useUi } from "@/state/ui";

/**
 * What the "Filter" pill lists, in its order. Unread, flagged and attachments are the list's own
 * pills beside it; typed as `is:unread` they still show as a pill of the search.
 */
const FILTERS = ["from", "to", "subject", "word", "after", "before"] as const;
type Asked = (typeof FILTERS)[number];

/** `YYYY-MM-DD` of the local day `days` before today. */
function daysAgo(days: number): string {
  const day = new Date();
  day.setDate(day.getDate() - days);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${day.getFullYear()}-${pad(day.getMonth() + 1)}-${pad(day.getDate())}`;
}

function dayLabel(day: string): string {
  const [y, m, d] = day.split("-").map(Number) as [number, number, number];
  return new Date(y, m - 1, d).toLocaleDateString(i18n.language, { day: "numeric", month: "numeric", year: "numeric" });
}

function usePartLabel() {
  const { t } = useT();
  return (part: SearchPart) =>
    "value" in part
      ? t(`searchFilters.part.${part.kind}`, { value: part.value })
      : "day" in part
        ? t(`searchFilters.part.${part.kind}`, { value: dayLabel(part.day) })
        : t(`searchFilters.part.${part.kind}`);
}

/**
 * The search to click together, as the "Bausteine" of UwUNotes: a "Filter" pill that asks for an
 * operator's value and adds it. The text stays the truth: typing `from:leni` still works.
 */
export function SearchFilterButton({ senders }: { senders: Address[] }) {
  const { t } = useT();
  const search = useUi((s) => s.search);
  const setSearch = useUi((s) => s.setSearch);
  const [asked, setAsked] = useState<Asked | null>(null);
  return (
    <>
      <Menu
        items={FILTERS.map((filter) => ({
          label: t(`searchFilters.menu.${filter}`),
          onSelect: () => setAsked(filter),
        }))}
        trigger={(menu) => (
          <Pill
            onClick={menu.toggle}
            aria-haspopup={menu["aria-haspopup"]}
            aria-expanded={menu["aria-expanded"]}
            aria-controls={menu["aria-controls"]}
          >
            <Icon icon={ICONS.add} size="sm" />
            {t("searchFilters.add")}
          </Pill>
        )}
      />
      {asked && (
        <FilterQuestion
          filter={asked}
          senders={senders}
          onClose={() => setAsked(null)}
          onAnswer={(part) => {
            setSearch(withPart(search, part));
            setAsked(null);
          }}
        />
      )}
    </>
  );
}

/** The search in one sentence, as uwumail-core's `SearchQuery::describe`: "Ungelesene Mails von „Leni“, mit Anhang". */
export function describeSearch(query: SearchQuery, t: ReturnType<typeof useT>["t"]): string {
  const quoted = (values: string[]) =>
    values.map((value) => t("searchFilters.sentence.quote", { value })).join(t("searchFilters.sentence.and"));
  const adjectives = [
    ...(query.unread ? [t("searchFilters.sentence.unread")] : []),
    ...(query.flagged ? [t("searchFilters.sentence.flagged")] : []),
  ];
  const head = [adjectives.join(", "), t("searchFilters.sentence.mails")].filter(Boolean).join(" ");
  const clauses = [
    ...(query.from.length ? [t("searchFilters.sentence.from", { value: quoted(query.from) })] : []),
    ...(query.to.length ? [t("searchFilters.sentence.to", { value: quoted(query.to) })] : []),
    ...(query.hasAttachment ? [t("searchFilters.sentence.attachment")] : []),
    ...(query.subject.length ? [t("searchFilters.sentence.subject", { value: quoted(query.subject) })] : []),
    ...(query.words.length ? [t("searchFilters.sentence.word", { value: quoted(query.words) })] : []),
    ...(query.after ? [t("searchFilters.sentence.after", { value: dayLabel(query.after) })] : []),
    ...(query.before ? [t("searchFilters.sentence.before", { value: dayLabel(query.before) })] : []),
  ];
  const sentence = [head, clauses.join(", ")].filter(Boolean).join(" ");
  return sentence.charAt(0).toUpperCase() + sentence.slice(1);
}

/** The filters in the search, one pill each: a click takes it out. Nothing without a search. */
export function SearchChips() {
  const { t } = useT();
  const search = useUi((s) => s.search);
  const setSearch = useUi((s) => s.setSearch);
  const label = usePartLabel();
  const query = parseSearch(search);
  const parts = searchParts(query);
  if (parts.length === 0) return null;
  return (
    <div className="flex flex-col gap-1">
      <div className="uwu-scroller -mx-1 gap-2 px-1" role="toolbar" aria-label={t("searchFilters.title")}>
        {parts.map((part, index) => (
          <Pill
            key={`${index}-${partTerm(part)}`}
            active
            aria-label={t("searchFilters.remove", { filter: label(part) })}
            onClick={() => setSearch(withoutPart(search, index))}
          >
            {label(part)}
            <Icon icon={ICONS.close} size="sm" />
          </Pill>
        ))}
      </div>
      <p className="text-xs text-muted" aria-live="polite">
        {describeSearch(query, t)}
      </p>
    </div>
  );
}

/** Asks for a filter's value: text with the list's senders to pick from, or a day. */
function FilterQuestion({
  filter,
  senders,
  onClose,
  onAnswer,
}: {
  filter: Asked;
  senders: Address[];
  onClose: () => void;
  onAnswer: (part: SearchPart) => void;
}) {
  const { t } = useT();
  const [value, setValue] = useState("");
  const isDay = filter === "after" || filter === "before";
  const answer = (text: string) => {
    const trimmed = text.trim();
    if (!trimmed) return;
    onAnswer(isDay ? { kind: filter, day: trimmed } : { kind: filter, value: trimmed });
  };
  const submit = (event: FormEvent) => {
    event.preventDefault();
    answer(value);
  };
  const quick: [string, string][] =
    filter === "after"
      ? [
          [t("searchFilters.quick.today"), daysAgo(0)],
          [t("searchFilters.quick.week"), daysAgo(6)],
          [t("searchFilters.quick.month"), daysAgo(29)],
          [t("searchFilters.quick.year"), `${new Date().getFullYear()}-01-01`],
        ]
      : filter === "before"
        ? [
            [t("searchFilters.quick.olderWeek"), daysAgo(7)],
            [t("searchFilters.quick.olderMonth"), daysAgo(30)],
            [t("searchFilters.quick.olderYear"), daysAgo(365)],
          ]
        : [];
  const people = filter === "from" || filter === "to";
  const unique = [...new Map(senders.map((a) => [a.email.toLowerCase(), a])).values()].slice(0, 50);

  return (
    <Dialog open onClose={onClose} width="sm" title={t(`searchFilters.ask.${filter}`)}>
      <form onSubmit={submit} className="flex flex-col gap-4 px-6 pb-6">
        <TextInput
          autoFocus
          type={isDay ? "date" : "text"}
          value={value}
          onChange={(event) => setValue(event.target.value)}
          placeholder={t(`searchFilters.placeholder.${filter}`)}
          aria-label={t(`searchFilters.ask.${filter}`)}
          list={people ? "uwu-search-people" : undefined}
        />
        {people && (
          <datalist id="uwu-search-people">
            {unique.map((a) => (
              <option key={a.email} value={a.email}>
                {a.name}
              </option>
            ))}
          </datalist>
        )}
        {quick.length > 0 && (
          <div className="flex flex-wrap gap-2">
            {quick.map(([text, day]) => (
              <Pill key={text} type="button" onClick={() => answer(day)}>
                {text}
              </Pill>
            ))}
          </div>
        )}
        <div className="flex justify-end gap-2">
          <Button type="button" variant="ghost" onClick={onClose}>
            {t("common.cancel")}
          </Button>
          <Button type="submit" variant="primary" disabled={!value.trim()}>
            {t("searchFilters.apply")}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}
