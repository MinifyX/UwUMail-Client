import { IconButton, ICONS, Menu, TabPanel, Tabs, useTabsId } from "@uwusuite/design";
import clsx from "clsx";
import { useState } from "react";
import { backend } from "@/backend/backend";
import type { ContactRecord } from "@/backend/types";
import { useT } from "@/i18n";
import { toast } from "@/state/toasts";
import { useIsPhone } from "@/lib/device";
import { HistoryTab } from "./HistoryTab";
import { OverviewTab } from "./OverviewTab";
import { PlanTab } from "./PlanTab";
import { PrmHeader } from "./PrmHeader";
import { useContactsUi } from "./state";
import { usePrmActions } from "./usePrmData";

type PrmTab = "overview" | "history" | "plan";

/** A contact with the PRM: the header, then Overview, History and Plan. */
export function PrmDetail({
  contact,
  writable,
  className,
  onBack,
  backWide,
}: {
  contact: ContactRecord;
  /** Read-only shared address books keep the card as it is; the private PRM data still changes. */
  writable: boolean;
  className?: string;
  onBack?: () => void;
  backWide: boolean;
}) {
  const { t } = useT();
  const phone = useIsPhone();
  const tabsId = useTabsId();
  const [tab, setTab] = useState<PrmTab>("overview");
  const { setPrivate } = usePrmActions();
  const { openEditor, askDelete } = useContactsUi.getState();
  const prm = contact.prm!;
  const exportVcard = () =>
    backend()
      .exportContactVcard(contact.id)
      .then((saved) => saved && toast(t("prm.toast.exported"), "success"))
      .catch((error: unknown) =>
        toast(t("contacts.toast.failed", { reason: error instanceof Error ? error.message : String(error) }), "error"),
      );

  return (
    <section
      className={clsx("flex min-h-0 flex-col overflow-hidden bg-surface", className)}
      aria-label={contact.displayName}
    >
      <header className="flex items-center gap-1 px-3 pt-3">
        {onBack && (
          <IconButton
            icon={ICONS.back}
            label={t("contacts.back")}
            onClick={onBack}
            className={backWide ? undefined : "lg:hidden"}
          />
        )}
        <span className="flex-1" />
        <IconButton
          icon={ICONS.favorite}
          label={t("prm.favorite")}
          aria-pressed={prm.favorite}
          className={prm.favorite ? "text-pink-ink [&_svg]:fill-current" : undefined}
          onClick={() => void setPrivate(contact, { favorite: !prm.favorite })}
        />
        <Menu
          align="end"
          trigger={({ toggle, open: _open, ...aria }) => (
            <IconButton icon={ICONS.more} label={t("prm.more")} onClick={toggle} {...aria} />
          )}
          items={[
            ...(writable
              ? [{ label: t("contacts.edit"), icon: ICONS.edit, onSelect: () => openEditor({ contact }) }]
              : []),
            { label: t("prm.exportVcard"), icon: ICONS.export, onSelect: () => void exportVcard() },
            {
              label: prm.archived ? t("prm.unarchive") : t("prm.archiveIt"),
              icon: ICONS.archive,
              onSelect: () => void setPrivate(contact, { archived: !prm.archived }),
            },
            ...(writable
              ? [
                  "separator" as const,
                  { label: t("contacts.delete"), icon: ICONS.delete, danger: true, onSelect: () => askDelete(contact) },
                ]
              : []),
          ]}
        />
      </header>
      <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain px-4 pb-6 sm:px-8">
        <PrmHeader contact={contact} />
        <div className="mx-auto flex max-w-[640px] flex-col gap-4">
          <div className="-mx-4 [scrollbar-width:none] overflow-x-auto px-4">
            <Tabs
              label={t("prm.tabs")}
              idPrefix={tabsId}
              variant={phone ? "segmented" : "line"}
              // The design's segmented tabs are 32 px; touch needs 44.
              className={phone ? "[&_[role=tab]]:min-h-11" : undefined}
              value={tab}
              onChange={setTab}
              tabs={[
                { id: "overview", label: t("prm.tab.overview") },
                { id: "history", label: t("prm.tab.history") },
                { id: "plan", label: t("prm.tab.plan") },
              ]}
            />
          </div>
          <TabPanel idPrefix={tabsId} tab={tab}>
            {tab === "overview" && <OverviewTab contact={contact} />}
            {tab === "history" && <HistoryTab contact={contact} />}
            {tab === "plan" && <PlanTab contact={contact} />}
          </TabPanel>
        </div>
      </div>
    </section>
  );
}
