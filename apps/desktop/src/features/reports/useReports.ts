import { useQuery, useQueryClient } from "@tanstack/react-query";
import { backend } from "@/backend/backend";
import { translate } from "@/i18n";
import { queryKeys } from "@/lib/queries";
import { reportsAvailable } from "@/lib/reports";
import { toast } from "@/state/toasts";
import { useUi } from "@/state/ui";

export function useReportAccounts() {
  return useQuery({ queryKey: queryKeys.reportAccounts, queryFn: () => backend().reportAccounts() });
}

/** Whether some mailbox collects its reports in the overview; undefined until known. */
export function useReportsAvailable(): boolean | undefined {
  return reportsAvailable(useReportAccounts().data);
}

/** The overview; asks again while the engine still has unread reports (it reads 25 per call). */
export function useReportOverview(days: number) {
  return useQuery({
    queryKey: queryKeys.reportOverview(days),
    queryFn: () => backend().reportOverview(days),
    refetchInterval: (query) => ((query.state.data?.pending ?? 0) > 0 ? 1_500 : false),
    placeholderData: (previous) => previous,
  });
}

/** Saves where a mailbox's reports go; lists and counts reload through the engine's event. */
export function useSetReportsSeparate() {
  const client = useQueryClient();
  return async (accountId: string, separate: boolean) => {
    try {
      await backend().setReportsSeparate(accountId, separate);
    } catch (error) {
      toast(translate("reports.error", { reason: error instanceof Error ? error.message : String(error) }), "error");
    } finally {
      void client.invalidateQueries({ queryKey: ["reports"] });
      void client.invalidateQueries({ queryKey: queryKeys.threads });
      void client.invalidateQueries({ queryKey: queryKeys.folders });
    }
  };
}

/** Opens one report mail; the list shows reports meanwhile so it can be found there too. */
export function openReportMail(messageId: string) {
  const ui = useUi.getState();
  ui.setSection("mail");
  ui.setShowReports(true);
  ui.selectThread(`m:${messageId}`);
}
