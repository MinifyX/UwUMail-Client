import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef } from "react";
import { mobile, nativeMobile } from "@/backend/mobile";
import { resolveLanguage, useT } from "@/i18n";
import { useResolvedTheme } from "@/lib/theme";
import { useAccounts } from "@/lib/queries";
import { whenUnlocked } from "@/state/lock";
import { useSettings } from "@/state/settings";
import { toast } from "@/state/toasts";
import { useUi } from "@/state/ui";
import { openNativeCapture, openSharedImport } from "../contacts/prm2/usePrmNative";
import { openNewsTarget } from "../news/useNews";
import { openSpaceReview, openSpaceTask, openSpaceYearReview } from "../space/useSpace";
import { revealWorkspaceOf } from "../workspaces/workspaces";

const ASKED_FOR_NOTIFICATIONS = "uwumail.askedNotifications";

/** Keeps the phone side in step with the UI. Mount once, inside the app. Does nothing elsewhere. */
export function useMobileBridge() {
  const { t } = useT();
  const theme = useResolvedTheme();
  const tone = useSettings((s) => s.tone);
  const language = useSettings((s) => s.language);
  const onboarded = useSettings((s) => s.onboarded);
  const offlineDays = useSettings((s) => s.offlineDays);
  const appLock = useSettings((s) => s.appLock);
  const { data: accounts = [] } = useAccounts();
  const client = useQueryClient();
  const told = useRef(false);

  // Status and navigation bars take the color of the screen behind them.
  useEffect(() => {
    if (!nativeMobile) return;
    const frame = requestAnimationFrame(() => {
      const styles = getComputedStyle(document.documentElement);
      const background = (
        onboarded ? styles.getPropertyValue("--uwu-surface") : styles.getPropertyValue("--uwu-canvas")
      ).trim();
      void mobile.setSystemBars(theme === "dark", background);
    });
    return () => cancelAnimationFrame(frame);
  }, [theme, onboarded]);

  useEffect(() => {
    void mobile.setPrefs(resolveLanguage(language), tone, appLock);
  }, [language, tone, appLock]);

  useEffect(() => {
    void mobile.setOfflineDays(offlineDays);
  }, [offlineDays]);

  // The first screen is drawn: Nyu's splash can go.
  useEffect(() => {
    if (told.current) return;
    told.current = true;
    requestAnimationFrame(() => void mobile.uiReady());
  }, []);

  // Once there's a mailbox, ask for permission to show new mail (both phones ask once).
  useEffect(() => {
    if (!nativeMobile || accounts.length === 0) return;
    try {
      if (localStorage.getItem(ASKED_FOR_NOTIFICATIONS)) return;
      localStorage.setItem(ASKED_FOR_NOTIFICATIONS, "1");
    } catch {
      // Ask anyway.
    }
    void mobile.requestNotifications();
  }, [accounts.length]);

  // Shares, mailto: links and tapped notifications.
  useEffect(() => {
    if (!nativeMobile) return;
    const take = async () => {
      // Shares and links that arrive while locked wait for the unlock (their sheets would block it).
      await whenUnlocked();
      const action = await mobile.takeLaunchAction();
      if (!action) return;
      const ui = useUi.getState();
      if (action.kind === "news") {
        ui.setFolderDrawerOpen(false);
        openNewsTarget(action);
        return;
      }
      if (action.kind === "approval") {
        ui.setFolderDrawerOpen(false);
        ui.openApprovals({ accountId: action.accountId, approvalId: action.approvalId });
        return;
      }
      if (action.kind === "space") {
        ui.setFolderDrawerOpen(false);
        ui.closeSettings();
        openSpaceTask(action.accountId, action.taskId);
        return;
      }
      if (action.kind === "spaceReview") {
        ui.setFolderDrawerOpen(false);
        openSpaceReview(action.accountId);
        return;
      }
      if (action.kind === "spaceYearReview") {
        ui.setFolderDrawerOpen(false);
        openSpaceYearReview(action.accountId, action.year);
        return;
      }
      if (action.kind === "spaceCapture") {
        ui.setFolderDrawerOpen(false);
        ui.setCaptureOpen(true, action.text);
        return;
      }
      if (action.kind === "prmCapture") {
        ui.closeSettings();
        openNativeCapture(action.contactId);
        return;
      }
      if (action.kind === "prmImport") {
        ui.closeSettings();
        openSharedImport(action.filename, action.data);
        return;
      }
      if (action.kind === "open") {
        ui.setFolderDrawerOpen(false);
        // From any tab, the settings too: the reader only shows over the mail.
        ui.closeSettings();
        ui.setSection("mail");
        ui.selectThread(action.threadId);
        // Notifications come for every mailbox; the list behind the mail follows to its workspace.
        void revealWorkspaceOf(client, action.threadId);
        return;
      }
      ui.openCompose({ mode: "new", ...action.draft, attachments: action.attachments });
      if (action.tooBig.length > 0) toast(t("mobile.share.tooBig", { names: action.tooBig.join(", ") }), "error");
    };
    void take();
    return mobile.onLaunchAction(() => void take());
  }, [client, t]);
}
