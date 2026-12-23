import {
  Button,
  currentDeviceKind,
  EmptyState,
  GroupedList,
  ICONS,
  ListRow,
  ListSection,
  MobileShell as Shell,
  NavButton,
  Screen,
  SearchBar,
  Sheet,
  TabBar,
  type MobilePlatform,
  type TabItem,
} from "@uwusuite/design";
import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useMemo, useState, type ReactNode } from "react";
import type { MailboxView } from "@/backend/types";
import { Avatar } from "@/components/ui/Avatar";
import { ConfirmDiscardDialog } from "@/components/ui/ConfirmDiscardDialog";
import { MobileToaster } from "@/components/ui/Toaster";
import { useT } from "@/i18n";
import { accountLabel } from "@/lib/accountLabel";
import { useBackLayer } from "@/lib/backStack";
import { isAndroid, isIos } from "@/lib/device";
import { useFolders, useVisibleAccounts } from "@/lib/queries";
import { useUi, type AppSection } from "@/state/ui";
import { Composer } from "../compose/Composer";
import { loadLocalDraft } from "../compose/localDraft";
import { reopenSavedDraft } from "../compose/openDraft";
import { useCalendarsAvailable } from "../calendar/useCalendarData";
import { useContactsAvailable } from "../contacts/useContactsData";
import { LazyCalendar } from "../shell/LazyCalendar";
import { LazyContacts } from "../shell/LazyContacts";
import { LazyReports } from "../shell/LazyReports";
import { LazyNews } from "../shell/LazyNews";
import { LazySpace } from "../shell/LazySpace";
import { LazyReceipts, LazyShipments } from "../shell/LazyShipments";
import { SECTIONS, useAvailableSections } from "../shell/AppSwitch";
import { LazySpam } from "../shell/LazySpam";
import { MobileList } from "./MobileList";
import { MobileMailboxes } from "./MobileMailboxes";
import { MobileReader } from "./MobileReader";
import { MobileSettings } from "./MobileSettings";
import { TabHeadContext } from "./TabScreen";

type Tab = AppSection | "settings";

const platform: MobilePlatform = isAndroid ? "android" : "ios";
// In a desktop browser (development, the demo) the package would see no phone: pin it then.
// On a real phone the shell detects it itself and follows the keyboard.
const pinnedKind = currentDeviceKind() === "desktop" ? (isAndroid ? "phone-android" : "phone-ios") : undefined;

/** The account avatar: top left on the iPhone, at the end of the search bar on Android. */
function AccountButton({ onClick }: { onClick: () => void }) {
  const { t } = useT();
  const { accounts } = useVisibleAccounts();
  const first = accounts[0];
  return (
    <NavButton
      label={t("nav.accounts")}
      // With a picture instead of an icon the button would have no name for VoiceOver.
      aria-label={t("nav.accounts")}
      platform={platform}
      onClick={onClick}
      // Fixed 44-px circle: without an icon NavButton sets data-label (width: auto), which shrank it to a tall capsule.
      className="size-11! overflow-hidden p-0!"
    >
      {first ? <Avatar address={{ name: first.displayName || first.name, email: first.email }} size="md" /> : undefined}
    </NavButton>
  );
}

/** The account switcher behind the avatar: each mailbox's inbox, and a new one. */
function AccountSheet({
  open,
  onClose,
  onOpen,
  onSettings,
  children,
}: {
  open: boolean;
  onClose: () => void;
  onOpen: (view: MailboxView) => void;
  /** The iPhone has no settings tab: they open from here. */
  onSettings?: () => void;
  /** The open tab's own rows (Space: which mailbox's Space). */
  children?: ReactNode;
}) {
  const { t } = useT();
  const { accounts } = useVisibleAccounts();
  const { data: folders = [] } = useFolders();
  const setAddAccountOpen = useUi((s) => s.setAddAccountOpen);
  const openSettings = useUi((s) => s.openSettings);
  return (
    <Sheet
      open={open}
      onClose={onClose}
      title={t("nav.accounts")}
      leading={<NavButton label={t("common.close")} icon={ICONS.close} platform={platform} onClick={onClose} />}
      detents={["medium", "large"]}
      platform={platform}
    >
      <GroupedList platform={platform}>
        {children}
        <ListSection>
          {accounts
            .filter((account) => !account.parentId)
            .map((account) => {
              const inbox = folders.find((f) => f.accountId === account.id && f.role === "inbox");
              return (
                <ListRow
                  key={account.id}
                  icon={
                    <Avatar address={{ name: account.displayName || account.name, email: account.email }} size="sm" />
                  }
                  title={accountLabel(account)}
                  subtitle={account.email !== accountLabel(account) ? account.email : undefined}
                  disabled={!inbox}
                  onClick={() => {
                    onClose();
                    if (inbox) onOpen({ kind: "folder", accountId: account.id, folderId: inbox.id });
                  }}
                />
              );
            })}
        </ListSection>
        <ListSection>
          {onSettings && (
            <ListRow
              icon={ICONS.settings}
              iconTone="neutral"
              title={t("nav.settings")}
              onClick={() => {
                onClose();
                onSettings();
              }}
            />
          )}
          <ListRow
            icon={ICONS.account}
            iconTone="neutral"
            title={t("settings.accounts")}
            onClick={() => {
              onClose();
              openSettings("accounts");
            }}
          />
          {/* The app lock (Face ID or code, off unless switched on) is one tap away. */}
          <ListRow
            icon={ICONS.locked}
            iconTone="neutral"
            title={t("settings.security")}
            onClick={() => {
              onClose();
              openSettings("security");
            }}
          />
          <ListRow
            tone="accent"
            title={t("nav.addAccount")}
            onClick={() => {
              onClose();
              setAddAccountOpen(true);
            }}
          />
        </ListSection>
      </GroupedList>
    </Sheet>
  );
}

/** Calendar or contacts without any mailbox offering them: what's missing and where to add it. */
function Unavailable({ kind }: { kind: "calendar" | "contacts" }) {
  const { t } = useT();
  const openSettings = useUi((s) => s.openSettings);
  const client = useQueryClient();
  // The answer is kept for good (staleTime Infinity) and nothing else asks while this shows: ask once
  // more, so a server that couldn't be reached at the start doesn't hide the tab until a restart.
  useEffect(() => {
    void client.invalidateQueries({ queryKey: [kind === "calendar" ? "calendarsAvailable" : "contactsAvailable"] });
  }, [client, kind]);
  return (
    <Screen title={t(`nav.section.${kind}`)} largeTitle platform={platform}>
      <EmptyState
        title={t(`mobile.unavailable.${kind}`)}
        body={t(`${kind}.noneFound`)}
        action={
          <Button variant="primary" icon={ICONS.account} onClick={() => openSettings("accounts")}>
            {t("mobile.unavailable.open")}
          </Button>
        }
      />
    </Screen>
  );
}

/**
 * UwUMail on a phone: tabs for mail, calendar, contacts, parcels and (on Android) the settings; on
 * the iPhone the settings open from the account avatar, so the tab names fit. The mail tab starts with
 * the mailbox overview and pushes the list and the conversation on top of it; there is no drawer.
 */
export function MobileShell() {
  const { t } = useT();
  const section = useUi((s) => s.section);
  const setSection = useUi((s) => s.setSection);
  const setView = useUi((s) => s.setView);
  const search = useUi((s) => s.search);
  const setSearch = useUi((s) => s.setSearch);
  const selectedThreadId = useUi((s) => s.selectedThreadId);
  const selectThread = useUi((s) => s.selectThread);
  const settingsOpen = useUi((s) => s.settingsOpen);
  const closeSettings = useUi((s) => s.closeSettings);
  const addAccountOpen = useUi((s) => s.addAccountOpen);
  const available = useAvailableSections();
  // Known to be missing (not merely loading): the tab stays and says what to set up.
  const calendars = useCalendarsAvailable();
  const contacts = useContactsAvailable();
  const onSettingsTab = useUi((s) => s.settingsListOpen);
  const setOnSettingsTab = useUi((s) => s.setSettingsListOpen);
  // Opens on the inbox, with the overview one step back.
  const [listOpen, setListOpen] = useState(true);
  const [searching, setSearching] = useState(false);
  const [draft, setDraft] = useState(search);
  const [accountsOpen, setAccountsOpen] = useState(false);
  const [leavingTo, setLeavingTo] = useState<Tab | null>(null);
  // The current tab's segments portal into the slot above the tab bar (TabScreen).
  const [segments, setSegments] = useState(false);
  const [slot, setSlot] = useState<HTMLElement | null>(null);
  const [accountRows, setAccountRows] = useState<ReactNode>(null);

  const tab: Tab = settingsOpen !== null || onSettingsTab ? "settings" : section;

  // The reader only shows over the mail: elsewhere (a parcel or contact opened from a mail) the
  // selection stays for the way back, but the tab bar and back gesture belong to that screen.
  const readerOpen = tab === "mail" && selectedThreadId !== null;
  useBackLayer(readerOpen, () => selectThread(null));
  useBackLayer(addAccountOpen, () => useUi.getState().setAddAccountOpen(false));
  useBackLayer(accountsOpen, () => setAccountsOpen(false));
  useBackLayer(tab === "mail" && listOpen && selectedThreadId === null && !searching, () => setListOpen(false));

  // Android: the search bar replaces the app bar after the tap; the keyboard comes with it.
  // shortcut: SearchBar has no autoFocus prop, so it is found by its class; move into Design when it gets one.
  useEffect(() => {
    if (platform === "android" && searching)
      document.querySelector<HTMLInputElement>(".uwu-searchbar input[type=search]")?.focus();
  }, [searching]);

  useEffect(() => {
    const timer = setTimeout(() => setSearch(draft), 180);
    return () => clearTimeout(timer);
  }, [draft, setSearch]);

  // A draft Android didn't let us finish comes back as the bar above the write button.
  useEffect(() => {
    const saved = loadLocalDraft();
    const ui = useUi.getState();
    if (!saved || ui.compose) return;
    if (saved.messageId) {
      // Only its id was kept: the draft itself comes back from the Drafts folder.
      void reopenSavedDraft(saved.messageId);
      return;
    }
    ui.openCompose({ mode: saved.mode, restore: saved });
    ui.setComposeMinimized(true);
  }, []);

  const tabs: TabItem<Tab>[] = [
    // Calendar and contacts are always there, so the bar doesn't change under the thumb.
    // Receipts have no tab of their own: they open from the parcels (three to five tabs); the spam
    // filter is a page of the settings.
    ...SECTIONS.filter(
      ({ id }) =>
        id !== "receipts" &&
        id !== "spam" &&
        (!["shipments", "news", "space", "reports"].includes(id) || available.includes(id)),
    ).map(({ id, icon }) => ({
      id: id as Tab,
      icon,
      label: t(`nav.section.${id}`),
    })),
    ...(platform === "ios" ? [] : [{ id: "settings" as Tab, icon: ICONS.settings, label: t("mobile.more") }]),
  ];
  const closeSettingsTab = () => {
    setOnSettingsTab(false);
    if (settingsOpen !== null) closeSettings();
  };
  const changeTab = (next: Tab) => {
    if (next === "settings") {
      setOnSettingsTab(true);
      return;
    }
    // A half-filled settings form isn't thrown away by a tap on another tab without asking.
    if (settingsOpen !== null && useUi.getState().settingsFormDirty) {
      setLeavingTo(next);
      return;
    }
    if (settingsOpen !== null) closeSettings();
    // Tapping the mail tab again goes back to the overview.
    if (next === "mail" && tab === "mail") setListOpen(false);
    setSection(next);
  };
  const openView = (view: MailboxView) => {
    setView(view);
    if (settingsOpen !== null) closeSettings();
    setSection("mail");
    setListOpen(true);
  };
  const startSearch = (open: boolean) => {
    setSearching(open);
    if (open) {
      setListOpen(true);
    } else {
      setDraft("");
    }
  };
  // Search is a mode (on Android it replaces the app bar): Back closes it before leaving the app.
  useBackLayer(searching, () => startSearch(false));

  const avatar = <AccountButton onClick={() => setAccountsOpen(true)} />;
  const head = useMemo(
    () => ({ avatar, slot, setSegments, setAccountRows, closeAccounts: () => setAccountsOpen(false) }),
    [slot], // eslint-disable-line react-hooks/exhaustive-deps
  );

  // Search starts top right on both platforms; the field then sits at the bottom (iPhone) or on top (Android).
  const searchButton = (
    <NavButton icon={ICONS.search} label={t("list.search")} platform={platform} onClick={() => startSearch(true)} />
  );
  const androidSearch =
    platform === "android" && searching ? (
      <SearchBar
        value={draft}
        onChange={setDraft}
        placeholder={t("list.search")}
        leading={
          <NavButton
            icon={ICONS.back}
            label={t("common.close")}
            platform={platform}
            onClick={() => startSearch(false)}
          />
        }
      />
    ) : undefined;

  return (
    <Shell kind={pinnedKind} className="h-full">
      <TabHeadContext.Provider value={head}>
        {tab === "settings" ? (
          <MobileSettings platform={platform} onDone={platform === "ios" ? closeSettingsTab : undefined} />
        ) : tab === "calendar" ? (
          calendars.isSuccess && !calendars.data ? (
            <Unavailable kind="calendar" />
          ) : (
            <LazyCalendar />
          )
        ) : tab === "contacts" ? (
          contacts.isSuccess && !contacts.data ? (
            <Unavailable kind="contacts" />
          ) : (
            <LazyContacts />
          )
        ) : tab === "shipments" ? (
          <LazyShipments />
        ) : tab === "receipts" ? (
          <LazyReceipts />
        ) : tab === "news" ? (
          <LazyNews />
        ) : tab === "space" ? (
          <LazySpace />
        ) : tab === "reports" ? (
          <LazyReports />
        ) : tab === "spam" ? (
          <LazySpam />
        ) : (
          <>
            {listOpen ? (
              <MobileList
                platform={platform}
                onBack={() => setListOpen(false)}
                searchBar={androidSearch}
                searchButton={searching ? undefined : searchButton}
                account={avatar}
              />
            ) : (
              <MobileMailboxes
                platform={platform}
                leading={avatar}
                trailing={
                  <>
                    {searchButton}
                    {/* Android has the FAB for writing. */}
                    {platform === "ios" && (
                      <NavButton
                        icon={ICONS.compose}
                        label={t("nav.compose")}
                        platform={platform}
                        onClick={() => useUi.getState().openCompose({ mode: "new" })}
                      />
                    )}
                  </>
                }
                onOpen={openView}
              />
            )}
            {readerOpen && (
              <div className="absolute inset-0 z-30 animate-[uwu-screen-in_220ms_cubic-bezier(0.2,0.9,0.3,1)]">
                <MobileReader key={selectedThreadId} threadId={selectedThreadId} />
              </div>
            )}
          </>
        )}

        {!readerOpen && (
          <TabBar
            tabs={tabs}
            value={tab === "receipts" ? "shipments" : tab}
            onChange={changeTab}
            platform={platform}
            label={t("nav.apps")}
            above={segments ? <div ref={setSlot} className="contents" /> : undefined}
            // Only the open field: the button to start it is top right (NavBar), not beside the bar.
            search={
              tab === "mail" && searching
                ? {
                    open: true,
                    onOpenChange: startSearch,
                    value: draft,
                    onChange: setDraft,
                    placeholder: t("list.search"),
                  }
                : undefined
            }
          />
        )}
        <AccountSheet
          open={accountsOpen}
          onClose={() => setAccountsOpen(false)}
          onOpen={openView}
          onSettings={platform === "ios" ? () => setOnSettingsTab(true) : undefined}
        >
          {accountRows}
        </AccountSheet>
        <ConfirmDiscardDialog
          open={leavingTo !== null}
          onKeepEditing={() => setLeavingTo(null)}
          onDiscard={() => {
            closeSettings();
            if (leavingTo) changeTab(leavingTo);
            setLeavingTo(null);
          }}
        />
        {isIos && <Composer />}
        <MobileToaster platform={platform} />
      </TabHeadContext.Provider>
    </Shell>
  );
}
