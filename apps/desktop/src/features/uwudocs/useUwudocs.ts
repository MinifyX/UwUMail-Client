import { useQuery } from "@tanstack/react-query";
import { backend } from "@/backend/backend";
import { translate } from "@/i18n";
import { queryKeys } from "@/lib/queries";
import { toast } from "@/state/toasts";
import { useServerAccountFeatures } from "../masked/useMasked";

/** Whether the mailbox's server can file in UwUDocs at all. */
export function useUwudocsOffered(accountId: string): boolean {
  const { data = [] } = useServerAccountFeatures();
  return data.some((entry) => entry.accountId === accountId && entry.uwudocs);
}

/** The mailbox's link with UwUDocs; only asked where its server offers it. */
export function useUwudocsStatus(accountId: string) {
  const offered = useUwudocsOffered(accountId);
  return useQuery({
    queryKey: queryKeys.uwudocs(accountId),
    queryFn: () => backend().uwudocsStatus(accountId),
    enabled: offered,
    retry: false,
  });
}

/** Whether "In UwUDocs ablegen" shows for the mailbox's mail. */
export function useUwudocsConnected(accountId: string): boolean {
  return useUwudocsStatus(accountId).data?.connected === true;
}

/** Files the mail, or one attachment of it, and says how it went. */
export async function sendToUwudocs(messageId: string, attachmentId?: string): Promise<void> {
  try {
    await backend().sendToUwudocs(messageId, attachmentId);
    toast(translate("uwudocs.sent"), "success");
  } catch (error) {
    toast(translate("uwudocs.sendFailed", { reason: error instanceof Error ? error.message : String(error) }), "error");
  }
}
