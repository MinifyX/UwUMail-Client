import { useQuery } from "@tanstack/react-query";
import { Button, Icon, ICONS, type IconProps, TextInput } from "@uwusuite/design";
import { useDeferredValue, useId, useState } from "react";
import { backend } from "@/backend/backend";
import type { SpaceLink } from "@/backend/types";
import { Dialog } from "@/components/ui/Dialog";
import { useT } from "@/i18n";
import { addDays, todayKey } from "@/lib/calendarDates";
import { useUi } from "@/state/ui";
import { openLinkNow } from "@/state/links";
import { useOccurrences } from "../calendar/useCalendarData";
import { showContact } from "../contacts/state";
import { useContacts } from "../contacts/useContactsData";
import { docLink, docTitle, useUwudocsLibraries } from "../uwudocs/useUwudocs";
import { documentLinkId, serverIdOf, withLink, withoutLink } from "./space";
import { openLinkedItem, useLinkedItems, useSpaceAccounts } from "./useSpace";

const LINK_ICONS: Record<SpaceLink["type"], IconProps["icon"]> = {
  contact: ICONS.contact,
  email: ICONS.mail,
  event: ICONS.calendar,
  document: ICONS.document,
};

/** Events a link can name: the last month and the next three. */
const EVENT_DAYS = () => [addDays(todayKey(), -31), addDays(todayKey(), 92)];

/** A linked mail's subject and where it is here, from its server id; null when it isn't synced. */
function useLinkedMail(accountId: string, emailId: string | null) {
  return useQuery({
    queryKey: ["spaceLinkMail", accountId, emailId],
    enabled: !!emailId,
    staleTime: 60_000,
    queryFn: async () => {
      const found = await backend().newsEmail(accountId, emailId!);
      if (!found) return null;
      const thread = await backend().getThread(`m:${found.messageId}`, false);
      return { messageId: found.messageId, subject: thread.thread.subject };
    },
  });
}

/** What a link points at, its name and how to open it; `name` is null while (or when not) known. */
function useLinkTarget(accountId: string, link: SpaceLink) {
  const { t } = useT();
  const prefix = backend().prmContactPrefix(accountId);
  const { data: contacts = [] } = useContacts();
  // The same queries for every chip and the picker: fetched once.
  const { data: events = [] } = useOccurrences(EVENT_DAYS());
  const { data: libraries = [] } = useUwudocsLibraries();
  const mail = useLinkedMail(accountId, link.type === "email" ? link.id : null);
  switch (link.type) {
    case "contact": {
      const contact = contacts.find((c) => c.id === prefix + link.id);
      return { name: contact?.displayName ?? null, open: contact ? () => showContact(contact.id) : null };
    }
    case "email": {
      const found = mail.data;
      return {
        name: found ? found.subject || t("space.links.noSubject") : null,
        open: found
          ? () => {
              useUi.getState().setSection("mail");
              useUi.getState().selectThread(`m:${found.messageId}`);
            }
          : null,
      };
    }
    case "event": {
      const event = events.find((e) => e.eventId === prefix + link.id);
      return { name: event?.title ?? null, open: event ? () => useUi.getState().setSection("calendar") : null };
    }
    case "document": {
      // shortcut: the id has no library, so two libraries of one mailbox could share a docId; add it if that shows up.
      for (const library of libraries.filter((l) => l.accountId === accountId)) {
        const document = library.documents.find((d) => documentLinkId(d.id) === link.id);
        if (document) return { name: docTitle(document), open: () => void openLinkNow(docLink(library.url, document)) };
      }
      return { name: null, open: null };
    }
  }
}

function LinkChip({ accountId, link, onRemove }: { accountId: string; link: SpaceLink; onRemove: () => void }) {
  const { t } = useT();
  const { name, open } = useLinkTarget(accountId, link);
  const label = name ?? t(`space.links.type.${link.type}`);
  return (
    <li className="inline-flex min-h-8 items-center gap-1 rounded-full bg-hairline pr-1 pl-2.5 text-[13px]">
      <Icon icon={LINK_ICONS[link.type]} size="sm" className="shrink-0 text-muted" />
      {open ? (
        <button type="button" className="max-w-56 truncate hover:underline" onClick={open}>
          {label}
        </button>
      ) : (
        <span className="max-w-56 truncate">{label}</span>
      )}
      <button
        type="button"
        onClick={onRemove}
        aria-label={t("space.links.remove", { name: label })}
        title={t("space.links.remove", { name: label })}
        className="grid size-7 place-items-center rounded-full text-muted hover:bg-surface hover:text-ink"
      >
        <Icon icon={ICONS.close} size="sm" />
      </button>
    </li>
  );
}

/** The links of a note, entry or task, each with a ×, and "Verknüpfen" to add one. */
export function SpaceLinks({
  accountId,
  links = [],
  onChange,
}: {
  accountId: string;
  links?: SpaceLink[];
  onChange: (links: SpaceLink[]) => void;
}) {
  const { t } = useT();
  const [picking, setPicking] = useState(false);
  return (
    <div className="flex flex-wrap items-center gap-1.5">
      {links.length > 0 && (
        <ul aria-label={t("space.links.title")} className="contents">
          {links.map((link) => (
            <LinkChip
              key={`${link.type}:${link.id}`}
              accountId={accountId}
              link={link}
              onRemove={() => onChange(withoutLink(links, link))}
            />
          ))}
        </ul>
      )}
      <Button variant="ghost" size="sm" onClick={() => setPicking(true)}>
        <Icon icon={ICONS.link} size="sm" />
        {t("space.links.add")}
      </Button>
      {picking && (
        <LinkPicker
          accountId={accountId}
          onClose={() => setPicking(false)}
          onPick={(link) => {
            setPicking(false);
            onChange(withLink(links, link));
          }}
        />
      )}
    </div>
  );
}

interface Candidate {
  link: SpaceLink;
  name: string;
  detail?: string;
}

/** Search a contact, mail, event or UwUDocs document of the mailbox to link. */
function LinkPicker({
  accountId,
  onClose,
  onPick,
}: {
  accountId: string;
  onClose: () => void;
  onPick: (link: SpaceLink) => void;
}) {
  const { t, i18n } = useT();
  const [text, setText] = useState("");
  const query = useDeferredValue(text.trim().toLowerCase());
  const prefix = backend().prmContactPrefix(accountId);
  const { data: contacts = [] } = useContacts();
  const { data: events = [] } = useOccurrences(EVENT_DAYS());
  const { data: libraries = [] } = useUwudocsLibraries();
  const { data: mails = [] } = useQuery({
    queryKey: ["spaceLinkMails", accountId, query],
    enabled: query.length >= 2,
    placeholderData: (previous) => previous,
    queryFn: async () => {
      const page = await backend().listThreads({
        view: { kind: "unified", role: "inbox" },
        filter: "all",
        search: query,
        conversations: false,
        accountIds: [accountId],
        limit: 8,
      });
      const found: Candidate[] = [];
      for (const thread of page.threads) {
        const emailId = await backend().spaceEmailId(accountId, thread.id.replace(/^m:/, ""));
        if (emailId)
          found.push({
            link: { type: "email", id: emailId },
            name: thread.subject || t("space.links.noSubject"),
            detail: thread.participants[0]?.name || thread.participants[0]?.email,
          });
      }
      return found;
    },
  });
  const matches = (value: string) => !query || value.toLowerCase().includes(query);
  const groups: { type: SpaceLink["type"]; items: Candidate[] }[] = [
    {
      type: "contact",
      items: contacts
        .flatMap((c) => {
          const id = serverIdOf(c.id, prefix);
          return id && matches(c.displayName)
            ? [{ link: { type: "contact" as const, id }, name: c.displayName, detail: c.emails[0]?.address }]
            : [];
        })
        .slice(0, 6),
    },
    { type: "email", items: query.length >= 2 ? mails : [] },
    {
      type: "event",
      items: [...new Map(events.map((e) => [e.eventId, e])).values()]
        .flatMap((e) => {
          const id = serverIdOf(e.eventId, prefix);
          return id && matches(e.title)
            ? [
                {
                  link: { type: "event" as const, id },
                  name: e.title,
                  detail: new Date(`${e.start.slice(0, 10)}T12:00:00`).toLocaleDateString(i18n.language, {
                    day: "numeric",
                    month: "short",
                    year: "numeric",
                  }),
                },
              ]
            : [];
        })
        .slice(0, 6),
    },
    {
      type: "document",
      items: libraries
        .filter((library) => library.accountId === accountId)
        .flatMap((library) => library.documents)
        .filter((document) => matches(docTitle(document)))
        .slice(0, 6)
        .map((document) => ({
          link: { type: "document" as const, id: documentLinkId(document.id) },
          name: docTitle(document),
        })),
    },
  ];
  return (
    <Dialog open onClose={onClose} title={t("space.links.add")} width="md">
      <div className="flex flex-col gap-3 px-6 pb-5">
        <TextInput
          autoFocus
          type="search"
          aria-label={t("space.links.search")}
          placeholder={t("space.links.search")}
          value={text}
          onChange={(event) => setText(event.target.value)}
        />
        <div className="flex max-h-[55vh] flex-col gap-3 overflow-y-auto">
          {groups.map(
            ({ type, items }) =>
              items.length > 0 && (
                <section key={type} aria-label={t(`space.links.types.${type}`)}>
                  <h3 className="px-1 pb-1 text-meta font-bold tracking-wide text-muted uppercase">
                    {t(`space.links.types.${type}`)}
                  </h3>
                  <ul className="flex flex-col">
                    {items.map((item) => (
                      <li key={item.link.id}>
                        <button
                          type="button"
                          onClick={() => onPick(item.link)}
                          className="flex min-h-11 w-full items-center gap-2 rounded-xl px-2 text-left hover:bg-hairline"
                        >
                          <Icon icon={LINK_ICONS[type]} size="sm" className="shrink-0 text-muted" />
                          <span className="min-w-0 flex-1 truncate text-[14px]">{item.name}</span>
                          {item.detail && (
                            <span className="max-w-[40%] shrink-0 truncate text-[12px] text-muted">{item.detail}</span>
                          )}
                        </button>
                      </li>
                    ))}
                  </ul>
                </section>
              ),
          )}
          {groups.every((group) => group.items.length === 0) && (
            <p className="px-1 py-3 text-[13px] text-muted">
              {t(query.length < 2 ? "space.links.hint" : "space.links.none")}
            </p>
          )}
        </div>
      </div>
    </Dialog>
  );
}

const ITEM_ICONS = { SpaceNote: ICONS.note, Journal: ICONS.notebook, SpaceTask: ICONS.done } as const;

/**
 * "Im Space": what in Space is linked to a contact or mail of a mailbox with Space (server ids).
 * Nothing shows while nothing is linked.
 */
export function InSpace({ accountId, link }: { accountId: string | null; link: SpaceLink | null }) {
  const { t, i18n } = useT();
  const { data: items = [] } = useLinkedItems(accountId, link);
  // A thread shows this once per message.
  const headingId = useId();
  if (!accountId || items.length === 0) return null;
  return (
    <section aria-labelledby={headingId} className="flex flex-col gap-1">
      <h3 id={headingId} className="flex items-center gap-1.5 text-meta font-bold tracking-wide text-muted uppercase">
        <Icon icon={ICONS.notebook} size="sm" />
        {t("space.links.inSpace")}
      </h3>
      <ul className="flex flex-col">
        {items.map((item) => (
          <li key={`${item.type}:${item.id}`}>
            <button
              type="button"
              onClick={() => openLinkedItem(accountId, item)}
              className="flex min-h-9 w-full items-center gap-2 rounded-lg px-1 text-left text-[13.5px] hover:bg-hairline"
            >
              <Icon icon={ITEM_ICONS[item.type]} size="sm" className="shrink-0 text-muted" />
              <span className="min-w-0 flex-1 truncate">
                {item.type === "Journal" && item.date
                  ? `${new Date(`${item.date}T12:00:00`).toLocaleDateString(i18n.language)} · ${item.label}`
                  : item.label || t("space.notes.untitled")}
              </span>
            </button>
          </li>
        ))}
      </ul>
    </section>
  );
}

/** "Im Space" of a contact, when its mailbox has Space. */
export function ContactInSpace({
  contact,
  className,
}: {
  contact: { id: string; accountId: string };
  className?: string;
}) {
  const { data: spaceAccounts = [] } = useSpaceAccounts();
  const has = spaceAccounts.some((a) => a.accountId === contact.accountId);
  const id = has ? serverIdOf(contact.id, backend().prmContactPrefix(contact.accountId)) : null;
  return (
    <div className={className}>
      <InSpace accountId={has ? contact.accountId : null} link={id ? { type: "contact", id } : null} />
    </div>
  );
}

/** "Im Space" of a mail, when its mailbox has Space. */
export function MailInSpace({
  message,
  className,
}: {
  message: { id: string; accountId: string };
  className?: string;
}) {
  const { data: spaceAccounts = [] } = useSpaceAccounts();
  const has = spaceAccounts.some((a) => a.accountId === message.accountId);
  const { data: emailId = null } = useQuery({
    queryKey: ["spaceEmailId", message.accountId, message.id],
    enabled: has,
    staleTime: Infinity,
    queryFn: () => backend().spaceEmailId(message.accountId, message.id),
  });
  return (
    <div className={className}>
      <InSpace accountId={has ? message.accountId : null} link={emailId ? { type: "email", id: emailId } : null} />
    </div>
  );
}
