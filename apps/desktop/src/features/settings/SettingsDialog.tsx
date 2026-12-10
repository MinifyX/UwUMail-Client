import clsx from "clsx";
import { Button, Icon, IconButton, type IconProps, ICONS, Segmented, Select, Toggle } from "@uwusuite/design";
import { AssistantSettings } from "../assist/settings/AssistantSettings";
import { LabelsSettings } from "../labels/LabelsSettings";
import { useAssistScopes } from "../assist/useAssist";
import { lazy, Suspense, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import pkg from "../../../package.json";
import { backend } from "@/backend/backend";
import { mobile, nativeAndroid, nativeIos, nativeMobile } from "@/backend/mobile";
import type { Account, Protocol } from "@/backend/types";
import { ConfirmDiscardDialog } from "@/components/ui/ConfirmDiscardDialog";
import { Dialog } from "@/components/ui/Dialog";
import { LogoSymbol } from "@/components/ui/Logo";
import { UUMailWordmark } from "@/components/ui/UUMailMark";
import { i18n, useT } from "@/i18n";
import { useIsPhone } from "@/lib/device";
import { openLinkNow } from "@/state/links";
import { useAccounts } from "@/lib/queries";
import { isDomainEntry, sortEntries } from "@/lib/trustedSenders";
import { workspaceOf } from "@/lib/workspaces";
import { accountLabel } from "@/lib/accountLabel";
import { PrivacyProxy } from "./PrivacyProxy";
import { BrowserCommand } from "./BrowserCommand";
import { MacIntegration } from "./MacIntegration";
import { NotificationSettings } from "./NotificationSettings";
import { useUpdatesInApp } from "@/lib/distribution";
import { confirmIdentity } from "@/state/lock";
import {
  layoutChoice,
  NYU_ANIMATIONS,
  useSettings,
  type LanguageSetting,
  type LockAfter,
  type OfflineDays,
  type SwipeAction,
} from "@/state/settings";
import { toast } from "@/state/toasts";
import { usePasswordPrompt } from "@/features/accounts/PasswordPrompt";
import { useMailRulesAccounts } from "../rules/useMailRules";
import { nestAccounts, takesSharedMailboxes, useSharedMailboxes } from "@/state/sharedMailboxes";
import { accountAddress, hiddenFromUnified } from "@/lib/arrangement";
import { moveAccount, setHiddenFromUnified, topLevel } from "@/state/arrangement";
import { searchSharedMailboxes } from "../accounts/SharedMailboxDialogs";
import { signInAgain, UumailSignInAgainHint } from "../accounts/SignInAgain";
import { AccountName } from "./AccountName";
import { AccountCalendar } from "./AccountCalendar";
import { AccountContacts } from "./AccountContacts";
import { AccountShipments } from "./AccountShipments";
import { BlockedSenders } from "./BlockedSenders";
import { LinkSettings } from "./LinkSettings";
import { SettingsSyncRow } from "./SettingsSync";
import { Row } from "./Row";
import { MaskedSettings, ProfileSettings, useServerAccounts } from "./ServerAccountSettings";
import { PUSH_STATUS_KEY, UnifiedPush } from "./UnifiedPush";
import { Writing } from "./Writing";
import { useUi, type SettingsSection } from "@/state/ui";
import { FontPicker, SenderFontsSetting } from "./FontPicker";
import { WorkspacePicker, WorkspaceSettings } from "../workspaces/WorkspaceSettings";
import { PgpKeySettings } from "./PgpKeySettings";
import { VacationSettings } from "./VacationSettings";

const PROTOCOL_NAMES: Record<Protocol, string> = { imap: "IMAP", jmap: "JMAP" };

const SECTIONS: { id: SettingsSection; icon: IconProps["icon"]; phoneOnly?: boolean; desktopOnly?: boolean }[] = [
  { id: "appearance", icon: ICONS.appearance },
  { id: "mail", icon: ICONS.mail },
  { id: "compose", icon: ICONS.compose },
  { id: "profile", icon: ICONS.profile },
  { id: "rules", icon: ICONS.rules },
  { id: "vacation", icon: ICONS.travelMode },
  { id: "masked", icon: ICONS.maskedAddress },
  { id: "labels", icon: ICONS.labels },
  { id: "assistant", icon: ICONS.ai },
  { id: "security", icon: ICONS.locked, phoneOnly: true },
  { id: "localFolders", icon: ICONS.computer, desktopOnly: true },
  { id: "pgp", icon: ICONS.locked },
  { id: "accounts", icon: ICONS.account },
  { id: "about", icon: ICONS.info },
];

// The rules editor loads when the section is first opened.
const MailRules = lazy(() => import("../rules/MailRules").then((module) => ({ default: module.MailRules })));
const LocalFoldersSettings = lazy(() =>
  import("./LocalFoldersSettings").then((module) => ({ default: module.LocalFoldersSettings })),
);
const FeedAccountCard = lazy(() =>
  import("../feeds/FeedAccountCard").then((module) => ({ default: module.FeedAccountCard })),
);

function Appearance() {
  const { t } = useT();
  const settings = useSettings();
  return (
    <>
      {layoutChoice && (
        <Row label={t("settings.layout")} description={t(`layout.${settings.layout}.desc`)}>
          <Segmented
            label={t("settings.layout")}
            value={settings.layout}
            onChange={(layout) => settings.update({ layout })}
            options={[
              { value: "simple", label: t("layout.simple.name") },
              { value: "pro", label: t("layout.pro.name") },
            ]}
          />
        </Row>
      )}
      <Row label={t("settings.listDensity")} description={t("settings.listDensityDesc")}>
        <Segmented
          label={t("settings.listDensity")}
          value={settings.listDensity}
          onChange={(listDensity) => settings.update({ listDensity })}
          options={[
            { value: "relaxed", label: t("density.relaxed") },
            { value: "compact", label: t("density.compact") },
          ]}
        />
      </Row>
      <Row label={t("settings.theme")}>
        <Segmented
          label={t("settings.theme")}
          value={settings.theme}
          onChange={(theme) => settings.update({ theme })}
          options={[
            { value: "system", label: t("theme.system") },
            { value: "light", label: t("theme.light") },
            { value: "dark", label: t("theme.dark") },
          ]}
        />
      </Row>
      <Row label={t("settings.contrast")} description={t("settings.contrastDesc")}>
        <Segmented
          label={t("settings.contrast")}
          value={settings.contrast}
          onChange={(contrast) => settings.update({ contrast })}
          options={[
            { value: "system", label: t("contrast.system") },
            { value: "normal", label: t("contrast.normal") },
            { value: "high", label: t("contrast.high") },
          ]}
        />
      </Row>
      <FontPicker />
      <Row label={t("settings.motion")} description={t("settings.motionDesc")}>
        <Segmented
          label={t("settings.motion")}
          value={settings.motion}
          onChange={(motion) => settings.update({ motion })}
          options={[
            { value: "system", label: t("motion.system") },
            { value: "on", label: t("motion.on") },
            { value: "off", label: t("motion.off") },
          ]}
        />
      </Row>
      <Row label={t("settings.nyuAnimations")} description={t("settings.nyuAnimationsDesc")}>
        <Segmented
          label={t("settings.nyuAnimations")}
          value={settings.nyuAnimations}
          onChange={(nyuAnimations) => settings.update({ nyuAnimations })}
          options={NYU_ANIMATIONS.map((value) => ({ value, label: t(`nyuAnimations.${value}`) }))}
        />
      </Row>
      <Row label={t("settings.showSections")} description={t("settings.showSectionsDesc")}>
        <div className="flex flex-wrap gap-4">
          {(
            [
              ["showCalendar", "settings.showCalendar"],
              ["showContacts", "settings.showContacts"],
              ["showShipments", "settings.showShipments"],
              ["showFeeds", "settings.showFeeds"],
            ] as const
          ).map(([key, label]) => (
            <Toggle
              key={key}
              checked={settings[key]}
              onChange={(value) => settings.update({ [key]: value })}
              label={t(label)}
            />
          ))}
        </div>
      </Row>
      <Row
        label={t("settings.tone")}
        description={t("tone.sample", { text: i18n.getFixedT(null, settings.tone)("toast.sent") })}
      >
        <Segmented
          label={t("settings.tone")}
          value={settings.tone}
          onChange={(tone) => settings.update({ tone })}
          options={[
            { value: "playful", label: t("tone.playful.name") },
            { value: "neutral", label: t("tone.neutral.name") },
          ]}
        />
      </Row>
      <Row label={t("settings.language")}>
        <Select
          aria-label={t("settings.language")}
          value={settings.language}
          onChange={(event) => settings.update({ language: event.target.value as LanguageSetting })}
          className="max-w-[240px]"
        >
          <option value="system">{t("language.system")}</option>
          <option value="de">{t("language.de")}</option>
          <option value="en">{t("language.en")}</option>
          <option value="zh-CN">简体中文</option>
          <option value="zh-TW">繁體中文</option>
        </Select>
      </Row>
    </>
  );
}

function TrustedSenders() {
  const { t } = useT();
  const trusted = useSettings((s) => s.trustedSenders);
  const remoteImages = useSettings((s) => s.remoteImages);
  const untrustSenders = useSettings((s) => s.untrustSenders);
  const entries = sortEntries(trusted);

  return (
    <Row label={t("settings.trustedSenders")} description={t("settings.trustedSendersDesc")}>
      {remoteImages === "always" && entries.length > 0 && (
        <p className="text-[12.5px] text-warning-ink">{t("settings.trustedSendersInactive")}</p>
      )}
      {entries.length === 0 ? (
        <p className="rounded-2xl border border-dashed border-line px-4 py-3 text-[13px] text-muted">
          {t("settings.trustedSendersEmpty")}
        </p>
      ) : (
        <ul
          className={clsx(
            "flex max-h-56 flex-col overflow-y-auto rounded-2xl border border-hairline p-1",
            remoteImages === "always" && "opacity-60",
          )}
        >
          {entries.map((entry) => (
            <li key={entry} className="flex items-center gap-3 rounded-xl py-1 pr-1 pl-3 hover:bg-elevated">
              <Icon icon={ICONS.image} className="shrink-0 text-faint" />
              <span className="selectable min-w-0 flex-1 truncate text-[13.5px]">
                {isDomainEntry(entry) ? (
                  <>
                    <span className="text-muted">@</span>
                    <span className="font-semibold">{entry.slice(1)}</span>
                  </>
                ) : (
                  entry
                )}
              </span>
              <IconButton
                icon={ICONS.close}
                size="sm"
                label={t("settings.untrustSender", { sender: entry })}
                onClick={() => untrustSenders([entry])}
              />
            </li>
          ))}
        </ul>
      )}
    </Row>
  );
}

const SWIPE_ACTIONS: SwipeAction[] = ["read", "archive", "spam", "trash", "flag", "snooze", "none"];

function SwipeSelect({ value, onChange }: { value: SwipeAction; onChange: (value: SwipeAction) => void }) {
  const { t } = useT();
  return (
    <Select value={value} onChange={(event) => onChange(event.target.value as SwipeAction)} className="max-w-[240px]">
      {SWIPE_ACTIONS.map((action) => (
        <option key={action} value={action}>
          {t(`mobile.swipe.${action}`)}
        </option>
      ))}
    </Select>
  );
}

const LOCK_AFTER: LockAfter[] = [0, 1, 5, 15];

function Security() {
  const { t } = useT();
  const appLock = useSettings((s) => s.appLock);
  const appLockAfter = useSettings((s) => s.appLockAfter);
  const update = useSettings((s) => s.update);
  return (
    <>
      <div className="border-b border-hairline py-4">
        <Toggle
          checked={appLock}
          onChange={async (enabled) => {
            if (enabled && !(await mobile.canLock())) return toast(t("settings.appLockUnavailable"), "error");
            // Turning it on proves the phone can unlock; turning it off needs the same proof as getting past it.
            if (await confirmIdentity(t("mobile.lock.reason"), t("mobile.lock.prompt"))) update({ appLock: enabled });
          }}
          label={t("settings.appLock")}
          description={t("settings.appLockDesc")}
        />
      </div>
      {appLock && (
        <Row label={t("settings.appLockAfter")}>
          <Segmented
            label={t("settings.appLockAfter")}
            value={String(appLockAfter)}
            onChange={async (value) => {
              const minutes = Number(value) as LockAfter;
              // A longer wait weakens the lock, so it's confirmed like turning it off.
              if (
                minutes > appLockAfter &&
                !(await confirmIdentity(t("mobile.lock.reason"), t("mobile.lock.prompt")))
              ) {
                return;
              }
              update({ appLockAfter: minutes });
            }}
            options={LOCK_AFTER.map((minutes) => ({
              value: String(minutes),
              label: minutes === 0 ? t("settings.lockNow") : t("settings.lockMinutes", { count: minutes }),
            }))}
          />
        </Row>
      )}
    </>
  );
}

function Reading() {
  const { t } = useT();
  const settings = useSettings();
  const phone = useIsPhone();
  const client = useQueryClient();
  // Shared with the UnifiedPush setting: whether UUMail still keeps its lasting notification.
  const { data: pushStatus } = useQuery({
    queryKey: PUSH_STATUS_KEY,
    queryFn: () => mobile.pushStatus(),
    enabled: nativeAndroid,
  });
  return (
    <>
      <div className="border-b border-hairline py-4">
        <Toggle
          checked={settings.conversations}
          onChange={(conversations) => settings.update({ conversations })}
          label={t("settings.conversations")}
          description={t("settings.conversationsDesc")}
        />
      </div>
      <Row label={t("settings.remoteImages")} description={t("settings.remoteImagesDesc")}>
        <Segmented
          label={t("settings.remoteImages")}
          value={settings.remoteImages}
          onChange={(remoteImages) => settings.update({ remoteImages })}
          options={[
            { value: "ask", label: t("settings.remoteAsk") },
            { value: "always", label: t("settings.remoteAlways") },
          ]}
        />
      </Row>
      <TrustedSenders />
      <BlockedSenders />
      <LinkSettings />
      <SenderFontsSetting />
      <Row label={t("settings.mailAppearance")} description={t("settings.mailAppearanceDesc")}>
        <Segmented
          label={t("settings.mailAppearance")}
          value={settings.mailAppearance}
          onChange={(mailAppearance) => settings.update({ mailAppearance })}
          options={[
            { value: "auto", label: t("settings.mailAppearanceAuto") },
            { value: "light", label: t("settings.mailAppearanceLight") },
            { value: "dark", label: t("settings.mailAppearanceDark") },
          ]}
        />
        {Object.keys(settings.senderAppearance).length > 0 && (
          <Button
            size="sm"
            variant="ghost"
            className="self-start"
            onClick={() => {
              settings.forgetAppearances();
              toast(t("settings.appearancesForgotten"), "success");
            }}
          >
            {t("settings.forgetAppearances", { count: Object.keys(settings.senderAppearance).length })}
          </Button>
        )}
      </Row>
      <div className="border-b border-hairline py-4">
        <Toggle
          checked={settings.darkImages}
          onChange={(darkImages) => settings.update({ darkImages })}
          label={t("settings.darkImages")}
          description={t("settings.darkImagesDesc")}
        />
      </div>
      <div className="flex flex-col gap-2 border-b border-hairline py-4">
        <Toggle
          checked={settings.senderPictures}
          onChange={(senderPictures) => settings.update({ senderPictures })}
          label={t("settings.senderPictures")}
          description={t("settings.senderPicturesDesc")}
        />
        <Button
          size="sm"
          variant="ghost"
          className="self-start"
          onClick={() => {
            void backend()
              .clearSenderPictures()
              .then(() => {
                client.removeQueries({ queryKey: ["senderPicture"] });
                toast(t("settings.senderPicturesCleared"), "success");
              });
          }}
        >
          {t("settings.clearSenderPictures")}
        </Button>
      </div>
      <div className="border-b border-hairline py-4">
        <Toggle
          checked={settings.detectEvents}
          onChange={(detectEvents) => settings.update({ detectEvents })}
          label={t("settings.detectEvents")}
          description={t("settings.detectEventsDesc")}
        />
      </div>
      <PrivacyProxy />
      {!nativeMobile && <BrowserCommand />}
      {phone && (
        <Row label={t("settings.swipeRight")} description={t("settings.swipeDesc")}>
          <SwipeSelect value={settings.swipeRight} onChange={(swipeRight) => settings.update({ swipeRight })} />
          <p className="pt-1 text-sm font-semibold">{t("settings.swipeLeft")}</p>
          <SwipeSelect value={settings.swipeLeft} onChange={(swipeLeft) => settings.update({ swipeLeft })} />
        </Row>
      )}
      {nativeMobile && (
        <Row label={t("settings.offlineDays")} description={t("settings.offlineDaysDesc")}>
          <Segmented
            label={t("settings.offlineDays")}
            value={String(settings.offlineDays)}
            onChange={(value) => settings.update({ offlineDays: Number(value) as OfflineDays })}
            options={[
              { value: "30", label: t("settings.offlineDays30") },
              { value: "90", label: t("settings.offlineDays90") },
              { value: "365", label: t("settings.offlineDaysYear") },
              { value: "0", label: t("settings.offlineDaysAll") },
            ]}
          />
        </Row>
      )}
      <MacIntegration />
      {/* iOS has nothing to switch here: it decides by itself when a resting app may look for mail. */}
      {!nativeIos && (
        <div className="flex flex-col gap-2 border-b border-hairline py-4">
          <Toggle
            checked={settings.runInBackground}
            onChange={(runInBackground) => settings.update({ runInBackground })}
            label={t(nativeAndroid ? "settings.backgroundPush" : "settings.runInBackground")}
            description={t(nativeAndroid ? "settings.backgroundPushDesc" : "settings.runInBackgroundDesc")}
          />
          {nativeAndroid && settings.runInBackground && <UnifiedPush />}
          {nativeAndroid && settings.runInBackground && pushStatus?.watchNeeded !== false && (
            <Button
              size="sm"
              variant="ghost"
              icon={ICONS.notificationsOff}
              className="self-start"
              onClick={() => void mobile.openWatchSettings()}
            >
              {t("settings.hideWatchNotification")}
            </Button>
          )}
        </div>
      )}
      <div className="border-b border-hairline py-4">
        <Toggle
          checked={settings.notifyShowContent}
          onChange={(notifyShowContent) => settings.update({ notifyShowContent })}
          label={t("push.showContent")}
          description={t("push.showContentDesc")}
        />
      </div>
      <NotificationSettings />
    </>
  );
}

function Accounts() {
  const { t } = useT();
  const { data: accounts = [] } = useAccounts();
  const client = useQueryClient();
  const setAddAccountOpen = useUi((s) => s.setAddAccountOpen);
  const workspaces = useSettings((s) => s.workspaces);
  const businessAccounts = useSettings((s) => s.businessAccounts);
  const setAccountWorkspace = useSettings((s) => s.setAccountWorkspace);
  const [switching, setSwitching] = useState<string | null>(null);
  const [resyncing, setResyncing] = useState<string | null>(null);
  const openShared = useSharedMailboxes((s) => s.open);
  const order = useSettings((s) => s.accountsOrder);
  const unifiedHidden = useSettings((s) => s.unifiedHidden);
  const showHiddenFolders = useSettings((s) => s.showHiddenFolders);
  const hasHiddenFolders = useSettings((s) => s.hiddenFolders.length > 0);
  const updateSettings = useSettings((s) => s.update);
  const ordered = topLevel(accounts, order);
  const nested = nestAccounts(ordered.flatMap((top) => [top, ...accounts.filter((a) => a.parentId === top.id)]));

  const switchProtocol = async (account: Account, protocol: Protocol) => {
    const name = PROTOCOL_NAMES[protocol];
    if (!window.confirm(t("settings.protocolSwitchConfirm", { email: account.email, protocol: name }))) return;
    setSwitching(account.id);
    try {
      await backend().setAccountProtocol(account.id, protocol);
      await client.invalidateQueries();
      toast(t("settings.protocolSwitched", { email: account.email, protocol: name }), "success");
    } catch (reason) {
      toast(reason instanceof Error ? reason.message : String(reason), "error");
    } finally {
      setSwitching(null);
    }
  };

  const resync = async (account: Account) => {
    if (!window.confirm(t("settings.resyncConfirm", { email: account.email }))) return;
    setResyncing(account.id);
    try {
      await backend().resyncAccount(account.id);
      await client.invalidateQueries();
      toast(t("settings.resyncStarted", { email: account.email }), "success");
    } catch (reason) {
      toast(reason instanceof Error ? reason.message : String(reason), "error");
    } finally {
      setResyncing(null);
    }
  };

  return (
    <div className="flex flex-col gap-3 py-4">
      <SettingsSyncRow />
      <WorkspaceSettings />
      {hasHiddenFolders && (
        <Toggle
          checked={showHiddenFolders}
          onChange={(on) => updateSettings({ showHiddenFolders: on })}
          label={t("settings.showHiddenFolders")}
          description={t("settings.showHiddenFoldersDesc")}
        />
      )}
      <ul className="flex flex-col gap-2">
        {nested.map(({ account, shared }, index) => {
          const other = account.protocols.find((p) => p !== account.protocol);
          const name = accountLabel(account);
          // Several mailboxes with one address move together.
          const above = nested[index - 1]?.account;
          const below = nested[index + 1]?.account;
          return (
            <li
              key={account.id}
              className="flex flex-wrap items-start gap-3 rounded-2xl border border-hairline px-4 py-3"
            >
              <AccountName
                account={account}
                details={
                  <>
                    {account.displayName} · {PROTOCOL_NAMES[account.protocol]}
                    {account.auth !== "password" && ` · ${account.auth === "microsoft" ? "Microsoft" : "Google"}`}
                  </>
                }
              />
              <div className="flex flex-wrap gap-2">
                {nested.length > 1 && (
                  <span className="flex gap-1">
                    <IconButton
                      icon={ICONS.moveUp}
                      size="sm"
                      label={t("settings.accountUp", { email: name })}
                      disabled={!above || accountAddress(above) === accountAddress(account)}
                      onClick={() => above && moveAccount(accounts, account, above)}
                    />
                    <IconButton
                      icon={ICONS.moveDown}
                      size="sm"
                      label={t("settings.accountDown", { email: name })}
                      disabled={!below || accountAddress(below) === accountAddress(account)}
                      onClick={() => below && moveAccount(accounts, account, below)}
                    />
                  </span>
                )}
                {other && (
                  <Button
                    size="sm"
                    variant="ghost"
                    busy={switching === account.id}
                    onClick={() => void switchProtocol(account, other)}
                  >
                    {t("settings.protocolSwitchTo", { protocol: PROTOCOL_NAMES[other] })}
                  </Button>
                )}
                <Button size="sm" variant="ghost" busy={resyncing === account.id} onClick={() => void resync(account)}>
                  {t("settings.resyncAccount")}
                </Button>
                {account.auth === "password" && (
                  <Button
                    size="sm"
                    variant="ghost"
                    onClick={() =>
                      usePasswordPrompt.getState().ask({ accountId: account.id, email: account.email, message: "" })
                    }
                  >
                    {t("account.changePassword")}
                  </Button>
                )}
                <Button size="sm" variant="danger" onClick={() => openShared({ kind: "remove", account })}>
                  {t("settings.removeAccount")}
                </Button>
              </div>
              {account.auth === "password" && (
                <UumailSignInAgainHint account={account} error={account.status.state === "error"} />
              )}
              {accounts.length > 1 && (
                <div className="basis-full border-t border-hairline pt-2.5">
                  <Toggle
                    checked={!hiddenFromUnified(account, unifiedHidden)}
                    onChange={(on) => setHiddenFromUnified(account, !on)}
                    label={t("settings.inUnified")}
                    description={t("settings.inUnifiedDesc")}
                  />
                </div>
              )}
              {workspaces && (
                <div className="flex basis-full items-center justify-between gap-3 border-t border-hairline pt-2.5">
                  <span className="text-[13px] font-semibold text-muted">{t("workspace.label")}</span>
                  <WorkspacePicker
                    label={t("workspace.of", { email: accountLabel(account) })}
                    value={workspaceOf(account.id, businessAccounts)}
                    onChange={(workspace) => {
                      // Its shared mailboxes come along.
                      for (const id of [account.id, ...shared.map((s) => s.id)]) setAccountWorkspace(id, workspace);
                    }}
                  />
                </div>
              )}
              <AccountCalendar account={account} />
              <AccountContacts account={account} />
              <AccountShipments account={account} />
              {(takesSharedMailboxes(account) || shared.length > 0) && (
                <SharedMailboxesOf account={account} shared={shared} />
              )}
            </li>
          );
        })}
      </ul>
      <Button icon={ICONS.add} onClick={() => setAddAccountOpen(true)} className="self-start">
        {t("nav.addAccount")}
      </Button>
    </div>
  );
}

/** A Microsoft 365 account's shared mailboxes: found ones, adding one by address, searching again. */
function SharedMailboxesOf({ account, shared }: { account: Account; shared: Account[] }) {
  const { t } = useT();
  const client = useQueryClient();
  const openShared = useSharedMailboxes((s) => s.open);
  const [busy, setBusy] = useState<"search" | "signIn" | null>(null);
  const state = account.sharedSearch;

  const run = async (kind: "search" | "signIn") => {
    setBusy(kind);
    try {
      await (kind === "search" ? searchSharedMailboxes(account, client) : signInAgain(account.id, client));
    } finally {
      setBusy(null);
    }
  };

  return (
    <div className="flex basis-full flex-col gap-2 border-t border-hairline pt-2.5">
      <span className="flex items-center gap-1.5 text-[13px] font-semibold text-muted">
        <Icon icon={ICONS.people} size="xs" />
        {t("shared.title")}
      </span>
      {shared.length > 0 && (
        <ul className="flex flex-col gap-1.5">
          {shared.map((mailbox) => (
            <li key={mailbox.id} className="flex flex-wrap items-center gap-3 rounded-xl bg-pink-tint/40 px-3 py-2">
              <span className="min-w-0 flex-1 basis-40">
                <span className="block text-[13.5px] font-semibold break-all">{mailbox.email}</span>
                {mailbox.displayName && <span className="block text-[12.5px] text-muted">{mailbox.displayName}</span>}
                {mailbox.readOnly && <span className="block text-[12.5px] text-muted">{t("shared.readOnly")}</span>}
              </span>
              <Button size="sm" variant="ghost" onClick={() => openShared({ kind: "remove", account: mailbox })}>
                {t("shared.remove")}
              </Button>
            </li>
          ))}
        </ul>
      )}
      {state && (
        <p className={clsx("text-[12.5px]", state === "needsSignIn" ? "text-warning-ink" : "text-muted")}>
          {t(
            state === "needsSignIn"
              ? "shared.stateNeedsSignIn"
              : state === "unavailable"
                ? "shared.stateUnavailable"
                : state === "pending"
                  ? "shared.statePending"
                  : "shared.stateDone",
          )}
        </p>
      )}
      {takesSharedMailboxes(account) && (
        <div className="flex flex-wrap gap-2">
          <Button size="sm" icon={ICONS.add} onClick={() => openShared({ kind: "add", parent: account })}>
            {t("shared.add")}
          </Button>
          {state === "needsSignIn" ? (
            <Button size="sm" variant="primary" busy={busy === "signIn"} onClick={() => void run("signIn")}>
              {t("shared.signInAgain")}
            </Button>
          ) : (
            <Button size="sm" variant="ghost" busy={busy === "search"} onClick={() => void run("search")}>
              {t("shared.searchAgain")}
            </Button>
          )}
        </div>
      )}
    </div>
  );
}

function UpdateSettings() {
  const { t } = useT();
  const channel = useSettings((s) => s.updateChannel);
  const checks = useSettings((s) => s.updateChecks);
  const update = useSettings((s) => s.update);
  const [checking, setChecking] = useState(false);

  return (
    <div className="flex w-full max-w-[420px] flex-col items-center gap-2.5 rounded-2xl border border-hairline px-4 py-3">
      <p className="text-[13px] text-muted">{t("settings.updatesDesc")}</p>
      <Toggle
        checked={checks}
        onChange={(updateChecks) => update({ updateChecks })}
        label={t("settings.updateChecks")}
        description={t("settings.updateChecksDesc")}
      />
      <Segmented
        label={t("settings.updates")}
        value={channel}
        onChange={(updateChannel) => update({ updateChannel })}
        options={[
          { value: "stable", label: t("settings.channelStable") },
          { value: "beta", label: t("settings.channelBeta") },
        ]}
      />
      {channel === "beta" && <p className="text-[12px] text-muted">{t("settings.channelBetaDesc")}</p>}
      <Button
        size="sm"
        busy={checking}
        onClick={async () => {
          setChecking(true);
          try {
            const found = await backend().checkForUpdates();
            toast(found ? t("settings.updateFound", { version: found.version }) : t("settings.upToDate"), "success");
          } catch (reason) {
            toast(
              t("settings.updateCheckFailed", { reason: reason instanceof Error ? reason.message : String(reason) }),
              "error",
            );
          } finally {
            setChecking(false);
          }
        }}
      >
        {t("settings.checkUpdates")}
      </Button>
    </div>
  );
}

/** PRIVACY.md, as published on the website. */
const PRIVACY_POLICY = "https://uwu.leisurelinux.cc/uumail/privacy";

function About() {
  const { t } = useT();
  const setShortcutsOpen = useUi((s) => s.setShortcutsOpen);
  // Not in a store build (the store updates it) and not on the iPhone.
  const updates = useUpdatesInApp();
  return (
    <div className="flex flex-col items-center gap-4 py-8 text-center">
      <LogoSymbol className="h-20 w-auto" title="UUMail" />
      <div>
        <p className="text-[20px]">
          <UUMailWordmark />
        </p>
        <p className="text-[13px] font-medium text-muted">悠邮 · Leisure Mail</p>
        <p className="text-[13px] text-muted">{t("settings.version", { version: pkg.version })}</p>
      </div>
      <p className="max-w-[360px] text-[13px] text-muted">{t("settings.license")}</p>
      {backend().kind === "demo" && (
        <p className="rounded-full bg-pink-tint px-3 py-1 text-[12.5px] font-semibold text-pink-ink">
          {t("status.demo")}
        </p>
      )}
      {updates && <UpdateSettings />}
      <div className="flex flex-wrap justify-center gap-2">
        <Button
          icon={ICONS.openExternal}
          onClick={() => void openLinkNow("https://github.com/LeisureLinux/UUMail-Client")}
        >
          {t("settings.source")}
        </Button>
        <Button icon={ICONS.openExternal} onClick={() => void openLinkNow(PRIVACY_POLICY)}>
          {t("settings.privacyPolicy")}
        </Button>
        <Button icon={ICONS.keyboard} onClick={() => setShortcutsOpen(true)}>
          {t("settings.shortcuts")}
        </Button>
      </div>
    </div>
  );
}

/** What decides which settings a device shows: its platform and what the mailboxes offer. */
export interface SectionAvailability {
  /** The device is a phone (Android or iOS). */
  mobile: boolean;
  hasRules: boolean;
  hasAssist: boolean;
  hasMasked: boolean;
  hasProfile: boolean;
}

/**
 * The settings sections to show, given the platform and mailbox features. Kept pure so a
 * unit test can hold it to the rule that decides most of it: a section marked `phoneOnly`
 * is for phones, one marked `desktopOnly` (local folders) is for computers, never the reverse.
 */
export function visibleSections(available: SectionAvailability) {
  return SECTIONS.filter(
    (item) =>
      (!item.phoneOnly || available.mobile) &&
      (!item.desktopOnly || !available.mobile) &&
      (item.id !== "rules" || available.hasRules) &&
      (item.id !== "labels" || available.hasAssist) &&
      (item.id !== "masked" || available.hasMasked) &&
      (item.id !== "profile" || available.hasProfile),
  );
}

/** The sections this device and these mailboxes have. */
export function useSettingsSections() {
  // Rules only where a server runs them.
  const { data: rulesAccounts = [] } = useMailRulesAccounts();
  // The AI assistant only where one can be set up: a server's, or this device's for other mailboxes.
  const { data: assistScopes = [] } = useAssistScopes();
  // Masked addresses and the profile picture only for mailboxes on a UUMail server that has them.
  const maskedAccounts = useServerAccounts("masked");
  const profileAccounts = useServerAccounts("profile");
  return visibleSections({
    mobile: nativeMobile,
    hasRules: rulesAccounts.length > 0,
    hasAssist: assistScopes.length > 0,
    hasMasked: maskedAccounts.length > 0,
    hasProfile: profileAccounts.length > 0,
  });
}

/** One section's content, in the dialog on the desktop and on a pushed page on phones. */
export function SettingsSectionBody({ section }: { section: SettingsSection }) {
  return (
    <>
      {section === "appearance" && <Appearance />}
      {section === "mail" && <Reading />}
      {section === "compose" && <Writing />}
      {section === "vacation" && <VacationSettings />}
      {section === "rules" && (
        <Suspense fallback={null}>
          <MailRules />
        </Suspense>
      )}
      {section === "labels" && <LabelsSettings />}
      {section === "assistant" && <AssistantSettings />}
      {section === "security" && <Security />}
      {section === "localFolders" && <LocalFoldersSettings />}
      {section === "pgp" && <PgpKeySettings />}
      {section === "accounts" && <Accounts />}
      {/* Feeds live next to mail accounts: one Miniflux server, kept on the server itself. */}
      {section === "accounts" && <FeedAccountCard />}
      {section === "profile" && <ProfileSettings />}
      {section === "masked" && <MaskedSettings />}
      {section === "about" && <About />}
    </>
  );
}

export function SettingsDialog() {
  const { t } = useT();
  const section = useUi((s) => s.settingsOpen);
  const openSettings = useUi((s) => s.openSettings);
  const closeSettings = useUi((s) => s.closeSettings);
  const formDirty = useUi((s) => s.settingsFormDirty);
  // What the question is standing in front of: closing the window, or the section to switch to.
  const [pending, setPending] = useState<"close" | SettingsSection | null>(null);
  const sections = useSettingsSections();

  const requestClose = () => {
    if (formDirty) setPending("close");
    else closeSettings();
  };
  // Switching section unmounts whatever is being edited, so it asks like closing does.
  const requestSection = (id: SettingsSection) => {
    if (formDirty && id !== section) setPending(id);
    else openSettings(id);
  };
  const discard = () => {
    const target = pending;
    setPending(null);
    if (target === "close") closeSettings();
    else if (target) openSettings(target);
  };

  return (
    <>
      <Dialog open={section !== null} onClose={requestClose} title={t("settings.title")} width="lg">
        <div className="flex min-h-[460px] flex-col gap-2 px-4 pb-5 sm:flex-row sm:gap-6 sm:px-6">
          <nav className="flex shrink-0 gap-1 overflow-x-auto sm:w-48 sm:flex-col" aria-label={t("settings.title")}>
            {sections.map(({ id, icon: Glyph }) => (
              <button
                key={id}
                type="button"
                onClick={() => requestSection(id)}
                aria-current={section === id ? "page" : undefined}
                className={clsx(
                  "flex h-10 shrink-0 items-center gap-3 rounded-xl px-3 text-left text-[13.5px] font-semibold transition-colors",
                  section === id ? "bg-pink-tint text-pink-ink" : "text-muted hover:bg-pink-tint/50 hover:text-ink",
                )}
              >
                <Icon icon={Glyph} size="md" />
                {t(`settings.${id}`)}
              </button>
            ))}
          </nav>
          <div className="min-w-0 flex-1">{section && <SettingsSectionBody section={section} />}</div>
        </div>
      </Dialog>
      <ConfirmDiscardDialog open={pending !== null} onKeepEditing={() => setPending(null)} onDiscard={discard} />
    </>
  );
}
