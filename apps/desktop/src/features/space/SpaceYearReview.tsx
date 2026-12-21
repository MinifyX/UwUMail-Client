import { Button, EmptyState, Icon, ICONS, Pill, Spinner, Tag } from "@uwusuite/design";
import clsx from "clsx";
import { useState, type ReactNode } from "react";
import { backend } from "@/backend/backend";
import type { JournalEntry, YearReview } from "@/backend/types";
import { ArmedButton } from "@/components/ui/ArmedButton";
import { NyuScene } from "@/components/nyu/scenes";
import { useT } from "@/i18n";
import { showContact } from "../contacts/state";
import { useContacts } from "../contacts/useContactsData";
import { PaneHeader } from "./SpaceView";
import { reviewYears, yearsLabel } from "./space";
import { startYearReview, useJournal, useSpaceActions, useSpaceUi } from "./useSpace";

const HEADING = "pb-1 text-meta font-bold tracking-wide text-muted uppercase";

/**
 * "Rückblick": years to look back on and a start, or one review the AI wrote (from the journal's
 * entries with `review`), with the earlier ones beside it.
 */
export function YearReviewPane({
  accountId,
  title,
  leading,
}: {
  accountId: string;
  title: string;
  leading?: ReactNode;
}) {
  const { t, i18n } = useT();
  const open = useSpaceUi((s) => s.yearReview);
  const { data: journal = [], isSuccess } = useJournal(accountId);
  const reviews = journal.filter((entry) => entry.review);
  const entry = open.id ? reviews.find((e) => e.id === open.id) : undefined;
  const startNew = () => useSpaceUi.getState().openYearReview({ id: null });
  return (
    <>
      <PaneHeader title={title} leading={leading}>
        {open.id && (
          <Button variant="secondary" size="sm" onClick={startNew}>
            <Icon icon={ICONS.add} size="sm" />
            {t("space.yearReview.new")}
          </Button>
        )}
      </PaneHeader>
      <div className="flex min-h-0 flex-1 max-md:flex-col">
        <div className="min-w-0 flex-1 overflow-y-auto p-4">
          {entry?.review ? (
            <ReviewView key={entry.id} accountId={accountId} entry={entry} review={entry.review} />
          ) : open.id && isSuccess ? (
            // Deleted meanwhile, or not there yet.
            <div className="grid h-full place-items-center">
              <EmptyState art={<NyuScene name="inbox" />} title={t("space.yearReview.gone")} />
            </div>
          ) : (
            !open.id && <StartReview key={(open.years ?? []).join(",")} accountId={accountId} preset={open.years} />
          )}
        </div>
        {reviews.length > 0 && (
          <nav
            aria-label={t("space.yearReview.earlier")}
            className="overflow-y-auto border-hairline max-md:max-h-48 max-md:border-t md:w-[260px] md:border-l"
          >
            <ul className="flex flex-col p-2">
              {reviews.map((e) => (
                <li key={e.id}>
                  <button
                    type="button"
                    aria-current={e.id === open.id ? "page" : undefined}
                    onClick={() => useSpaceUi.getState().openYearReview({ id: e.id })}
                    className={clsx(
                      "flex w-full flex-col rounded-xl px-2.5 py-1.5 text-left",
                      e.id === open.id ? "bg-accent-tint text-accent-ink" : "hover:bg-hairline",
                    )}
                  >
                    <span className="text-[13px] font-semibold">
                      {t("space.yearReview.title", { years: yearsLabel(e.review!.years) })}
                    </span>
                    <span className="truncate text-[12px] text-muted">
                      {e.review!.pending
                        ? t("space.yearReview.pendingShort")
                        : e.review!.error
                          ? t("space.yearReview.failedShort")
                          : new Date(e.createdAt).toLocaleDateString(i18n.language, { dateStyle: "medium" })}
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

/** The years to look back on (this one by default, or the one December's offer named) and the start. */
function StartReview({ accountId, preset }: { accountId: string; preset?: number[] }) {
  const { t } = useT();
  const years = reviewYears();
  const [chosen, setChosen] = useState<number[]>(() => {
    const picked = (preset ?? []).filter((year) => years.includes(year));
    return picked.length > 0 ? picked : [years[0]!];
  });
  const [busy, setBusy] = useState(false);
  const toggle = (year: number) =>
    setChosen((now) => (now.includes(year) ? now.filter((y) => y !== year) : [...now, year]));
  const start = async () => {
    setBusy(true);
    await startYearReview(accountId, chosen);
    setBusy(false);
  };
  return (
    <div className="mx-auto flex max-w-2xl flex-col gap-4 py-2">
      <div className="flex flex-col gap-1">
        <h2 className="text-[18px] font-extrabold text-balance">{t("space.yearReview.startTitle")}</h2>
        <p className="text-[14px] text-muted">{t("space.yearReview.startBody")}</p>
      </div>
      <fieldset className="flex flex-col gap-2">
        <legend className={HEADING}>{t("space.yearReview.years")}</legend>
        <div className="flex flex-wrap gap-2">
          {years.map((year) => (
            <Pill key={year} active={chosen.includes(year)} onClick={() => toggle(year)}>
              {year}
            </Pill>
          ))}
        </div>
      </fieldset>
      <p className="text-[12.5px] text-muted">{t("space.yearReview.privacy")}</p>
      <div>
        <Button variant="primary" busy={busy} disabled={chosen.length === 0} onClick={() => void start()}>
          <Icon icon={ICONS.ai} size="sm" />
          {t("space.yearReview.start.button")}
        </Button>
      </div>
    </div>
  );
}

/** One review: being written, failed (with "Try again"), or to read. */
function ReviewView({ accountId, entry, review }: { accountId: string; entry: JournalEntry; review: YearReview }) {
  const { t, i18n } = useT();
  const actions = useSpaceActions(accountId);
  const [busy, setBusy] = useState(false);
  const remove = () => {
    void actions.deleteJournal(entry.id);
    useSpaceUi.getState().openYearReview({ id: null });
  };
  const deleteButton = (
    <ArmedButton variant="ghost" onClick={remove}>
      <Icon icon={ICONS.delete} size="sm" />
      {t("space.delete")}
    </ArmedButton>
  );
  // A new review of the same years; the failed one goes once the new one is under way.
  const retry = async () => {
    setBusy(true);
    const id = await startYearReview(accountId, review.years);
    setBusy(false);
    if (id) void actions.deleteJournal(entry.id);
  };
  const heading = (
    <div className="flex flex-col gap-0.5">
      <h2 className="text-[20px] font-extrabold text-balance">
        {t("space.yearReview.title", { years: yearsLabel(review.years) })}
      </h2>
      <p className="text-[12.5px] text-muted">
        {new Date(entry.createdAt).toLocaleDateString(i18n.language, { dateStyle: "long" })}
      </p>
    </div>
  );
  if (review.pending)
    return (
      <div className="mx-auto flex max-w-2xl flex-col gap-4 py-2">
        {heading}
        <p role="status" className="flex items-center gap-2 text-[14px] text-accent-ink">
          <Spinner />
          {t("space.yearReview.pending")}
        </p>
        <p className="text-[13px] text-muted">{t("space.yearReview.pendingHint")}</p>
      </div>
    );
  if (review.error)
    return (
      <div className="mx-auto flex max-w-2xl flex-col gap-4 py-2">
        {heading}
        <p role="alert" className="text-[14px]">
          {t(
            ["nothingFound", "overQuota", "unavailable"].includes(review.error)
              ? `space.yearReview.error.${review.error}`
              : "space.yearReview.error.failed",
          )}
        </p>
        <div className="flex flex-wrap gap-2">
          <Button variant="primary" busy={busy} onClick={() => void retry()}>
            <Icon icon={ICONS.refresh} size="sm" />
            {t("space.yearReview.retry")}
          </Button>
          {deleteButton}
        </div>
      </div>
    );
  return (
    <article className="mx-auto flex max-w-2xl flex-col gap-5 py-2">
      {heading}
      {review.summary && <p className="text-[15px] leading-relaxed whitespace-pre-wrap">{review.summary}</p>}
      {review.counts.length > 0 && (
        <section aria-labelledby="uwu-year-done">
          <h3 id="uwu-year-done" className={HEADING}>
            {t("space.yearReview.counts")}
          </h3>
          <ul className="flex flex-col gap-1">
            {[...review.counts]
              .sort((a, b) => a.year - b.year)
              .map((count) => (
                <li key={count.year} className="text-[14px]">
                  <span className="font-semibold tabular-nums">{count.year}</span>
                  {": "}
                  {[
                    t("space.yearReview.done", { count: count.done }),
                    t("space.yearReview.notes", { count: count.notes }),
                    t("space.yearReview.entries", { count: count.entries }),
                  ].join(" · ")}
                </li>
              ))}
          </ul>
        </section>
      )}
      {review.themes.length > 0 && (
        <section aria-labelledby="uwu-year-themes">
          <h3 id="uwu-year-themes" className={HEADING}>
            {t("space.yearReview.themes")}
          </h3>
          <ul className="flex flex-wrap gap-1.5">
            {review.themes.map((theme, i) => (
              <li key={i}>
                <Tag tone="pink">{theme}</Tag>
              </li>
            ))}
          </ul>
        </section>
      )}
      {review.people.length > 0 && <People accountId={accountId} people={review.people} />}
      {review.highlights.length > 0 && (
        <section aria-labelledby="uwu-year-highlights">
          <h3 id="uwu-year-highlights" className={HEADING}>
            {t("space.yearReview.highlights")}
          </h3>
          <ul className="flex flex-col gap-1.5">
            {review.highlights.map((highlight, index) => (
              <li key={index} className="flex items-start gap-2 text-[14px]">
                <Icon icon={ICONS.favorite} size="sm" className="mt-0.5 shrink-0 text-accent-ink" />
                <span>{highlight}</span>
              </li>
            ))}
          </ul>
        </section>
      )}
      {review.comparison && (
        <section aria-labelledby="uwu-year-comparison">
          <h3 id="uwu-year-comparison" className={HEADING}>
            {t("space.yearReview.comparison")}
          </h3>
          <p className="text-[14px] leading-relaxed">{review.comparison}</p>
        </section>
      )}
      <div className="border-t border-hairline pt-3">{deleteButton}</div>
    </article>
  );
}

/** The people the review names; one that is a contact of this mailbox opens it. */
function People({ accountId, people }: { accountId: string; people: string[] }) {
  const { t } = useT();
  const { data: contacts = [] } = useContacts();
  const prefix = backend().prmContactPrefix(accountId);
  const chip =
    "inline-flex min-h-7 items-center gap-1 rounded-full bg-accent-tint px-2.5 py-1 text-[12px] font-semibold";
  return (
    <section aria-labelledby="uwu-year-people">
      <h3 id="uwu-year-people" className={HEADING}>
        {t("space.yearReview.people")}
      </h3>
      <ul className="flex flex-wrap gap-1.5">
        {people.map((name, i) => {
          const named = contacts.filter((c) => c.displayName.trim().toLowerCase() === name.trim().toLowerCase());
          const contact = named.find((c) => c.id.startsWith(prefix));
          return (
            // AI output may repeat a name, so key by position.
            <li key={i}>
              {contact ? (
                <button
                  type="button"
                  className={clsx(chip, "text-accent-ink hover:underline")}
                  title={t("space.yearReview.openContact", { name })}
                  onClick={() => showContact(contact.id)}
                >
                  <Icon icon={ICONS.contact} size="sm" />
                  {name}
                </button>
              ) : (
                <span className={clsx(chip, "text-ink")}>{name}</span>
              )}
            </li>
          );
        })}
      </ul>
    </section>
  );
}
