import { useQueryClient } from "@tanstack/react-query";
import { Field, TextInput, Toggle } from "@uwusuite/design";
import { useState } from "react";
import { backend } from "@/backend/backend";
import { useT } from "@/i18n";
import { desktopPlatform } from "@/lib/platform";
import { useSettings } from "@/state/settings";
import { toast } from "@/state/toasts";
import { queryKeys, useAccounts } from "@/lib/queries";
import { accountLabel } from "@/lib/accountLabel";
import { useSpaceAccounts, useSpaceAi, useSpaceAvailable } from "./useSpace";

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
 * With Space: whether the AI sorts quick notes by itself (`space.ai`, on unless switched off; the
 * server keeps it), one switch per mailbox with Space, named when there are several.
 */
export function SpaceAiSetting() {
  const { data: spaceAccounts = [] } = useSpaceAccounts();
  const { data: accounts = [] } = useAccounts();
  if (spaceAccounts.length === 0) return null;
  return spaceAccounts.map(({ accountId }) => {
    const account = accounts.find((a) => a.id === accountId);
    const name = spaceAccounts.length > 1 ? (account ? accountLabel(account) : accountId) : null;
    return <SpaceAiToggle key={accountId} accountId={accountId} name={name} />;
  });
}

function SpaceAiToggle({ accountId, name }: { accountId: string; name: string | null }) {
  const { t } = useT();
  const { data: on } = useSpaceAi(accountId);
  const client = useQueryClient();
  if (on === undefined) return null;
  return (
    <div className="border-b border-hairline py-4">
      <Toggle
        checked={on}
        onChange={(checked) =>
          void backend()
            .saveUserSettings(accountId, { "space.ai": checked })
            .then((saved) => {
              if (!saved.ok) throw new Error(saved.type);
              return client.invalidateQueries({ queryKey: queryKeys.space });
            })
            .catch(() => toast(t("space.error.generic"), "error"))
        }
        label={name ? t("space.ai.labelFor", { account: name }) : t("space.ai.label")}
        description={t("space.ai.desc")}
      />
    </div>
  );
}
