import { Field, PresetBar, Select, TextInput, Toggle } from "@uwusuite/design";
import { useState } from "react";
import { backend } from "@/backend/backend";
import { useT } from "@/i18n";
import { desktopPlatform } from "@/lib/platform";
import { useSettings } from "@/state/settings";
import { toast } from "@/state/toasts";
import { useAccounts } from "@/lib/queries";
import { accountLabel } from "@/lib/accountLabel";
import { REVIEW_TIME, spacePreset, spacePresetWrites, spaceSetting, type SpaceSettingKey } from "./space";
import { useSaveSpaceSettings, useSpaceAccounts, useSpaceAvailable, useSpaceSettings } from "./useSpace";

/** Desktop, with Space: the global shortcut for quick capture, in Tauri's form (`CommandOrControl+Alt+N`); none by default. */
export function ShortcutSetting() {
  const { t } = useT();
  const available = useSpaceAvailable();
  const stored = useSettings((s) => s.captureShortcut);
  const [value, setValue] = useState(stored);
  if (!desktopPlatform || !available) return null;
  return (
    <div className="border-b border-hairline py-4">
      <Field label={t("space.shortcut.label")} hint={t("space.shortcut.desc")}>
        {(id, describedBy) => (
          <TextInput
            id={id}
            aria-describedby={describedBy}
            value={value}
            spellCheck={false}
            onChange={(event) => setValue(event.target.value)}
            onBlur={() => {
              const shortcut = value.trim();
              useSettings.getState().update({ captureShortcut: shortcut });
              backend()
                .setCaptureShortcut(shortcut)
                .catch(() => toast(t("space.shortcut.taken", { shortcut }), "error"));
            }}
          />
        )}
      </Field>
    </div>
  );
}

/**
 * With Space: its preset and every switch (`space.*`, kept by the server, UwUMail-Server
 * docs/jmap-settings.md), one block per mailbox with Space, named when there are several.
 */
export function SpaceAiSetting() {
  const { data: spaceAccounts = [] } = useSpaceAccounts();
  const { data: accounts = [] } = useAccounts();
  if (spaceAccounts.length === 0) return null;
  return spaceAccounts.map(({ accountId }) => {
    const account = accounts.find((a) => a.id === accountId);
    const name = spaceAccounts.length > 1 ? (account ? accountLabel(account) : accountId) : null;
    return <SpaceSettings key={accountId} accountId={accountId} name={name} />;
  });
}

function SpaceSettings({ accountId, name }: { accountId: string; name: string | null }) {
  const { t } = useT();
  const { data: values } = useSpaceSettings(accountId);
  const save = useSaveSpaceSettings(accountId);
  const [time, setTime] = useState<string | null>(null);
  if (!values) return null;
  const toggle = (key: SpaceSettingKey, label: string, description: string) => (
    <Toggle
      checked={spaceSetting(values, key) === true}
      onChange={(checked) => void save({ [key]: checked })}
      label={label}
      description={description}
    />
  );
  const reviewTime = typeof values[REVIEW_TIME] === "string" ? (values[REVIEW_TIME] as string) : "20:00";
  return (
    <div className="flex flex-col gap-4 border-b border-hairline py-4">
      <div className="flex flex-col gap-2">
        <p className="text-sm font-semibold">
          {name ? t("space.settings.titleFor", { account: name }) : t("space.settings.title")}
        </p>
        <PresetBar
          value={spacePreset(values)}
          onChange={(preset) => void save(spacePresetWrites(preset))}
          label={t("space.settings.preset")}
          descriptions={{
            off: t("space.settings.presetOff"),
            balanced: t("space.settings.presetBalanced"),
            on: t("space.settings.presetOn"),
            custom: t("space.settings.presetCustom"),
          }}
        />
      </div>
      {toggle("space.ai", name ? t("space.ai.labelFor", { account: name }) : t("space.ai.label"), t("space.ai.desc"))}
      {toggle("space.journal.mood", t("space.settings.mood"), t("space.settings.moodDesc"))}
      {toggle("space.journal.photos", t("space.settings.photos"), t("space.settings.photosDesc"))}
      <Field label={t("space.settings.prompts")} hint={t("space.settings.promptsDesc")}>
        {(id, describedBy) => (
          <Select
            id={id}
            aria-describedby={describedBy}
            value={String(spaceSetting(values, "space.journal.prompts"))}
            onChange={(event) => void save({ "space.journal.prompts": event.target.value })}
          >
            {(["off", "list", "ai"] as const).map((choice) => (
              <option key={choice} value={choice}>
                {t(`space.settings.prompt.${choice}`)}
              </option>
            ))}
          </Select>
        )}
      </Field>
      {toggle("space.journal.review", t("space.settings.review"), t("space.settings.reviewDesc"))}
      {spaceSetting(values, "space.journal.review") === true && (
        <Field label={t("space.settings.reviewTime")}>
          {(id) => (
            <TextInput
              id={id}
              type="time"
              className="max-w-40"
              value={time ?? reviewTime}
              onChange={(event) => setTime(event.target.value)}
              onBlur={() => {
                if (time && /^\d{2}:\d{2}$/.test(time) && time !== reviewTime) void save({ [REVIEW_TIME]: time });
                setTime(null);
              }}
            />
          )}
        </Field>
      )}
      {toggle("space.review.december", t("space.settings.december"), t("space.settings.decemberDesc"))}
    </div>
  );
}
