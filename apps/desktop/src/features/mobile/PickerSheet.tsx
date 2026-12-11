import { ICONS, NavButton, Sheet, type MobilePlatform } from "@uwusuite/design";
import type { ReactNode } from "react";
import { useT } from "@/i18n";
import { isAndroid } from "@/lib/device";

const platform: MobilePlatform = isAndroid ? "android" : "ios";

/** Phones: which calendars or address books show, in a sheet from the screen's top-left button. */
export function PickerSheet({
  open,
  onClose,
  title,
  children,
}: {
  open: boolean;
  onClose: () => void;
  title: string;
  children: ReactNode;
}) {
  const { t } = useT();
  return (
    <Sheet
      open={open}
      onClose={onClose}
      title={title}
      leading={<NavButton label={t("common.close")} icon={ICONS.close} platform={platform} onClick={onClose} />}
      detents={["medium", "large"]}
      platform={platform}
    >
      {children}
    </Sheet>
  );
}

/** The top-left button that opens the picker: its name as text, as iOS' Calendar and Contacts do. */
export function PickerButton({ label, onClick }: { label: string; onClick: () => void }) {
  return <NavButton label={label} text platform={platform} onClick={onClick} />;
}
