import { useQueryClient } from "@tanstack/react-query";
import { useEffect } from "react";
import { backend } from "@/backend/backend";
import { nativeMobile } from "@/backend/mobile";
import type { Account } from "@/backend/types";
import { queryKeys } from "@/lib/queries";

/** How long a phone app must have been away before coming back wakes the sync: each wake syncs every
 * folder of every mailbox, and people switch apps all the time. */
export const RESUME_SYNC_AFTER = 30_000;

/** Retry offline accounts now instead of after the engine's backoff (up to 5 min). */
export function reconnectOffline(accounts: Account[] | undefined, syncNow: () => Promise<void>) {
  if (accounts?.some((account) => account.status.state === "offline")) void syncNow().catch(() => {});
}

/** When the network comes back or the window is shown or brought to the front again (WebView2 fires
 * `visibilitychange` only when restoring from minimized, not when raising a window from behind others).
 * On phones, coming back after a while always syncs: iOS and Android cut IDLE and push connections in the
 * background while the mailboxes still look online. */
export function useReconnectWhenBack(mobile = nativeMobile) {
  const client = useQueryClient();
  useEffect(() => {
    const syncNow = () => backend().syncNow();
    const retry = () => reconnectOffline(client.getQueryData<Account[]>(queryKeys.accounts), syncNow);
    let hiddenAt: number | null = null;
    const onVisibility = () => {
      if (document.visibilityState === "hidden") {
        hiddenAt = Date.now();
        return;
      }
      const away = hiddenAt === null ? 0 : Date.now() - hiddenAt;
      hiddenAt = null;
      if (mobile && away >= RESUME_SYNC_AFTER) void syncNow().catch(() => {});
      else retry();
    };
    window.addEventListener("online", retry);
    window.addEventListener("focus", retry);
    document.addEventListener("visibilitychange", onVisibility);
    return () => {
      window.removeEventListener("online", retry);
      window.removeEventListener("focus", retry);
      document.removeEventListener("visibilitychange", onVisibility);
    };
  }, [client, mobile]);
}
