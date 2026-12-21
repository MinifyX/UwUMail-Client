import { Icon, IconButton, ICONS } from "@uwusuite/design";
import type { ContactEntry, ContactRecord } from "@/backend/types";
import { useT } from "@/i18n";
import { ContactInSpace } from "../space/SpaceLinks";
import { ContactInfo } from "./ContactDetail";
import { EntryList, EntryRow, PrmSection } from "./PrmParts";
import { formatDayKey } from "./prm";
import { useContactsUi } from "./state";
import { useContacts } from "./useContactsData";
import { useContactEntries } from "./usePrmData";

type Of<K extends ContactEntry["kind"]> = Extract<ContactEntry, { kind: K }>;
const ofKind = <K extends ContactEntry["kind"]>(entries: ContactEntry[], kind: K) =>
  entries.filter((entry): entry is Of<K> => entry.kind === kind);

/** Who the person is: people and pets around them, how you met, work, food, how to reach them, notes. */
export function OverviewTab({ contact }: { contact: ContactRecord }) {
  const { t, i18n } = useT();
  const { data: entries = [] } = useContactEntries(contact.id);
  const { data: contacts = [] } = useContacts();
  const nameOf = (id: string | null) => contacts.find((other) => other.id === id)?.displayName ?? null;
  const prm = contact.prm!;
  const howMet = prm.howMet;
  const introducer = howMet?.introducedBy ? nameOf(howMet.introducedBy) : howMet?.introducedByName;
  const work = [contact.organization, contact.profile?.department, contact.title].filter(Boolean);
  const notes = ofKind(entries, "note").sort(
    (a, b) => Number(b.pinned) - Number(a.pinned) || b.createdAt.localeCompare(a.createdAt),
  );
  const hasReach =
    contact.emails.length +
      contact.phones.length +
      (contact.profile?.socialProfiles.length ?? 0) +
      (contact.profile?.websites.length ?? 0) >
      0 ||
    contact.birthday ||
    contact.anniversary ||
    contact.note;

  return (
    <div className="flex flex-col gap-6">
      <ContactInSpace contact={contact} />
      <PrmSection title={t("prm.section.relationships")} contact={contact} kind="relationship">
        <EntryList empty={t("prm.none")}>
          {ofKind(entries, "relationship").map((entry) => {
            const linked = nameOf(entry.relatedContactId);
            const relation =
              entry.relation === "other" && entry.label ? entry.label : t(`prm.relation.${entry.relation}`);
            return (
              <EntryRow
                key={entry.id}
                entry={entry}
                contactId={contact.id}
                title={linked ?? entry.name ?? t("contacts.nameless")}
                meta={relation}
                before={
                  linked && (
                    <IconButton
                      icon={ICONS.contact}
                      label={t("prm.openContact", { name: linked })}
                      className="ml-1"
                      onClick={() => useContactsUi.getState().select(entry.relatedContactId)}
                    />
                  )
                }
              />
            );
          })}
        </EntryList>
      </PrmSection>

      <PrmSection title={t("prm.section.pets")} contact={contact} kind="pet">
        <EntryList empty={t("prm.none")}>
          {ofKind(entries, "pet").map((entry) => (
            <EntryRow
              key={entry.id}
              entry={entry}
              contactId={contact.id}
              title={entry.name}
              meta={[t(`prm.species.${entry.species}`), entry.date && formatDayKey(entry.date, i18n.language)]
                .filter(Boolean)
                .join(" · ")}
            />
          ))}
        </EntryList>
      </PrmSection>

      {howMet && (howMet.date || howMet.context || introducer) && (
        <PrmSection title={t("prm.section.howMet")}>
          <p className="selectable px-3 text-body whitespace-pre-wrap">
            {[howMet.date && formatDayKey(howMet.date, i18n.language), howMet.context].filter(Boolean).join(" · ")}
            {introducer && (
              <span className="block text-meta text-muted">{t("prm.introducedBy", { name: introducer })}</span>
            )}
          </p>
        </PrmSection>
      )}

      {work.length > 0 && (
        <PrmSection title={t("prm.section.work")}>
          <p className="selectable px-3 text-body">{work.join(" · ")}</p>
        </PrmSection>
      )}

      {prm.food && (
        <PrmSection title={t("prm.section.food")}>
          <p className="selectable px-3 text-body whitespace-pre-wrap">{prm.food}</p>
        </PrmSection>
      )}

      {hasReach && (
        <PrmSection title={t("prm.section.contactInfo")}>
          <ContactInfo contact={contact} only="reach" />
        </PrmSection>
      )}

      {contact.addresses.length > 0 && (
        <PrmSection title={t("prm.section.addresses")}>
          <ContactInfo contact={contact} only="places" />
        </PrmSection>
      )}

      <PrmSection title={t("prm.section.notes")} contact={contact} kind="note">
        <EntryList empty={t("prm.none")}>
          {notes.map((entry) => (
            <EntryRow
              key={entry.id}
              entry={entry}
              contactId={contact.id}
              title={
                <>
                  {entry.title && <span className="block font-semibold">{entry.title}</span>}
                  <span className="line-clamp-4 whitespace-pre-wrap">{entry.text}</span>
                </>
              }
              meta={formatDayKey(entry.createdAt, i18n.language)}
              side={entry.pinned ? <Icon icon={ICONS.pin} size="sm" label={t("prm.pinned")} /> : undefined}
            />
          ))}
        </EntryList>
      </PrmSection>
    </div>
  );
}
