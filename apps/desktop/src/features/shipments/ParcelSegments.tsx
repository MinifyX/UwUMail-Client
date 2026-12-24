import { Segmented } from "@uwusuite/design";
import { useT } from "@/i18n";
import { useUi } from "@/state/ui";

/** Phones: Pakete | Belege above the tab bar; the receipts have no tab of their own. */
export function ParcelSegments({ value }: { value: "shipments" | "receipts" }) {
  const { t } = useT();
  return (
    <Segmented
      size="large"
      label={t("nav.section.shipments")}
      value={value}
      onChange={(next) => useUi.getState().setSection(next)}
      options={[
        { value: "shipments", label: t("nav.section.shipments") },
        { value: "receipts", label: t("nav.section.receipts") },
      ]}
    />
  );
}
