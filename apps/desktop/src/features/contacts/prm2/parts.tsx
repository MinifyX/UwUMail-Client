import { Button, channelIcon, Icon, Select } from "@uwusuite/design";
import clsx from "clsx";
import { useId } from "react";
import { create } from "zustand";
import { channelLink, type PrmChannel } from "@/backend/prmChannels";
import type { ContactRecord } from "@/backend/types";
import { useT } from "@/i18n";
import { todayKey } from "@/lib/calendarDates";
import { openExternal } from "@/lib/platform";

/** A channel's neutral symbol on its own colour (a soft tint of it). */
export function ChannelGlyph({
  channel,
  size = "md",
  className,
}: {
  channel: Pick<PrmChannel, "icon" | "color">;
  size?: "sm" | "md";
  className?: string;
}) {
  const color = channel.color ?? "var(--uwu-accent)";
  return (
    <span
      aria-hidden
      className={clsx(
        "flex shrink-0 items-center justify-center rounded-xl",
        size === "sm" ? "size-7" : "size-10",
        className,
      )}
      style={{ color, backgroundColor: `color-mix(in srgb, ${color} 14%, transparent)` }}
    >
      <Icon icon={channelIcon(channel.icon)} size={size === "sm" ? "sm" : "md"} />
    </span>
  );
}

/** "Open in <channel>": the real app through the channel's link (read only here). */
export function OpenChannelButton({
  channel,
  handle,
  primary = false,
  label,
}: {
  channel: PrmChannel;
  handle: string;
  primary?: boolean;
  label?: string;
}) {
  const { t } = useT();
  const link = channelLink(channel, handle);
  if (!link) return null;
  return (
    <Button
      size="sm"
      variant={primary ? "primary" : "secondary"}
      icon={channelIcon(channel.icon)}
      onClick={() => void openExternal(link)}
      aria-label={t("prm2.openIn", { channel: channel.name })}
    >
      {label ?? channel.name}
    </Button>
  );
}

/** Picks a contact by name, for assigning a handle or a person in a photo library. */
export function ContactPicker({
  contacts,
  label,
  onPick,
}: {
  contacts: ContactRecord[];
  label: string;
  onPick: (contactId: string) => void;
}) {
  const id = useId();
  const { t } = useT();
  return (
    <span className="inline-flex items-center gap-1.5">
      <label htmlFor={id} className="sr-only">
        {label}
      </label>
      <Select
        id={id}
        value=""
        className="h-9 w-auto max-w-[220px]"
        onChange={(event) => event.target.value && onPick(event.target.value)}
      >
        <option value="">{t("prm2.assign.other")}</option>
        {contacts
          .filter((contact) => !contact.isGroup)
          .map((contact) => (
            <option key={contact.id} value={contact.id}>
              {contact.displayName || contact.emails[0]?.address || t("contacts.nameless")}
            </option>
          ))}
      </Select>
    </span>
  );
}

/**
 * "Später" on Heute: the person leaves today's list until tomorrow. Kept on this device only; it is
 * a view choice, not data.
 */
export const useLater = create<{ later: Record<string, string>; snooze: (contactId: string) => void }>()((set) => ({
  later: readLater(),
  snooze: (contactId) =>
    set((s) => {
      const later = { ...s.later, [contactId]: todayKey() };
      try {
        localStorage.setItem(LATER_KEY, JSON.stringify(later));
      } catch {
        // Private mode: it holds until the app closes.
      }
      return { later };
    }),
}));

const LATER_KEY = "uwu.prm.later";

function readLater(): Record<string, string> {
  try {
    const stored = JSON.parse(localStorage.getItem(LATER_KEY) ?? "{}") as Record<string, string>;
    const today = todayKey();
    // Only today's count; older ones are dropped.
    return Object.fromEntries(Object.entries(stored).filter(([, day]) => day === today));
  } catch {
    return {};
  }
}

/** A relative time of a chat or a handle: "14:05", "gestern", "3. Dez.". */
export function shortTime(iso: string, locale: string): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return "";
  const today = new Date();
  if (date.toDateString() === today.toDateString())
    return date.toLocaleTimeString(locale, { hour: "2-digit", minute: "2-digit" });
  return date.toLocaleDateString(locale, { day: "numeric", month: "short" });
}
