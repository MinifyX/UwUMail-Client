import clsx from "clsx";
import { Button, EmptyState, Icon, IconButton, ICONS } from "@uwusuite/design";
import { Fragment, useMemo, type ReactNode } from "react";
import type { ContactRecord } from "@/backend/types";
import { NyuScene } from "@/components/nyu/scenes";
import { isAndroid, useIsPhone } from "@/lib/device";
import { useT } from "@/i18n";
import { ageOn, nextTime, parseDay } from "@/lib/birthdays";
import { todayKey } from "@/lib/calendarDates";
import { ContactAvatar } from "./ContactAvatar";
import { letterOf, matchesSearch, sortContacts, subtitleOf } from "./format";
import { daysOverdue, overdueContacts } from "./prm";
import { PrmFilters } from "./PrmFilters";
import { openEntry, startNewContact, useContactsUi } from "./state";
import { useContacts } from "./useContactsData";
import { usePrmOn } from "./prm2/usePrm2";

export const CONTACT_SEARCH_ID = "uwu-contact-search";

/** The contacts of the address book on screen that match the search and the filters, in the list's order. */
export function useVisibleContacts(): { contacts: ContactRecord[]; loading: boolean; failed: boolean } {
  const query = useContacts();
  const bookId = useContactsUi((s) => s.bookId);
  const search = useContactsUi((s) => s.search);
  const tags = useContactsUi((s) => s.tags);
  const onlyFavorites = useContactsUi((s) => s.onlyFavorites);
  const favoritesFirst = useContactsUi((s) => s.favoritesFirst);
  const archive = useContactsUi((s) => s.archive);
  const view = useContactsUi((s) => s.view);
  const contacts = useMemo(() => {
    const today = todayKey();
    const shown = (query.data ?? []).filter(
      (contact) =>
        (!bookId || contact.addressBookId === bookId) &&
        matchesSearch(contact, search) &&
        (contact.prm?.archived ?? false) === (archive && view === "all") &&
        (!onlyFavorites || contact.prm?.favorite) &&
        tags.every((tag) => contact.prm?.tags.includes(tag)),
    );
    if (view === "overdue") return overdueContacts(shown, today);
    const sorted = sortContacts(shown);
    return favoritesFirst
      ? [...sorted.filter(isFavorite), ...sorted.filter((contact) => !isFavorite(contact))]
      : sorted;
  }, [query.data, bookId, search, tags, onlyFavorites, favoritesFirst, archive, view]);
  return { contacts, loading: query.isPending, failed: query.isError && !query.data };
}

const isFavorite = (contact: ContactRecord) => contact.prm?.favorite === true;

/** Search and the contacts by letter; a click opens one. */
export function ContactList({
  className,
  header,
  hideSearch = false,
}: {
  className?: string;
  header?: ReactNode;
  /** With PRM the search sits at the top of the sidebar (or the phone's screen) instead. */
  hideSearch?: boolean;
}) {
  const { t } = useT();
  const phone = useIsPhone();
  const today = todayKey();
  const search = useContactsUi((s) => s.search);
  const setSearch = useContactsUi((s) => s.setSearch);
  const selectedId = useContactsUi((s) => s.selectedId);
  const select = useContactsUi((s) => s.select);
  const { contacts, loading, failed } = useVisibleContacts();
  const query = useContacts();
  const prm = usePrmOn() === true;
  const view = useContactsUi((s) => s.view);
  const favoritesFirst = useContactsUi((s) => s.favoritesFirst);
  const filtered = useContactsUi((s) => s.tags.length > 0 || s.onlyFavorites || s.archive || s.view !== "all");
  // Letters only where the list is in the order of names.
  const lettered = !search && view === "all";

  return (
    // Phones: the Screen's background (canvas on iOS, M3 surface on Android), so no seam under its head.
    <section
      className={clsx("flex min-h-0 flex-col", !phone && "bg-surface", className)}
      aria-label={t("contacts.title")}
    >
      <div className="flex flex-col gap-3 px-4 pt-3 pb-3">
        {header}
        <div className={clsx("relative", hideSearch && "hidden")}>
          <Icon
            icon={ICONS.search}
            className="pointer-events-none absolute top-1/2 left-3.5 -translate-y-1/2 text-muted"
          />
          <input
            id={CONTACT_SEARCH_ID}
            type="search"
            value={search}
            onChange={(event) => setSearch(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === "Escape") {
                setSearch("");
                event.currentTarget.blur();
              }
            }}
            placeholder={t("contacts.search")}
            aria-label={t("contacts.search")}
            className="h-10 w-full rounded-full border border-transparent bg-canvas pr-10 pl-10 text-[13.5px] placeholder:text-muted focus:border-accent focus:bg-surface focus:shadow-focus focus:outline-none"
          />
          {search && (
            <IconButton
              icon={ICONS.close}
              size="sm"
              label={t("list.clearSearch")}
              onClick={() => setSearch("")}
              className="absolute top-1/2 right-1 -translate-y-1/2"
            />
          )}
        </div>
        {prm && <PrmFilters />}
      </div>

      <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain px-2 pb-3">
        {failed ? (
          <div className="flex flex-col items-center gap-3 p-8 text-center">
            <p className="text-[14px] text-muted">{t("contacts.loadFailed")}</p>
            <Button size="sm" onClick={() => void query.refetch()}>
              {t("common.retry")}
            </Button>
          </div>
        ) : loading ? (
          <p className="p-6 text-center text-[13px] text-muted" aria-live="polite">
            {t("contacts.loading")}
          </p>
        ) : contacts.length === 0 ? (
          view === "overdue" && !search ? (
            <EmptyState compact art={<NyuScene name="done" />} title={t("prm.noneOverdue")} />
          ) : search || filtered ? (
            <EmptyState compact art={<NyuScene name="search" />} title={t("contacts.noMatches")} />
          ) : (
            <EmptyState
              compact
              art={<NyuScene name="welcome" />}
              title={t("contacts.empty.title")}
              body={t("contacts.empty.body")}
              action={
                <Button variant="primary" size="sm" onClick={() => startNewContact()}>
                  {t("contacts.newContact")}
                </Button>
              }
            />
          )
        ) : (
          <ul className="flex flex-col" aria-label={view === "overdue" ? t("prm.overdue") : t("contacts.title")}>
            {contacts.map((contact, index) => {
              const favorite = favoritesFirst && isFavorite(contact);
              const letter = favorite ? "★" : letterOf(contact);
              const before = contacts[index - 1];
              const newLetter =
                index === 0 || (favoritesFirst && isFavorite(before!) ? "★" : letterOf(before!)) !== letter;
              const overdue =
                view === "overdue" && contact.prm?.stayInTouchDue
                  ? daysOverdue(contact.prm.stayInTouchDue, today)
                  : null;
              const subtitle = subtitleOf(contact);
              const born = parseDay(contact.birthday);
              const age = born ? ageOn(born, today) : null;
              const birthdayToday = born !== null && nextTime(born, today).inDays === 0;
              return (
                <Fragment key={contact.id}>
                  {newLetter && lettered && (
                    <li
                      aria-hidden={!favorite}
                      className={clsx(
                        "sticky top-0 z-[1] px-3 pt-3 pb-1 text-[12px] font-bold text-accent-ink backdrop-blur-sm",
                        !phone ? "bg-surface/95" : isAndroid ? "bg-[var(--uwu-m3-surface)]" : "bg-canvas",
                      )}
                    >
                      {favorite ? t("prm.favorites") : letter}
                    </li>
                  )}
                  <li className="flex items-center gap-1">
                    <button
                      type="button"
                      onClick={() => select(contact.id)}
                      aria-current={selectedId === contact.id ? "true" : undefined}
                      className={clsx(
                        "flex min-w-0 flex-1 items-center gap-3 rounded-2xl px-3 py-2 text-left transition-colors",
                        selectedId === contact.id ? "bg-accent-tint" : "hover:bg-accent-tint/50",
                      )}
                    >
                      <ContactAvatar contact={contact} />
                      <span className="flex min-w-0 flex-1 flex-col">
                        <span className="truncate text-[14px] font-semibold">
                          {contact.displayName || t("contacts.nameless")}
                        </span>
                        {overdue !== null ? (
                          <span className="truncate text-[12.5px] font-semibold text-danger-ink">
                            {t("prm.dueSince", { count: overdue })}
                          </span>
                        ) : (
                          subtitle && <span className="truncate text-[12.5px] text-muted">{subtitle}</span>
                        )}
                      </span>
                      {(age !== null || birthdayToday) && (
                        <span
                          className={clsx(
                            "flex shrink-0 items-center gap-1 rounded-full px-2 py-0.5 text-[11.5px] font-semibold tabular-nums",
                            birthdayToday ? "bg-accent-tint text-accent-ink" : "bg-canvas text-muted",
                          )}
                          title={age !== null ? t("contacts.yearsOld", { count: age }) : t("contacts.isToday")}
                        >
                          {birthdayToday && <Icon icon={ICONS.birthday} size="xs" />}
                          {age !== null && <span aria-label={t("contacts.yearsOld", { count: age })}>{age}</span>}
                        </span>
                      )}
                    </button>
                    {overdue !== null && (
                      <IconButton
                        icon={ICONS.add}
                        size="sm"
                        label={t("prm.logActivityFor", { name: contact.displayName })}
                        onClick={() => openEntry({ kind: "activity", contactId: contact.id })}
                        className="shrink-0"
                      />
                    )}
                  </li>
                </Fragment>
              );
            })}
          </ul>
        )}
      </div>
      <p className="sr-only" aria-live="polite">
        {!loading && search ? t("contacts.matches", { count: contacts.length }) : ""}
      </p>
    </section>
  );
}
