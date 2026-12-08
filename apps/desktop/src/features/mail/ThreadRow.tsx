import clsx from "clsx";
import { useLongPressContextMenu } from "@/lib/longPress";
import { Icon, type IconProps, ICONS } from "@uwusuite/design";
import type { Account, ThreadSummary } from "@/backend/types";
import { AccountDot, Avatar } from "@/components/ui/Avatar";
import { useT } from "@/i18n";
import { displayName, formatListDate } from "@/lib/format";
import type { useThreadActions } from "@/lib/queries";
import type { ListDensity } from "@/state/settings";
import { isReadOnly } from "@/state/sharedMailboxes";
import { ThreadLabelChips } from "../assist/LabelChips";
import type { VerificationCode } from "../verification/types";
import { SubjectCodeChip } from "../verification/VerificationCodeBar";
import { formatSnoozeTime } from "./snooze";
import { endThreadDrag, startThreadDrag } from "./threadDrag";

interface ThreadRowProps {
  thread: ThreadSummary;
  variant: "simple" | "pro";
  density: ListDensity;
  selected: boolean;
  accounts: Account[];
  showAccount: boolean;
  actions: ReturnType<typeof useThreadActions>;
  onSelect: (event: React.MouseEvent) => void;
  /** Ticked for actions on several conversations. */
  checked?: boolean;
  /** Thread ids a drag from this row carries (desktop), or none to not drag. */
  dragIds?: string[];
  /** The row sits in the trash, where deleting means for good. */
  inTrash?: boolean;
  /** The row sits in junk, where "spam" means "not spam". */
  inJunk?: boolean;
  /** When the row's snooze ends (in the Snoozed folder): shown instead of its date. */
  snoozedUntil?: string;
  onContextMenu?: (event: React.MouseEvent) => void;
  /** A long press on a touch screen opens the same menu (an iPad has no second button). */
  onLongPress?: (x: number, y: number) => void;
  /** A working sign-in code in the conversation: marked before the subject. */
  code?: VerificationCode;
}

function QuickAction({
  icon: Glyph,
  label,
  active,
  compact,
  onClick,
}: {
  icon: IconProps["icon"];
  label: string;
  active?: boolean;
  compact: boolean;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      // Mouse shortcuts only: the keyboard already has e, !, #, u and s, and a Tab stop per button would drag.
      tabIndex={-1}
      title={label}
      aria-label={label}
      onClick={onClick}
      className={clsx(
        "inline-flex items-center justify-center rounded-full transition-colors",
        compact ? "size-6" : "size-[26px]",
        active ? "text-pink" : "text-muted hover:bg-pink-tint hover:text-pink-ink",
      )}
    >
      <Icon icon={Glyph} size={compact ? "xs" : "sm"} className={clsx(active && "fill-current")} />
    </button>
  );
}

export function ThreadRow({
  thread,
  variant,
  density,
  selected,
  accounts,
  showAccount,
  actions,
  onSelect,
  checked = false,
  dragIds,
  inTrash = false,
  inJunk = false,
  snoozedUntil,
  onContextMenu,
  onLongPress,
  code,
}: ThreadRowProps) {
  const longPress = useLongPressContextMenu(
    (x, y) => {
      const press = onLongPress;
      if (press) press(x, y);
    },
    { touch: true },
  );
  const { t, i18n } = useT();
  const compact = density === "compact";
  const unread = thread.unreadCount > 0;
  // Show the other people in the conversation; fall back to everyone when it's only me.
  const mine = new Set(accounts.map((a) => a.email.toLowerCase()));
  const others = thread.participants.filter((p) => !mine.has(p.email.toLowerCase()));
  // A draft on its own has only me in it; the red label says enough then.
  const people = others.length > 0 ? others : thread.hasDraft ? [] : thread.participants;
  const lead = people[people.length - 1] ?? thread.participants[0] ?? { email: "?" };
  const names = people.map(displayName).join(", ");
  const date = snoozedUntil
    ? t("snooze.until", { time: formatSnoozeTime(snoozedUntil) })
    : formatListDate(thread.lastDate, i18n.language, t("common.yesterday"));
  const account = showAccount ? accounts.find((a) => a.id === thread.accountIds[0]) : undefined;
  // A read-only shared mailbox's mail only reads.
  const readOnly = thread.accountIds.length > 0 && thread.accountIds.every((id) => isReadOnly(accounts, id));
  const subject = thread.subject || t("reader.noSubject");

  return (
    <div
      data-thread-id={thread.id}
      onContextMenu={onContextMenu}
      {...longPress.handlers}
      draggable={dragIds !== undefined}
      onDragStart={(event) => {
        if (!dragIds) return;
        startThreadDrag(event.dataTransfer, dragIds);
      }}
      onDragEnd={endThreadDrag}
      className={clsx(
        "group relative flex text-left transition-colors",
        compact ? "gap-2.5 rounded-xl py-2 pr-3 pl-1.5" : "gap-3 rounded-2xl py-3 pr-3 pl-1.5",
        selected || checked ? "bg-pink-tint" : "hover:bg-pink-tint/45",
        checked && "ring-1 ring-pink/40",
      )}
    >
      {/* The whole card opens the thread; the quick actions sit above this button. */}
      <button
        type="button"
        onClick={onSelect}
        aria-current={selected ? "true" : undefined}
        aria-pressed={checked || undefined}
        aria-label={[unread && t("list.unread"), thread.hasDraft && t("reader.draft"), names, subject, date]
          .filter(Boolean)
          .join(", ")}
        className="absolute inset-0 rounded-[inherit] focus-visible:shadow-focus focus-visible:outline-none"
      />

      {/* Centered on the picture: 28, 36 or 40 px tall. */}
      <span
        className={clsx(
          "pointer-events-none flex w-2 shrink-0 justify-center",
          compact ? "pt-2.5" : variant === "pro" ? "pt-3.5" : "pt-4",
        )}
      >
        {unread && <span aria-hidden className="size-2 rounded-full bg-pink" />}
      </span>

      <span className="pointer-events-none relative flex h-fit shrink-0">
        <Avatar address={lead} size={compact ? "sm" : variant === "pro" ? "list" : "md"} />
        {checked && (
          <span className="absolute inset-0 grid place-items-center rounded-full bg-pink-solid text-on-pink">
            <Icon icon={ICONS.done} />
          </span>
        )}
        {account && (
          <AccountDot
            color={account.color}
            className={clsx("absolute -right-0.5 -bottom-0.5 ring-2 ring-surface", compact ? "size-2.5" : "size-3")}
          />
        )}
      </span>

      <span className={clsx("pointer-events-none flex min-w-0 flex-1 flex-col", compact ? "gap-0" : "gap-0.5")}>
        <span className="flex items-baseline gap-2">
          <span
            className={clsx(
              "min-w-0 flex-1 truncate",
              compact ? "text-[13.5px]" : "text-[14px]",
              unread ? "font-bold text-ink" : "font-semibold text-ink/85",
            )}
          >
            {thread.hasDraft && (
              <span className="mr-1.5 font-bold text-danger-ink">
                {t("reader.draft")}
                {names && ","}
              </span>
            )}
            {names}
            {thread.messageCount > 1 && (
              // A conversation's size, set apart from the names so it isn't read as part of them.
              <span
                aria-label={t("list.conversationCount", { count: thread.messageCount })}
                title={t("list.conversationCount", { count: thread.messageCount })}
                className="ml-1.5 inline-flex min-w-[1.35rem] items-center justify-center rounded-full bg-pink-tint px-1.5 align-middle text-[11.5px] leading-[1.35rem] font-bold text-pink-ink tabular-nums"
              >
                {t("list.conversationBadge", { count: thread.messageCount })}
              </span>
            )}
          </span>
          <span className="flex shrink-0 items-center gap-1.5 self-center transition-opacity group-hover:opacity-0">
            {thread.hasAttachments && <Icon icon={ICONS.attachment} size="xs" className="text-muted" />}
            {thread.flagged && <Icon icon={ICONS.favorite} size="xs" className="fill-pink text-pink" />}
            {snoozedUntil && <Icon icon={ICONS.reminder} size="xs" className="text-pink-ink" />}
            <span
              className={clsx(
                "text-[12px] tabular-nums",
                unread || snoozedUntil ? "font-bold text-pink-ink" : "font-medium text-muted",
              )}
            >
              {date}
            </span>
          </span>
        </span>

        {compact ? (
          <span className="flex min-w-0 items-center gap-1.5 text-[13px]">
            {code && <SubjectCodeChip code={code} />}
            <ThreadLabelChips accountId={thread.accountIds[0]} keywords={thread.keywords} />
            <span className="min-w-0 truncate">
              <span className={clsx(unread ? "font-semibold text-ink" : "text-ink/80")}>{subject}</span>
              <span className="text-muted"> · {thread.snippet}</span>
            </span>
          </span>
        ) : (
          <>
            <span className="flex min-w-0 items-center gap-1.5">
              {code && <SubjectCodeChip code={code} />}
              <ThreadLabelChips accountId={thread.accountIds[0]} keywords={thread.keywords} />
              <span
                className={clsx("min-w-0 truncate text-[13.5px]", unread ? "font-semibold text-ink" : "text-ink/80")}
              >
                {subject}
              </span>
            </span>
            <span
              className={clsx(
                "text-[13px] leading-snug text-muted",
                variant === "simple" ? "line-clamp-2" : "truncate",
              )}
            >
              {thread.snippet}
            </span>
          </>
        )}
      </span>

      {!readOnly && (
        <span
          className={clsx(
            "absolute right-2 hidden -translate-y-1/2 items-center gap-0.5 rounded-full border border-hairline bg-surface p-0.5 shadow-[0_2px_8px_rgb(28_20_32/0.08)] group-hover:flex",
            // Centered on the first line, where the date was.
            compact ? "top-[18px]" : "top-[22px]",
          )}
        >
          <QuickAction
            icon={ICONS.archive}
            label={t("reader.archive")}
            compact={compact}
            onClick={() => void actions.archive(thread)}
          />
          <QuickAction
            icon={inJunk ? ICONS.notSpam : ICONS.spam}
            label={inJunk ? t("reader.notSpam") : t("reader.spam")}
            compact={compact}
            onClick={() => void actions.spam(thread, !inJunk)}
          />
          <QuickAction
            icon={ICONS.delete}
            label={inTrash ? t("reader.deleteForever") : t("reader.trash")}
            compact={compact}
            onClick={() => void actions.trash(thread)}
          />
          <QuickAction
            icon={unread ? ICONS.unread : ICONS.mail}
            label={unread ? t("list.markRead") : t("reader.markUnread")}
            compact={compact}
            onClick={() => void actions.toggleRead(thread)}
          />
          <QuickAction
            icon={ICONS.favorite}
            label={thread.flagged ? t("reader.unflag") : t("reader.flag")}
            active={thread.flagged}
            compact={compact}
            onClick={() => void actions.toggleFlag(thread)}
          />
        </span>
      )}
    </div>
  );
}
