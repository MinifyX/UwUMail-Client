import { Screen, type MobilePlatform } from "@uwusuite/design";
import { createContext, useContext, useEffect, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { isAndroid } from "@/lib/device";

export const mobilePlatform: MobilePlatform = isAndroid ? "android" : "ios";

/** What the phone shell gives every tab's root page: the account avatar and the slot above the tab bar. */
export interface TabHead {
  avatar: ReactNode;
  /** The element inside TabBar `above`; null until the shell has drawn it. */
  slot: HTMLElement | null;
  /** A page with segments asks the shell for the slot (and gives it back when it goes). */
  setSegments: (on: boolean) => void;
  /** Extra rows at the top of the account sheet while the tab shows (Space: which mailbox's Space). */
  setAccountRows: (rows: ReactNode) => void;
  closeAccounts: () => void;
}

export const TabHeadContext = createContext<TabHead | null>(null);

/**
 * A tab's root page on the phone (UwUSuite-Design docs/mobile.md → Tab-Startseiten): the avatar on
 * the left, round buttons on the right, the tab's name as the large title, and the tab's sub-areas
 * as `<Segmented size="large">` right above the tab bar.
 */
export function TabScreen({
  title,
  subtitle,
  trailing,
  segments,
  onRefresh,
  accountRows,
  children,
}: {
  title: string;
  subtitle?: ReactNode;
  trailing?: ReactNode;
  /** `<Segmented size="large" …/>` for the tab's sub-areas; leave out on tabs without any. */
  segments?: ReactNode;
  onRefresh?: () => Promise<unknown> | void;
  /** `<ListSection>`s shown at the top of the account sheet behind the avatar. */
  accountRows?: ReactNode;
  children: ReactNode;
}) {
  const head = useContext(TabHeadContext);
  const wantsSlot = !!segments && !!head;
  const setSegments = head?.setSegments;
  useEffect(() => {
    if (!wantsSlot || !setSegments) return;
    setSegments(true);
    return () => setSegments(false);
  }, [wantsSlot, setSegments]);
  const setAccountRows = head?.setAccountRows;
  useEffect(() => {
    if (!setAccountRows || !accountRows) return;
    setAccountRows(accountRows);
    return () => setAccountRows(null);
  }, [accountRows, setAccountRows]);

  return (
    <Screen
      title={title}
      subtitle={subtitle}
      largeTitle
      leading={head?.avatar}
      trailing={trailing}
      onRefresh={onRefresh}
      platform={mobilePlatform}
    >
      {children}
      {/* Outside the phone shell (tests) the segments simply follow the content. */}
      {segments && (head ? head.slot && createPortal(segments, head.slot) : segments)}
    </Screen>
  );
}
