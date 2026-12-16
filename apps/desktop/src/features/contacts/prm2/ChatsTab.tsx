import { useQuery } from "@tanstack/react-query";
import { Button, EmptyState, Icon, IconButton, ICONS } from "@uwusuite/design";
import clsx from "clsx";
import { useId, useMemo, useState } from "react";
import type { PrmApi, PrmChannel, PrmMessage, PrmSignal } from "@/backend/prmChannels";
import type { ContactRecord } from "@/backend/types";
import { Dialog } from "@/components/ui/Dialog";
import { NyuScene } from "@/components/nyu/scenes";
import { useT } from "@/i18n";
import { useIsPhone } from "@/lib/device";
import { formatDayKey } from "../prm";
import { useContactsUi } from "../state";
import { useContacts } from "../useContactsData";
import { ChannelGlyph, OpenChannelButton } from "./parts";
import { prm2Keys, useChannels, useHandles, usePrm2Api, useSignals } from "./usePrm2";

/** The start of a local day as an instant, for `after` / `before`. */
const dayStart = (day: string) => new Date(`${day}T00:00:00`).toISOString();
const nextDay = (day: string) => {
  const date = new Date(`${day}T12:00:00`);
  date.setDate(date.getDate() + 1);
  return `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, "0")}-${String(date.getDate()).padStart(2, "0")}`;
};

interface DayGroup {
  day: string;
  channelId: string;
  count: number;
}

/** Signals per day and channel (both directions together), newest first: the timeline's rows. */
export function groupSignals(signals: PrmSignal[]): DayGroup[] {
  const groups = new Map<string, DayGroup>();
  for (const signal of signals) {
    const key = `${signal.day}|${signal.channelId}`;
    const group = groups.get(key) ?? { day: signal.day, channelId: signal.channelId, count: 0 };
    group.count += signal.count;
    groups.set(key, group);
  }
  return [...groups.values()].sort((a, b) => b.day.localeCompare(a.day) || a.channelId.localeCompare(b.channelId));
}

/** The channels someone is reached on most: by the number of days with contact. */
export function channelDays(signals: PrmSignal[]): Map<string, number> {
  const days = new Map<string, number>();
  for (const group of groupSignals(signals)) days.set(group.channelId, (days.get(group.channelId) ?? 0) + 1);
  return days;
}

/**
 * The profile's chats: the search inside this person's chats (never in the mail search), then the
 * contact signals per day and channel, with that day's messages readable inline.
 */
export function ChatsTab({ contact }: { contact: ContactRecord }) {
  const { t } = useT();
  const api = usePrm2Api();
  const searchId = useId();
  const [search, setSearch] = useState("");
  const { data: channels = [] } = useChannels(api);
  const { data: signals = [], isPending } = useSignals(api, contact.id);
  const groups = useMemo(() => groupSignals(signals), [signals]);
  const term = search.trim();
  const found = useQuery({
    queryKey: prm2Keys.messages(api?.accountId ?? "", `search:${contact.id}:${term}`),
    queryFn: () => api!.messages({ contactId: contact.id, text: term }, 50),
    enabled: api !== null && term.length >= 2,
  });

  if (!api) return null;
  return (
    <div className="flex flex-col gap-4">
      <div className="relative">
        <Icon
          icon={ICONS.search}
          className="pointer-events-none absolute top-1/2 left-3.5 -translate-y-1/2 text-muted"
        />
        <label htmlFor={searchId} className="sr-only">
          {t("prm2.chats.search", { name: contact.displayName })}
        </label>
        <input
          id={searchId}
          type="search"
          value={search}
          onChange={(event) => setSearch(event.target.value)}
          placeholder={t("prm2.chats.search", { name: contact.displayName })}
          className="h-10 w-full rounded-full border border-transparent bg-canvas pr-4 pl-10 text-body placeholder:text-muted focus:border-accent focus:bg-surface focus:shadow-focus focus:outline-none"
        />
      </div>

      {term.length >= 2 ? (
        <section aria-live="polite" aria-label={t("prm2.chats.results")}>
          {found.data && found.data.length === 0 && (
            <p className="py-4 text-center text-body text-muted">{t("contacts.noMatches")}</p>
          )}
          <ul className="flex flex-col gap-2">
            {(found.data ?? []).map((message) => {
              const channel = channels.find((c) => c.id === message.channelId);
              return (
                <li key={message.id}>
                  <button
                    type="button"
                    onClick={() =>
                      useContactsUi.setState({
                        chat: {
                          contactId: contact.id,
                          channelId: message.channelId,
                          conversationId: message.conversationId,
                        },
                      })
                    }
                    className="flex w-full items-start gap-3 rounded-2xl px-2 py-2 text-left hover:bg-canvas"
                  >
                    {channel && <ChannelGlyph channel={channel} size="sm" />}
                    <span className="flex min-w-0 flex-col">
                      <span className="text-meta text-muted">
                        {[channel?.name, new Date(message.sentAt).toLocaleString()].filter(Boolean).join(" · ")}
                      </span>
                      <span className="text-body break-words">{message.text}</span>
                    </span>
                  </button>
                </li>
              );
            })}
          </ul>
        </section>
      ) : isPending ? (
        <p className="py-4 text-center text-meta text-muted">{t("prm.loading")}</p>
      ) : groups.length === 0 ? (
        <EmptyState compact art={<NyuScene name="search" />} title={t("prm2.chats.none")} />
      ) : (
        <ol className="flex flex-col gap-1" aria-label={t("prm2.chats.timeline")}>
          {groups.slice(0, 60).map((group) => (
            <DayRow
              key={`${group.day}-${group.channelId}`}
              api={api}
              contact={contact}
              group={group}
              channel={channels.find((channel) => channel.id === group.channelId)}
            />
          ))}
        </ol>
      )}
    </div>
  );
}

function DayRow({
  api,
  contact,
  group,
  channel,
}: {
  api: PrmApi;
  contact: ContactRecord;
  group: DayGroup;
  channel: PrmChannel | undefined;
}) {
  const { t, i18n } = useT();
  const [open, setOpen] = useState(false);
  const custom = channel?.kind === "custom";
  const messages = useQuery({
    queryKey: prm2Keys.messages(api.accountId, `day:${contact.id}:${group.channelId}:${group.day}`),
    queryFn: () =>
      api.messages(
        {
          contactId: contact.id,
          channelId: group.channelId,
          after: dayStart(group.day),
          before: dayStart(nextDay(group.day)),
        },
        20,
        true,
      ),
    enabled: open && custom,
  });
  const name = channel?.name ?? t("prm2.chats.channelGone");
  const label =
    channel?.kind === "manual"
      ? t("prm2.chats.checkedIn")
      : channel?.kind === "call"
        ? t("prm2.chats.calls", { count: group.count })
        : t("prm2.chats.messages", { name, count: group.count });

  return (
    <li className="flex gap-3 rounded-2xl px-2 py-2">
      {channel ? <ChannelGlyph channel={channel} size="sm" /> : <Icon icon={ICONS.comment} className="text-muted" />}
      <div className="flex min-w-0 flex-1 flex-col gap-1.5">
        <div className="flex flex-wrap items-baseline justify-between gap-x-3">
          <p className="text-body font-semibold">{label}</p>
          <time dateTime={group.day} className="text-meta text-muted">
            {formatDayKey(group.day, i18n.language)}
          </time>
        </div>
        {custom && (
          <div className="flex flex-wrap gap-1.5">
            <Button size="sm" variant="ghost" aria-expanded={open} onClick={() => setOpen(!open)}>
              {open ? t("prm2.chats.hide") : t("prm2.chats.show")}
            </Button>
            <Button
              size="sm"
              variant="ghost"
              onClick={() => useContactsUi.setState({ chat: { contactId: contact.id, channelId: group.channelId } })}
            >
              {t("prm2.chats.full")}
            </Button>
          </div>
        )}
        {open && messages.data && <Bubbles messages={messages.data} />}
      </div>
    </li>
  );
}

/** Chat bubbles, read only: theirs left, mine right; calls and deleted ones as a line. */
function Bubbles({ messages }: { messages: PrmMessage[] }) {
  const { t, i18n } = useT();
  return (
    <ul className="flex flex-col gap-1.5">
      {messages.map((message) => {
        const time = new Date(message.sentAt).toLocaleTimeString(i18n.language, { hour: "2-digit", minute: "2-digit" });
        if (message.kind === "call" || message.deleted || !message.text)
          return (
            <li key={message.id} className="self-center text-meta text-muted">
              {message.kind === "call"
                ? t("prm2.chats.call", { minutes: Math.max(1, Math.round((message.durationSeconds ?? 0) / 60)) })
                : message.deleted
                  ? t("prm2.chats.deleted")
                  : t("prm2.chats.noText")}{" "}
              · {time}
            </li>
          );
        return (
          <li
            key={message.id}
            className={clsx(
              "selectable max-w-[85%] rounded-2xl px-3 py-2 text-body break-words whitespace-pre-wrap",
              message.direction === "out" ? "self-end bg-accent-tint" : "self-start border border-hairline bg-surface",
            )}
          >
            {message.text}
            {message.attachments.length > 0 && (
              <span className="mt-1 flex items-center gap-1 text-meta text-muted">
                <Icon icon={ICONS.attachment} size="xs" />
                {message.attachments.map((a) => a.name).join(", ")}
              </span>
            )}
            <span className="ml-2 text-meta text-muted">
              <span className="sr-only">
                {message.direction === "out" ? t("prm2.chats.mine") : t("prm2.chats.theirs")}{" "}
              </span>
              {time}
            </span>
          </li>
        );
      })}
    </ul>
  );
}

/** How many messages the full chat loads at a time. */
const PAGE = 100;

/** The full chat with a person in one channel, read only, with a search inside it. */
export function ChatView() {
  const { t, i18n } = useT();
  const phone = useIsPhone();
  const api = usePrm2Api();
  const chat = useContactsUi((s) => s.chat);
  const { data: contacts = [] } = useContacts();
  const { data: channels = [] } = useChannels(api);
  const { data: handles = [] } = useHandles(api, { contactId: chat?.contactId });
  const [search, setSearch] = useState("");
  const [older, setOlder] = useState<PrmMessage[]>([]);
  const searchId = useId();
  const contact = contacts.find((c) => c.id === chat?.contactId);
  const channel = channels.find((c) => c.id === chat?.channelId);
  const handle = handles.find((h) => h.channelId === chat?.channelId);
  const term = search.trim();
  const filter = chat
    ? {
        contactId: chat.contactId,
        channelId: chat.channelId,
        conversationId: chat.conversationId,
        text: term.length >= 2 ? term : undefined,
      }
    : null;
  const latest = useQuery({
    queryKey: prm2Keys.messages(api?.accountId ?? "", `chat:${JSON.stringify(filter)}`),
    queryFn: async () => (await api!.messages(filter!, PAGE)).reverse(),
    enabled: api !== null && filter !== null,
  });
  const close = () => {
    setOlder([]);
    setSearch("");
    useContactsUi.setState({ chat: null });
  };
  const shown = [...older, ...(latest.data ?? [])];
  const loadOlder = async () => {
    const first = shown[0];
    if (!api || !filter || !first) return;
    const page = (await api.messages({ ...filter, before: first.sentAt }, PAGE)).reverse();
    setOlder([...page, ...older]);
  };
  let lastDay = "";

  return (
    <Dialog
      open={chat !== null}
      onClose={close}
      width="lg"
      fixedHeight
      title={
        <span className="flex items-center gap-2">
          {channel && <ChannelGlyph channel={channel} size="sm" />}
          {t("prm2.chats.withIn", { name: contact?.displayName ?? "", channel: channel?.name ?? "" })}
        </span>
      }
      footer={
        <div className="flex flex-wrap items-center justify-between gap-2">
          <p className="text-meta text-muted">{t("prm2.chats.readOnly")}</p>
          {channel && handle && <OpenChannelButton channel={channel} handle={handle.value} primary />}
        </div>
      }
    >
      <div className={clsx("flex flex-col gap-3", phone && "pb-4")}>
        <div className="relative">
          <label htmlFor={searchId} className="sr-only">
            {t("prm2.chats.searchHere")}
          </label>
          <input
            id={searchId}
            type="search"
            value={search}
            onChange={(event) => {
              setSearch(event.target.value);
              setOlder([]);
            }}
            placeholder={t("prm2.chats.searchHere")}
            className="h-10 w-full rounded-full border border-transparent bg-canvas px-4 text-body placeholder:text-muted focus:border-accent focus:bg-surface focus:shadow-focus focus:outline-none"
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
        {(latest.data?.length ?? 0) >= PAGE && (
          <Button size="sm" variant="ghost" onClick={() => void loadOlder()} className="self-center">
            {t("prm2.chats.older")}
          </Button>
        )}
        {latest.isPending ? (
          <p className="py-6 text-center text-meta text-muted">{t("prm.loading")}</p>
        ) : shown.length === 0 ? (
          <p className="py-6 text-center text-body text-muted">
            {term ? t("contacts.noMatches") : t("prm2.chats.none")}
          </p>
        ) : (
          <div className="flex flex-col gap-1.5">
            {shown.map((message) => {
              const day = new Date(message.sentAt).toLocaleDateString(i18n.language, {
                weekday: "short",
                day: "numeric",
                month: "long",
                year: "numeric",
              });
              const header = day !== lastDay;
              lastDay = day;
              return (
                <div key={message.id} className="flex flex-col gap-1.5">
                  {header && <p className="self-center pt-2 text-meta font-semibold text-muted">{day}</p>}
                  <Bubbles messages={[message]} />
                </div>
              );
            })}
          </div>
        )}
      </div>
    </Dialog>
  );
}
