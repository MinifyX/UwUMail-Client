import { useQueryClient } from "@tanstack/react-query";
import { useEffect } from "react";
import { backend } from "@/backend/backend";
import type { Account } from "@/backend/types";
import { queryKeys } from "@/lib/queries";

/** Retry offline accounts now instead of after the engine's backoff (up to 5 min). */
export function reconnectOffline(accounts: Account[] | undefined, syncNow: () => Promise<void>) {
  if (accounts?.some((account) => account.status.state === "offline")) void syncNow().catch(() => {});
}

/** When the network comes back or the window is shown or brought to the front again (WebView2 fires
 * `visibilitychange` only when restoring from minimized, not when raising a window from behind others). */
export function useReconnectWhenBack() {
  const client = useQueryClient();
  useEffect(() => {
    const retry = () => reconnectOffline(client.getQueryData<Account[]>(queryKeys.accounts), () => backend().syncNow());
    const onVisibility = () => document.visibilityState === "visible" && retry();
    window.addEventListener("online", retry);
    window.addEventListener("focus", retry);
    document.addEventListener("visibilitychange", onVisibility);
    return () => {
      window.removeEventListener("online", retry);
      window.removeEventListener("focus", retry);
      document.removeEventListener("visibilitychange", onVisibility);
    };
  }, [client]);
}
