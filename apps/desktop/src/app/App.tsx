import { useEffect } from "react";
import { UwuLabels } from "@uwusuite/design";
import { useApplySiaoULevel } from "@/components/siaou/level";
import { SiaoUStage } from "@/components/siaou/SiaoUStage";
import { Toaster } from "@/components/ui/Toaster";
import { MailShell } from "@/features/shell/MailShell";
import { useMacLifecycle, useMacMenu } from "@/features/shell/useMacShell";
import { WindowTitleBar } from "@/features/shell/WindowTitleBar";
import { Onboarding } from "@/features/onboarding/Onboarding";
import { DeleteForeverQuestion } from "@/features/mail/DeleteForeverQuestion";
import { DangerousFileQuestion } from "@/features/attachments/DangerousFileQuestion";
import { AiConsentQuestion } from "@/features/assist/AiConsentQuestion";
import { BackupSearchDialog } from "@/features/backups/BackupSearch";
import { FolderDialogs } from "@/features/mail/FolderDialogs";
import { SharedMailboxDialogs } from "@/features/accounts/SharedMailboxDialogs";
import { LinkSheet, LinkStatus } from "@/features/mail/LinkPreview";
import { LinkWarning } from "@/features/mail/LinkWarning";
import { AppLock, BehindLock } from "@/features/mobile/AppLock";
import { useMobileBridge } from "@/features/mobile/useMobileBridge";
import { UpdateHint } from "@/features/updates/UpdateHint";
import { i18n, resolveLanguage } from "@/i18n";
import { useUpdateSettings } from "@/lib/queries";
import { useApplyTheme } from "@/lib/theme";
import { useSettings } from "@/state/settings";

/** How large reading text is drawn; a phone has no shortcut for it. */
const ZOOM_KEY = "uumail.textScale";

/**
 * Ctrl/Cmd with `+`, `-` or `0`: the text of what is being read grows or shrinks, not the window.
 * Rail, sidebars and lists keep their size — a reader wants bigger words, not a bigger app.
 */
function useTextScaleKeys() {
  useEffect(() => {
    const apply = (scale: number) => {
      document.documentElement.style.setProperty("--text-scale", String(scale));
      try {
        localStorage.setItem(ZOOM_KEY, String(scale));
      } catch {
        // A web view that refuses storage still scales, it just forgets when the app closes.
      }
    };
    const saved = Number(localStorage.getItem(ZOOM_KEY));
    if (Number.isFinite(saved) && saved >= 0.8 && saved <= 2) apply(saved);
    const onKey = (event: KeyboardEvent) => {
      if (!(event.ctrlKey || event.metaKey)) return;
      const current = Number(localStorage.getItem(ZOOM_KEY)) || 1;
      const step = (by: number) => Math.min(2, Math.max(0.8, Math.round(by * 10) / 10));
      const next =
        event.key === "+" || event.key === "="
          ? step(current + 0.1)
          : event.key === "-"
            ? step(current - 0.1)
            : event.key === "0"
              ? 1
              : null;
      if (next === null) return;
      event.preventDefault();
      apply(next);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
}

export function App() {
  const onboarded = useSettings((s) => s.onboarded);
  const language = useSettings((s) => s.language);
  useApplyTheme();
  useApplySiaoULevel();
  useTextScaleKeys();
  useMobileBridge();
  useUpdateSettings();
  useMacLifecycle();
  // Before the first account; MailShell fills the menu bar with the mail's commands afterwards.
  useMacMenu(null, !onboarded);

  useEffect(() => {
    const resolved = resolveLanguage(language);
    void i18n.changeLanguage(resolved);
    document.documentElement.lang = resolved;
  }, [language]);

  return (
    // The words the package's components say themselves (the dialogs' close button, the title bar).
    <UwuLabels labels={resolveLanguage(language) === "de" ? "de" : "en"}>
      <div className="flex h-full flex-col">
        <WindowTitleBar />
        <div className="relative min-h-0 flex-1">
          <BehindLock>
            {onboarded ? <MailShell /> : <Onboarding />}
            <UpdateHint />
            <LinkWarning />
            <LinkSheet />
            <LinkStatus />
            <DeleteForeverQuestion />
            <FolderDialogs />
            <BackupSearchDialog />
            <DangerousFileQuestion />
            <AiConsentQuestion />
            <SharedMailboxDialogs />
            <SiaoUStage />
            <Toaster />
          </BehindLock>
          <AppLock />
        </div>
      </div>
    </UwuLabels>
  );
}
