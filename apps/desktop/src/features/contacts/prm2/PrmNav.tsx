import { Icon, ICONS, type IconProps } from "@uwusuite/design";
import clsx from "clsx";
import { useMemo } from "react";
import { useT } from "@/i18n";
import { todayKey } from "@/lib/calendarDates";
import { modKey } from "@/lib/platform";
import { overdueContacts } from "../prm";
import { useContactsUi, type ContactsPage } from "../state";
import { useContacts } from "../useContactsData";
import { ChannelGlyph } from "./parts";
import { customChannels, useChannels, useHandles, usePrm2Api } from "./usePrm2";

export const PRM_SEARCH_ID = "uwu-prm-contact-search";

/** "Kontakte suchen", always at the top with PRM on; typing shows the matching contacts at once. */
export function ContactSearch({ className, large = false }: { className?: string; large?: boolean }) {
  const { t } = useT();
  const search = useContactsUi((s) => s.search);
  const setSearch = useContactsUi((s) => s.setSearch);
  return (
    <div className={clsx("relative", className)} role="search">
      <Icon icon={ICONS.search} className="pointer-events-none absolute top-1/2 left-4 -translate-y-1/2 text-muted" />
      <input
        id={PRM_SEARCH_ID}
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
        aria-keyshortcuts={large ? undefined : "Control+K Meta+K"}
        className={clsx(
          "w-full rounded-full border border-hairline bg-surface pr-14 pl-11 placeholder:text-muted focus:border-accent focus:shadow-focus focus:outline-none",
          large ? "h-12 text-body" : "h-10 text-[13.5px]",
        )}
      />
      {!large && !search && (
        <kbd className="pointer-events-none absolute top-1/2 right-3 -translate-y-1/2 rounded-md border border-hairline px-1.5 text-meta text-muted">
          {modKey === "⌘" ? "⌘K" : "Ctrl K"}
        </kbd>
      )}
    </div>
  );
}

function NavRow({
  icon,
  glyph,
  label,
  count,
  current,
  accentCount = false,
  onClick,
}: {
  icon?: IconProps["icon"];
  glyph?: React.ReactNode;
  label: string;
  count?: number;
  current: boolean;
  accentCount?: boolean;
  onClick: () => void;
}) {
  return (
    <li>
      <button
        type="button"
        aria-current={current ? "page" : undefined}
        onClick={onClick}
        className={clsx(
          "flex h-9 w-full items-center gap-3 rounded-xl px-3 text-left text-[13.5px]",
          current ? "bg-accent-tint font-semibold text-accent-ink" : "hover:bg-accent-tint/50",
        )}
      >
        {glyph ?? (icon && <Icon icon={icon} size="md" className="shrink-0 opacity-80" />)}
        <span className="min-w-0 flex-1 truncate">{label}</span>
        {count !== undefined && count > 0 && (
          <span
            className={clsx(
              "shrink-0 text-[12px] tabular-nums",
              accentCount ? "rounded-full bg-accent px-1.5 font-bold text-on-accent" : "text-muted",
            )}
          >
            {count}
          </span>
        )}
      </button>
    </li>
  );
}

/** The PRM pages in the contacts' sidebar: Heute, the list's views, the channels, the settings. */
export function PrmNav({ onNavigate }: { onNavigate?: () => void }) {
  const { t } = useT();
  const api = usePrm2Api();
  const { data: contacts = [] } = useContacts();
  const { data: channels = [] } = useChannels(api);
  const { data: unassigned = [] } = useHandles(api, { unassigned: true });
  const { page, view, onlyFavorites, archive, bookId } = useContactsUi();
  const overdue = useMemo(() => overdueContacts(contacts, todayKey()).length, [contacts]);
  const go = (next: ContactsPage, patch: Partial<ReturnType<typeof useContactsUi.getState>> = {}) => {
    useContactsUi.setState({ page: next, selectedId: null, ...patch });
    onNavigate?.();
  };
  const list = page === "all" && !bookId;
  const plain = { view: "all" as const, onlyFavorites: false, archive: false, bookId: null };
  return (
    <nav aria-label={t("prm2.nav.label")} className="flex flex-col gap-3">
      <ul className="flex flex-col gap-0.5">
        <NavRow
          icon={ICONS.lightTheme}
          label={t("prm2.nav.today")}
          count={overdue}
          accentCount
          current={page === "today"}
          onClick={() => go("today")}
        />
        <NavRow
          icon={ICONS.people}
          label={t("contacts.all")}
          count={contacts.filter((c) => !c.prm?.archived).length}
          current={list && view === "all" && !onlyFavorites && !archive}
          onClick={() => go("all", plain)}
        />
        <NavRow
          icon={ICONS.favorite}
          label={t("prm.onlyFavorites")}
          count={contacts.filter((c) => c.prm?.favorite).length}
          current={list && onlyFavorites}
          onClick={() => go("all", { ...plain, onlyFavorites: true })}
        />
        <NavRow
          icon={ICONS.notifications}
          label={t("prm2.today.checkIn")}
          count={overdue}
          current={list && view === "overdue"}
          onClick={() => go("all", { ...plain, view: "overdue" })}
        />
        <NavRow
          icon={ICONS.archive}
          label={t("prm.archive")}
          current={list && archive}
          onClick={() => go("all", { ...plain, archive: true })}
        />
      </ul>
      <div className="flex flex-col gap-0.5">
        <h2 className="px-3 pb-0.5 text-[12px] font-bold tracking-wide text-muted uppercase">
          {t("prm2.nav.channels")}
        </h2>
        <ul className="flex flex-col gap-0.5">
          {customChannels(channels).map((channel) => (
            <NavRow
              key={channel.id}
              glyph={<ChannelGlyph channel={channel} size="sm" className="-ml-1 size-6" />}
              label={channel.name}
              current={false}
              onClick={() => go("channels")}
            />
          ))}
          <NavRow
            icon={ICONS.link}
            label={t("prm2.nav.assign")}
            count={unassigned.length}
            accentCount
            current={page === "channels"}
            onClick={() => go("channels")}
          />
          <NavRow
            icon={ICONS.options}
            label={t("prm2.nav.settings")}
            current={page === "settings"}
            onClick={() => go("settings")}
          />
        </ul>
      </div>
    </nav>
  );
}
