import { useQuery } from "@tanstack/react-query";
import { backend } from "@/backend/backend";
import type { McpApproval } from "@/backend/types";
import { queryKeys } from "@/lib/queries";

/** Whether an approval still waits for the person: pending and not past its time. */
export function isWaiting(approval: McpApproval, now = Date.now()): boolean {
  return approval.status === "pending" && Date.parse(approval.expiresAt) > now;
}

/**
 * The approvals of every mailbox whose server has AI assistants (`urn:uwumail:jmap:mcp`); none for
 * the others. Read again when the engine says they changed (`approvals:changed`).
 */
export function useApprovals() {
  const query = useQuery({
    queryKey: queryKeys.mcpApprovals,
    queryFn: () => backend().mcpApprovals(),
    staleTime: 30_000,
    refetchInterval: 5 * 60_000,
  });
  const approvals = query.data ?? [];
  return { approvals, waiting: approvals.filter((approval) => isWaiting(approval)), loading: query.isLoading };
}
