import { Button, Segmented, Toggle } from "@uwusuite/design";
import { useState } from "react";
import { backend } from "@/backend/backend";
import { nativeAndroid } from "@/backend/mobile";
import { useT } from "@/i18n";
import { useSettings } from "@/state/settings";
import { notesFor, useUpdates } from "@/state/updates";
import { useRestartIntoUpdate } from "../updates/useRestartIntoUpdate";

/** What the last "Check for updates" here found; a found update shows as `ready` instead. */
type CheckResult = { kind: "upToDate" } | { kind: "failed"; reason: string } | null;

/**
 * The updates part of the settings. A version found here (or already waiting) can be installed right
 * here: whoever asked for it from the settings shouldn't have to look for Nyu's hint in the corner.
 */
export function UpdateSettings() {
  const { t, i18n } = useT();
  const channel = useSettings((s) => s.updateChannel);
  const checks = useSettings((s) => s.updateChecks);
  const update = useSettings((s) => s.update);
  const ready = useUpdates((s) => s.ready);
  const setReady = useUpdates((s) => s.setReady);
  const { restarting, restart } = useRestartIntoUpdate();
  const [checking, setChecking] = useState(false);
  const [result, setResult] = useState<CheckResult>(null);

  const check = async () => {
    setChecking(true);
    setResult(null);
    try {
      const found = await backend().checkForUpdates();
      if (found) setReady(found);
      else setResult({ kind: "upToDate" });
    } catch (reason) {
      setResult({ kind: "failed", reason: reason instanceof Error ? reason.message : String(reason) });
    } finally {
      setChecking(false);
    }
  };

  const notes = ready ? notesFor(ready.notes, i18n.language) : "";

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
      <div aria-live="polite" className="flex w-full flex-col items-center gap-2.5">
        {ready ? (
          <div className="flex w-full flex-col gap-2 rounded-xl bg-accent-tint px-3 py-2.5 text-left">
            <p className="text-[14px] font-extrabold">{t("settings.updateReady", { version: ready.version })}</p>
            {notes && (
              <p className="selectable max-h-32 overflow-y-auto text-[12.5px] leading-relaxed whitespace-pre-line">
                {notes}
              </p>
            )}
            {!nativeAndroid && <p className="text-[12px] text-muted">{t("settings.updateRestartHint")}</p>}
            <Button size="sm" variant="primary" busy={restarting} onClick={() => void restart()} className="self-start">
              {t(nativeAndroid ? "update.install" : "update.restart")}
            </Button>
          </div>
        ) : (
          <>
            <Button size="sm" busy={checking} onClick={() => void check()}>
              {t("settings.checkUpdates")}
            </Button>
            {result?.kind === "upToDate" && <p className="text-[12.5px] text-muted">{t("settings.upToDate")}</p>}
            {result?.kind === "failed" && (
              <p role="alert" className="text-[12.5px] text-danger-ink">
                {t("settings.updateCheckFailed", { reason: result.reason })}
              </p>
            )}
          </>
        )}
      </div>
    </div>
  );
}
