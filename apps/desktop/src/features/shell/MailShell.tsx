import clsx from "clsx";
import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useMemo, useRef, useState } from "react";
import { ResizeHandle, revealFrom } from "@uwusuite/design";
import { backend } from "@/backend/backend";
import { ConfirmDiscardDialog } from "@/components/ui/ConfirmDiscardDialog";
import { Dialog } from "@/components/ui/Dialog";
import { useT } from "@/i18n";
import { isAndroid, isIos, PRO_QUERY, useIsPhone, useMediaQuery } from "@/lib/device";
import { useHotkeys, type HotkeyMap } from "@/lib/hotkeys";
import { fitPanes, PANE_LIMITS, PANE_STEP, usePaneWidths, type Pane } from "@/lib/paneWidths";
import { useAccounts, useBackendEvents, useDomainSignatures, useIdentities, useSignatures } from "@/lib/queries";
import { useLocked } from "@/state/lock";
import { useLayout, useSettings } from "@/state/settings";
import { toast } from "@/state/toasts";
import { useUi } from "@/state/ui";
import { AccountSetup } from "../accounts/AccountSetup";
import { useCalendarsAvailable } from "../calendar/useCalendarData";
import { useReportsAvailable } from "../reports/useReports";
import { useNewsAvailable } from "../news/useNews";
import { useSpamAvailable } from "../spam/useSpam";
import { useReceiptsAvailable } from "../receipts/useReceipts";
import { useShipmentsAvailable } from "../shipments/useShipments";
import { useContactsAvailable } from "../contacts/useContactsData";
import { Composer } from "../compose/Composer";
import { loadLocalDraft } from "../compose/localDraft";
import { LabelPicker } from "../labels/LabelPicker";
import { RecognizeParcelDialogs } from "../shipments/RecognizeParcel";
import { ApprovalsDialog } from "../approvals/ApprovalsDialog";
import { MailboxNav } from "../mail/MailboxNav";
import { scrollReader, wantsTextSelectAll } from "../mail/readerKeys";
import { MoveDialog } from "../mail/MoveDialog";
import { useSnoozeRunner } from "../mail/snooze";
import { SnoozeDialog } from "../mail/SnoozeDialog";
import { MobileShell } from "../mobile/MobileShell";
import { ThreadList } from "../mail/ThreadList";
import { ThreadReader } from "../mail/ThreadReader";
import { SettingsDialog } from "../settings/SettingsDialog";
import { SectionRail } from "./SectionRail";
import { GroupDialog } from "../groups/GroupDialog";
import { AssignDialog } from "../assign/Assign";
import { useWorkspaceGuard } from "../workspaces/workspaces";
import { buildCommands } from "./commands";
import { CommandPalette } from "./CommandPalette";
import { LazyCalendar, LazyCalendarDialogs } from "./LazyCalendar";
import { LazyContactDialogs, LazyContacts } from "./LazyContacts";
import { LazyReports } from "./LazyReports";
import { LazyNews } from "./LazyNews";
import { LazySpace } from "./LazySpace";
import { CaptureDialog } from "../space/CaptureDialog";
import { useSpaceAvailable } from "../space/useSpace";
import { LazySpam } from "./LazySpam";
import { LazyReceipts, LazyShipments } from "./LazyShipments";
import { useReportDigest } from "../reports/useReportDigest";
import { ShortcutsDialog } from "./ShortcutsDialog";
import { useMacMenu } from "./useMacShell";
import { searchInTitleBar } from "./WindowTitleBar";

/** Keys that scroll the open mail from the list as well. */
const SCROLL_KEYS = [" ", "PageDown", "PageUp", "Home", "End"];

function AddAccountDialog() {
  const { t } = useT();
  const open = useUi((s) => s.addAccountOpen);
  const setOpen = useUi((s) => s.setAddAccountOpen);
  const [dirty, setDirty] = useState(false);
  const [confirmingDiscard, setConfirmingDiscard] = useState(false);

  const requestClose = () => {
    if (dirty) setConfirmingDiscard(true);
    else setOpen(false);
  };

  return (
    <>
      <Dialog open={open} onClose={requestClose} title={t("nav.addAccount")}>
        <div className="px-6 pt-2 pb-6">
          <AccountSetup
            onDirtyChange={setDirty}
            onDone={(account) => {
              toast(t("toast.accountAdded", { email: account.email }), "success");
              setOpen(false);
            }}
          />
        </div>
      </Dialog>
      <ConfirmDiscardDialog
        open={confirmingDiscard}
        onKeepEditing={() => setConfirmingDiscard(false)}
        onDiscard={() => {
          setConfirmingDiscard(false);
          setOpen(false);
        }}
      />
    </>
  );
}

/** Room the rail and the card's outer gap take beside the panes. */
const CHROME_WIDTH = 64 + 12;

/**
 * Sidebar on the canvas | list and reader together in one card. The sidebar and the list are as
 * wide as the person dragged them on this device.
 */
function ProColumns() {
  const { t } = useT();
  const saved = usePaneWidths((s) => s.widths);
  const windowWidth = useWindowWidth();
  const { nav, list } = fitPanes(saved, windowWidth - CHROME_WIDTH);
  return (
    <div className="flex min-h-0 min-w-0 flex-1 pt-2 pr-3 pb-3">
      <MailboxNav workspaceSwitch className="min-h-0 shrink-0 bg-canvas" style={{ width: nav }} />
      <PaneHandle pane="nav" width={nav} label={t("layout.resizeNav")} />
      <div className="flex min-w-0 flex-1 overflow-hidden rounded-[16px] border border-hairline bg-surface">
        <ThreadList
          variant="pro"
          searchInTitleBar={searchInTitleBar}
          className="min-h-0 shrink-0 border-r border-hairline"
          style={{ width: list }}
        />
        <PaneHandle pane="list" width={list} label={t("layout.resizeList")} />
        <ThreadReader variant="pro" className="min-h-0 min-w-0 flex-1" />
      </div>
    </div>
  );
}

/** The gap between two columns; drags the left one. Takes no room of its own. */
function PaneHandle({ pane, width, label }: { pane: Pane; width: number; label: string }) {
  const setWidth = usePaneWidths((s) => s.setWidth);
  const reset = usePaneWidths((s) => s.reset);
  const { min, max } = PANE_LIMITS[pane];
  return (
    <ResizeHandle
      label={label}
      width={width}
      min={min}
      max={max}
      step={PANE_STEP}
      onResize={(next) => setWidth(pane, next)}
      onReset={() => reset(pane)}
      className="z-10 -mx-1.5"
    />
  );
}

function useWindowWidth() {
  const [width, setWidth] = useState(() => window.innerWidth);
  useEffect(() => {
    const onResize = () => setWidth(window.innerWidth);
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  }, []);
  return width;
}

export function MailShell() {
  const { t } = useT();
  useReportDigest();
  const client = useQueryClient();
  const layout = useLayout();
  const tone = useSettings((s) => s.tone);
  const theme = useSettings((s) => s.theme);
  const workspaces = useSettings((s) => s.workspaces);
  const workspaceNames = useSettings((s) => s.workspaceNames);
  const selectedThreadId = useUi((s) => s.selectedThreadId);
  const drawerOpen = useUi((s) => s.folderDrawerOpen);
  const setDrawerOpen = useUi((s) => s.setFolderDrawerOpen);
  const phone = useIsPhone();
  // The shell opens with a circle from the rail's mail icon: at start and after the app lock, never per page.
  const shell = useRef<HTMLDivElement>(null);
  const locked = useLocked();
  useEffect(() => {
    if (!locked && shell.current) revealFrom(shell.current);
  }, [locked]);
  const roomForPro = useMediaQuery(PRO_QUERY);
  // Android tablets in portrait lack the room for three columns.
  const pro = layout === "pro" && (roomForPro || !isAndroid);
  useAccounts();
  // Loaded early, so a reply opens with the right sender address and signature.
  useIdentities();
  useSignatures();
  useDomainSignatures();
  useBackendEvents();
  useSnoozeRunner();
  useWorkspaceGuard();

  // A draft that never reached the Drafts folder (offline, or UwUMail was closed) comes back.
  // The phone brings back every kept draft as its bar (MobileShell).
  useEffect(() => {
    if (phone) return;
    const saved = loadLocalDraft();
    const ui = useUi.getState();
    if (!saved || saved.savedToServer !== false || ui.compose) return;
    ui.openCompose({ mode: saved.mode, restore: saved });
    ui.setComposeMinimized(true);
  }, [phone]);

  const section = useUi((s) => s.section);
  const { data: calendarAvailable = false, isSuccess: calendarKnown } = useCalendarsAvailable();
  // No mailbox has calendars: the search that ran when the calendar opened found none, or the last
  // one was removed. Back to the mail.
  useEffect(() => {
    // Phones keep the tab and say there what is missing (MobileShell).
    if (phone || !calendarKnown || calendarAvailable || section !== "calendar") return;
    useUi.getState().setSection("mail");
    toast(t("calendar.noneFound"), "info");
  }, [phone, calendarKnown, calendarAvailable, section, t]);
  const { data: contactsAvailable = false, isSuccess: contactsKnown } = useContactsAvailable();
  // Likewise for the contacts: no address book found when they opened, or the last one went.
  useEffect(() => {
    // Phones keep the tab and say there what is missing (MobileShell).
    if (phone || !contactsKnown || contactsAvailable || section !== "contacts") return;
    useUi.getState().setSection("mail");
    toast(t("contacts.noneFound"), "info");
  }, [phone, contactsKnown, contactsAvailable, section, t]);
  const shipmentsAvailable = useShipmentsAvailable();
  // Every mailbox switched its parcels off: no parcel view any more.
  useEffect(() => {
    if (shipmentsAvailable === false && section === "shipments") useUi.getState().setSection("mail");
  }, [shipmentsAvailable, section]);
  const receiptsAvailable = useReceiptsAvailable();
  // Receipts come and go with the parcels: switched off, no receipt view any more.
  useEffect(() => {
    if (receiptsAvailable === false && section === "receipts") useUi.getState().setSection("mail");
  }, [receiptsAvailable, section]);
  const spaceAvailable = useSpaceAvailable();
  // No mailbox has Space (any more): no Space view.
  useEffect(() => {
    if (spaceAvailable === false && section === "space") useUi.getState().setSection("mail");
  }, [spaceAvailable, section]);
  const newsAvailable = useNewsAvailable();
  // The server switched News off: no News view any more.
  useEffect(() => {
    if (newsAvailable === false && section === "news") useUi.getState().setSection("mail");
  }, [newsAvailable, section]);
  const spamAvailable = useSpamAvailable();
  // No mailbox with a spam filter left (signed out of the last UwUMail server).
  useEffect(() => {
    if (spamAvailable === false && section === "spam") useUi.getState().setSection("mail");
  }, [spamAvailable, section]);
  const reportsAvailable = useReportsAvailable();
  // No mailbox collects its reports any more: no report overview either.
  useEffect(() => {
    if (reportsAvailable === false && section === "reports") useUi.getState().setSection("mail");
  }, [reportsAvailable, section]);
  // Titles depend on tone, theme, layout and the workspaces, so rebuild when they change.
  const commands = useMemo(
    () =>
      buildCommands(client, t, {
        calendar: calendarAvailable,
        contacts: contactsAvailable,
        shipments: shipmentsAvailable,
        receipts: receiptsAvailable,
        reports: reportsAvailable,
      }),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [
      client,
      t,
      layout,
      tone,
      theme,
      selectedThreadId,
      workspaces,
      workspaceNames,
      calendarAvailable,
      contactsAvailable,
      shipmentsAvailable,
      receiptsAvailable,
      reportsAvailable,
    ],
  );

  // macOS: the same commands in the menu bar.
  useMacMenu(commands);

  const hotkeys = useMemo(() => {
    const map: HotkeyMap = {
      "mod+k": () => useUi.getState().setPaletteOpen(true),
      // The simple layout only hides the list while a mail is open, so j/k step through it there too.
      j: () => useUi.getState().selectRelative(1),
      k: () => useUi.getState().selectRelative(-1),
      Escape: () => {
        const ui = useUi.getState();
        if (ui.folderDrawerOpen) ui.setFolderDrawerOpen(false);
        else if (ui.checkedThreadIds.length > 0) ui.setCheckedThreadIds([]);
        else if (ui.selectedThreadId) ui.selectThread(null);
      },
    };
    for (const command of commands) {
      for (const key of command.keys ?? []) map[key] = () => void command.run();
    }
    // The phone keeps its own gestures and selection; these belong to the list and reader side by side.
    if (phone) {
      delete map["mod+a"];
    } else {
      // Always the mail above or below, also while reading; with Shift they tick a range instead.
      map.ArrowDown = (event) => {
        const ui = useUi.getState();
        if (event.shiftKey) ui.extendSelection(1);
        else ui.selectRelative(1);
      };
      map.ArrowUp = (event) => {
        const ui = useUi.getState();
        if (event.shiftKey) ui.extendSelection(-1);
        else ui.selectRelative(-1);
      };
      // Ticks what the list has loaded, unless the user means the text in a field or the mail.
      map["mod+a"] = (event) => {
        const ui = useUi.getState();
        if (wantsTextSelectAll(event) || ui.visibleThreadIds.length === 0) return false;
        ui.checkAllVisible();
      };
      for (const key of SCROLL_KEYS) map[key] = scrollReader;
    }
    return map;
  }, [commands, phone]);
  // The calendar and the contacts bring their own keys.
  useHotkeys(hotkeys, { enabled: section === "mail", repeat: ["j", "k", "ArrowDown", "ArrowUp", ...SCROLL_KEYS] });

  return (
    <div ref={shell} className="flex h-full flex-col">
      {backend().kind === "demo" && (
        <p className="shrink-0 bg-accent-tint py-1 text-center text-[12px] font-semibold text-accent-ink">
          {t("status.demo")}
        </p>
      )}

      {phone ? (
        <MobileShell />
      ) : (
        <div className="flex min-h-0 flex-1">
          <SectionRail />
          <div key={section} className="uwu-page flex min-h-0 min-w-0 flex-1">
            {section === "calendar" ? (
              <LazyCalendar />
            ) : section === "contacts" ? (
              <LazyContacts />
            ) : section === "shipments" ? (
              <LazyShipments />
            ) : section === "receipts" ? (
              <LazyReceipts />
            ) : section === "news" ? (
              <LazyNews />
            ) : section === "space" ? (
              <LazySpace />
            ) : section === "reports" ? (
              <LazyReports />
            ) : section === "spam" ? (
              <LazySpam />
            ) : pro ? (
              <ProColumns />
            ) : (
              <div className="relative flex min-h-0 min-w-0 flex-1 gap-3 py-2 pr-3 pb-3">
                <ThreadList
                  variant="simple"
                  searchInTitleBar={searchInTitleBar}
                  className={clsx(
                    "rounded-[22px] border border-hairline",
                    selectedThreadId
                      ? "hidden w-[380px] shrink-0 lg:flex"
                      : "w-full max-w-[560px] shrink-0 max-lg:max-w-none",
                  )}
                />
                <ThreadReader
                  variant="simple"
                  className={clsx(
                    "min-w-0 flex-1 overflow-hidden rounded-[22px] border border-hairline",
                    !selectedThreadId && "max-lg:hidden",
                  )}
                />

                {drawerOpen && (
                  <div className="absolute inset-0 z-30 flex" role="presentation">
                    <button
                      type="button"
                      aria-label={t("common.close")}
                      onClick={() => setDrawerOpen(false)}
                      className="absolute inset-0 animate-fade bg-[var(--uwu-backdrop)]"
                    />
                    <MailboxNav className="relative w-[280px] animate-slide-up rounded-r-[22px] bg-surface shadow-float" />
                  </div>
                )}
              </div>
            )}
          </div>
        </div>
      )}

      {/* The iPhone sheet lives in the mobile shell. */}
      {!(phone && isIos) && <Composer />}
      {/* Phones have their settings tab instead. */}
      {!phone && <SettingsDialog />}
      <LazyContactDialogs />
      <LazyCalendarDialogs />
      <AddAccountDialog />
      <CommandPalette commands={commands} />
      <ShortcutsDialog />
      <CaptureDialog />
      <MoveDialog />
      <SnoozeDialog />
      <LabelPicker />
      <RecognizeParcelDialogs />
      <GroupDialog />
      <AssignDialog />
      <ApprovalsDialog />
    </div>
  );
}
