import { GroupedList, ICONS, ListRow, ListSection, NavButton, Screen, type MobilePlatform } from "@uwusuite/design";
import { useState } from "react";
import { ConfirmDiscardDialog } from "@/components/ui/ConfirmDiscardDialog";
import { useT } from "@/i18n";
import { useBackLayer } from "@/lib/backStack";
import { useUi } from "@/state/ui";
import { SettingsSectionBody, useSettingsSections } from "../settings/SettingsDialog";
import { LazySpam } from "../shell/LazySpam";
import { useSpamAvailable } from "../spam/useSpam";

/**
 * The settings on phones (a tab on Android, from the account avatar on the iPhone): the sections as a grouped list, each one pushed as its own page. The
 * open section is the same `settingsOpen` the desktop dialog uses, so `openSettings("accounts")`
 * from anywhere lands here.
 */
export function MobileSettings({
  platform,
  onDone,
}: {
  platform: MobilePlatform;
  /** iPhone: the settings came from the account avatar, "Done" goes back. */
  onDone?: () => void;
}) {
  const { t } = useT();
  const sections = useSettingsSections();
  const open = useUi((s) => s.settingsOpen);
  const openSettings = useUi((s) => s.openSettings);
  const closeSettings = useUi((s) => s.closeSettings);
  const dirty = useUi((s) => s.settingsFormDirty);
  const setAddAccountOpen = useUi((s) => s.setAddAccountOpen);
  const [confirming, setConfirming] = useState(false);
  // The spam filter is a page here, not a tab: the tab bar holds three to five.
  const spamAvailable = useSpamAvailable();
  const [spamOpen, setSpamOpen] = useState(false);
  useBackLayer(spamOpen, () => setSpamOpen(false));

  const back = () => {
    if (dirty) setConfirming(true);
    else closeSettings();
  };
  useBackLayer(open !== null, back);

  return (
    <>
      {spamOpen ? (
        <Screen
          title={t("nav.section.spam")}
          onBack={() => setSpamOpen(false)}
          platform={platform}
          className="uwu-push-in"
        >
          <div className="pb-32">
            <LazySpam embedded />
          </div>
        </Screen>
      ) : open === null ? (
        <Screen
          title={t("settings.title")}
          largeTitle
          platform={platform}
          trailing={onDone && <NavButton label={t("common.done")} text platform={platform} onClick={onDone} />}
        >
          <GroupedList platform={platform} className="pb-32">
            <ListSection>
              {sections.map(({ id, icon }) => (
                <ListRow
                  key={id}
                  icon={icon}
                  iconTone="pink"
                  title={t(`settings.${id}`)}
                  onClick={() => openSettings(id)}
                />
              ))}
            </ListSection>
            {spamAvailable && (
              <ListSection>
                <ListRow
                  icon={ICONS.spamFilter}
                  iconTone="pink"
                  title={t("nav.section.spam")}
                  onClick={() => setSpamOpen(true)}
                />
              </ListSection>
            )}
            <ListSection>
              <ListRow tone="accent" title={t("nav.addAccount")} onClick={() => setAddAccountOpen(true)} />
            </ListSection>
          </GroupedList>
        </Screen>
      ) : (
        <Screen key={open} title={t(`settings.${open}`)} onBack={back} platform={platform} className="uwu-push-in">
          <div className="px-4 pb-32">
            <SettingsSectionBody section={open} />
          </div>
        </Screen>
      )}
      <ConfirmDiscardDialog
        open={confirming}
        onKeepEditing={() => setConfirming(false)}
        onDiscard={() => {
          setConfirming(false);
          closeSettings();
        }}
      />
    </>
  );
}
