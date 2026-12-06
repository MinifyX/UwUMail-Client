import { Icon, IconButton, ICONS, Menu, Pill } from "@uwusuite/design";
import { useMemo } from "react";
import { useT } from "@/i18n";
import { todayKey } from "@/lib/calendarDates";
import { allTags, overdueContacts } from "./prm";
import { useContactsUi } from "./state";
import { useContacts } from "./useContactsData";

/** The chips under the contact search: starred, due for a hello, the archive, the tags. */
export function PrmFilters() {
  const { t } = useT();
  const { data: contacts = [] } = useContacts();
  const { tags, onlyFavorites, favoritesFirst, archive, view } = useContactsUi();
  const known = useMemo(() => allTags(contacts), [contacts]);
  const overdue = useMemo(() => overdueContacts(contacts, todayKey()).length, [contacts]);
  const set = useContactsUi.setState;
  const toggleTag = (tag: string) =>
    set({ tags: tags.includes(tag) ? tags.filter((other) => other !== tag) : [...tags, tag] });

  return (
    <div
      className="-mx-4 flex [scrollbar-width:none] items-center gap-1.5 overflow-x-auto px-4 pb-0.5"
      role="group"
      aria-label={t("prm.filters")}
    >
      <Pill active={onlyFavorites} onClick={() => set({ onlyFavorites: !onlyFavorites })} className="shrink-0">
        <Icon icon={ICONS.favorite} size="xs" />
        {t("prm.onlyFavorites")}
      </Pill>
      <Pill
        active={view === "overdue"}
        count={overdue || undefined}
        onClick={() => set({ view: view === "overdue" ? "all" : "overdue" })}
        className="shrink-0"
      >
        {t("prm.overdue")}
      </Pill>
      <Pill active={archive} onClick={() => set({ archive: !archive, view: "all" })} className="shrink-0">
        <Icon icon={ICONS.archive} size="xs" />
        {t("prm.archive")}
      </Pill>
      {[...new Set([...known, ...tags])].map((tag) => (
        <Pill key={tag} active={tags.includes(tag)} onClick={() => toggleTag(tag)} className="shrink-0">
          #{tag}
        </Pill>
      ))}
      <Menu
        align="end"
        className="ml-auto shrink-0"
        trigger={({ toggle, open: _open, ...aria }) => (
          <IconButton icon={ICONS.sort} size="sm" label={t("prm.sort")} onClick={toggle} {...aria} />
        )}
        items={[
          { heading: t("prm.sort") },
          {
            label: favoritesFirst ? `✓ ${t("prm.favoritesFirst")}` : t("prm.favoritesFirst"),
            icon: ICONS.favorite,
            onSelect: () => set({ favoritesFirst: !favoritesFirst }),
          },
        ]}
      />
    </div>
  );
}
