import { useQuery, type QueryClient } from "@tanstack/react-query";
import { backend, BackendError } from "@/backend/backend";
import type { UwuDocsKind } from "@/backend/types";
import { translate } from "@/i18n";
import { queryKeys } from "@/lib/queries";
import { toast } from "@/state/toasts";
import { useServerAccountFeatures } from "../masked/useMasked";

/** The services by their own names, which no language translates. */
export const FILING_NAMES: Record<UwuDocsKind, string> = {
  uwudocs: "UwUDocs",
  paperless: "Paperless-ngx",
  papra: "Papra",
};

/** The services the mailbox's server can file in; none where it can't at all. */
export function useFilingKinds(accountId: string): UwuDocsKind[] {
  const { data = [] } = useServerAccountFeatures();
  return data.find((entry) => entry.accountId === accountId)?.uwudocs ?? [];
}

/** The mailbox's link with its document service; only asked where its server offers one. */
export function useUwudocsStatus(accountId: string) {
  const offered = useFilingKinds(accountId).length > 0;
  return useQuery({
    queryKey: queryKeys.uwudocs(accountId),
    queryFn: () => backend().uwudocsStatus(accountId),
    enabled: offered,
    retry: false,
  });
}

/** The service the mailbox's mail is filed in, by name; null without one. */
export function useFilingService(accountId: string): string | null {
  const status = useUwudocsStatus(accountId).data;
  return status?.connected ? FILING_NAMES[status.kind ?? "uwudocs"] : null;
}

/** What of the mail is filed already; without an id nothing is asked. */
export function useUwudocsFiled(messageId: string | undefined) {
  return useQuery({
    queryKey: queryKeys.uwudocsFiled(messageId ?? ""),
    queryFn: () => backend().uwudocsFiled(messageId!),
    enabled: messageId !== undefined,
    retry: false,
  });
}

/** Files the mail, or one attachment of it, and says how it went. What is there already is offered once more. */
export async function sendToUwudocs(
  client: QueryClient,
  service: string,
  messageId: string,
  attachmentId?: string,
  again = false,
): Promise<void> {
  try {
    await backend().sendToUwudocs(messageId, attachmentId, again);
    toast(translate("uwudocs.filed", { service }), "success");
  } catch (error) {
    if (error instanceof BackendError && error.code === "already_filed") {
      // Refused even when asked for again: the service itself has it and takes no second copy.
      toast(translate("uwudocs.alreadyFiled", { service }), "info", undefined, {
        duration: 8000,
        action: again
          ? undefined
          : {
              label: translate("uwudocs.fileAgain"),
              run: () => void sendToUwudocs(client, service, messageId, attachmentId, true),
            },
      });
    } else {
      const reason = error instanceof Error ? error.message : String(error);
      toast(translate("uwudocs.failed", { service, reason }), "error");
    }
  }
  await client.invalidateQueries({ queryKey: queryKeys.uwudocsFiled(messageId) });
}
