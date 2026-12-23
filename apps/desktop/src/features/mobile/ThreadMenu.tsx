import { ContextMenu, type ContextMenuEntry, ICONS, type MobilePlatform } from "@uwusuite/design";
import type { ThreadSummary } from "@/backend/types";
import { useT } from "@/i18n";
import { useSelectionActions } from "../mail/selection";
import { useThreadActions } from "./threadActions";

/**
 * The phone list's long press: everything its swipes and its selection bar do, plus "Auswählen"
 * for picking more (Lorin, 23.12.2026: no action only in one place). Delete is last, in red.
 */
export function ThreadMenu({
  thread,
  at,
  onClose,
  onSelect,
  inJunk,
  inTrash,
  platform,
}: {
  thread: ThreadSummary | null;
  at?: { x: number; y: number };
  onClose: () => void;
  /** Starts picking more, with this one picked. */
  onSelect: (thread: ThreadSummary) => void;
  inJunk: boolean;
  inTrash: boolean;
  platform: MobilePlatform;
}) {
  const { t } = useT();
  const { run } = useThreadActions();
  const selection = useSelectionActions();
  const items: ContextMenuEntry[] = thread
    ? [
        { label: t("mobile.select"), icon: ICONS.select, onSelect: () => onSelect(thread) },
        "separator",
        {
          label: thread.unreadCount > 0 ? t("list.markRead") : t("reader.markUnread"),
          icon: ICONS.unread,
          onSelect: () => void run("read", [thread]),
        },
        {
          label: thread.flagged ? t("reader.unflag") : t("reader.flag"),
          icon: ICONS.favorite,
          onSelect: () => void run("flag", [thread]),
        },
        "separator",
        { label: t("reader.archive"), icon: ICONS.archive, onSelect: () => void run("archive", [thread]) },
        { label: t("reader.move"), icon: ICONS.move, onSelect: () => void selection.move([thread.id]) },
        { label: t("snooze.action"), icon: ICONS.reminder, onSelect: () => void run("snooze", [thread]) },
        {
          label: inJunk ? t("reader.notSpam") : t("reader.spam"),
          icon: inJunk ? ICONS.notSpam : ICONS.spam,
          onSelect: () => void run("spam", [thread], inJunk),
        },
        "separator",
        {
          label: inTrash ? t("reader.deleteForever") : t("reader.trash"),
          icon: ICONS.delete,
          danger: true,
          onSelect: () => void run("trash", [thread]),
        },
      ]
    : [];
  return (
    <ContextMenu
      open={thread !== null}
      onClose={onClose}
      at={at}
      items={items}
      label={thread ? t("mobile.threadActions", { subject: thread.subject || t("reader.noSubject") }) : undefined}
      platform={platform}
    />
  );
}
