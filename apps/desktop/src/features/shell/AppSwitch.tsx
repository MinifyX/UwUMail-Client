import clsx from "clsx";
import { Icon, type IconProps, ICONS } from "@uwusuite/design";
import { useT } from "@/i18n";
import { useUi, type AppSection } from "@/state/ui";
import { useCalendarsAvailable } from "../calendar/useCalendarData";
import { useContactsAvailable } from "../contacts/useContactsData";
import { useReportsAvailable } from "../reports/useReports";
import { useNewsAvailable } from "../news/useNews";
import { useReceiptsAvailable } from "../receipts/useReceipts";
import { useShipmentsAvailable } from "../shipments/useShipments";
import { useSpaceAvailable } from "../space/useSpace";
import { useSpamAvailable } from "../spam/useSpam";

export const SECTIONS: { id: AppSection; icon: IconProps["icon"] }[] = [
  { id: "mail", icon: ICONS.mail },
  { id: "calendar", icon: ICONS.calendar },
  { id: "contacts", icon: ICONS.contacts },
  { id: "shipments", icon: ICONS.parcel },
  { id: "receipts", icon: ICONS.receipt },
  { id: "news", icon: ICONS.feed },
  { id: "space", icon: ICONS.notebook },
  { id: "reports", icon: ICONS.securityCheck },
  { id: "spam", icon: ICONS.spamFilter },
];

/**
 * The sections some account offers besides mail; parcels unless every mailbox has them switched off,
 * reports once a mailbox collects them in the overview, the spam filter on a UwUMail server.
 */
export function useAvailableSections(): AppSection[] {
  const { data: calendar = false } = useCalendarsAvailable();
  const { data: contacts = false } = useContactsAvailable();
  const shipments = useShipmentsAvailable() ?? false;
  const receipts = useReceiptsAvailable() ?? false;
  const reports = useReportsAvailable() ?? false;
  const news = useNewsAvailable() ?? false;
  const spam = useSpamAvailable() ?? false;
  const space = useSpaceAvailable() ?? false;
  return SECTIONS.map((s) => s.id).filter(
    (id) =>
      id === "mail" ||
      (id === "shipments" && shipments) ||
      (id === "receipts" && receipts) ||
      (id === "news" && news) ||
      (id === "space" && space) ||
      (id === "reports" && reports) ||
      (id === "spam" && spam) ||
      (id === "calendar" && calendar) ||
      (id === "contacts" && contacts),
  );
}

/**
 * Mail, calendar or contacts, at the top of the sidebar. Only there when an account has more than
 * mail. On the sidebar's canvas the track takes a darker shade, so it doesn't vanish.
 */
export function AppSwitch({ onCanvas = false }: { onCanvas?: boolean }) {
  const { t } = useT();
  const available = useAvailableSections();
  const section = useUi((s) => s.section);
  const setSection = useUi((s) => s.setSection);
  if (available.length < 2) return null;
  const three = available.length >= 3;
  return (
    <div
      role="tablist"
      aria-label={t("nav.apps")}
      className={clsx(
        "grid gap-1 p-1",
        three ? "rounded-[18px]" : "grid-cols-2 rounded-full",
        available.length === 3 && "grid-cols-3",
        available.length === 4 && "grid-cols-4",
        available.length === 5 && "grid-cols-5",
        // Six in a row get too narrow for their names: two rows of three.
        available.length >= 6 && "grid-cols-3",
        onCanvas ? "bg-hairline" : "bg-canvas",
      )}
    >
      {SECTIONS.filter(({ id }) => available.includes(id)).map(({ id, icon: Glyph }) => (
        <button
          key={id}
          type="button"
          role="tab"
          aria-selected={section === id}
          onClick={() => setSection(id)}
          className={clsx(
            // Three don't fit side by side with their names; then the name goes under the icon.
            three
              ? "flex h-12 min-w-0 flex-col items-center justify-center gap-0.5 rounded-[14px] px-1 text-[11.5px] font-semibold transition-colors"
              : "flex h-8 min-w-0 items-center justify-center gap-1.5 rounded-full px-1 text-[13px] font-semibold transition-colors",
            section === id ? "bg-surface text-accent-ink shadow-sm" : "text-muted hover:text-ink",
          )}
        >
          <Icon icon={Glyph} className="shrink-0" />
          <span className="max-w-full truncate">{t(`nav.section.${id}`)}</span>
        </button>
      ))}
    </div>
  );
}
