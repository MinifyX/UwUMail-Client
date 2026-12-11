import { useQueryClient } from "@tanstack/react-query";
import { create } from "zustand";
import { backend, BackendError } from "@/backend/backend";
import type { Account, ThreadPage, ThreadSummary } from "@/backend/types";
import { translate } from "@/i18n";
import { assigneeKeyword, assigneesIn } from "@/lib/assignment";
import { queryKeys } from "@/lib/queries";
import { toast } from "@/state/toasts";
import { useSelectionActions } from "../mail/selection";

/** Assigning and done marks are offered in shared mailboxes that may be changed. */
export function marksShown(account: Pick<Account, "parentId" | "readOnly"> | undefined): boolean {
  return !!account?.parentId && !account.readOnly;
}

/**
 * Whether the mailbox's server keeps the marks. Exchange keeps no own keywords over IMAP
 * (MS-STANXIMAP 2.2.4): Microsoft 365 work mailboxes keep them as Outlook categories instead,
 * personal Microsoft accounts (outlook.com, hotmail, live; as `shared::is_personal_address`) can't.
 */
export function keepsMarks(account: Pick<Account, "auth" | "protocol" | "email"> | undefined): boolean {
  if (!account) return false;
  const domain = account.email.split("@").pop()?.toLowerCase() ?? "";
  return !(account.auth === "microsoft" && account.protocol === "imap" && /^(hotmail|live|outlook)\./.test(domain));
}

/** The name "Mir" assigns: the signed-in person's, from the account the shared mailbox hangs under. */
export function myName(accounts: readonly Account[], accountId: string | undefined): string {
  const account = accounts.find((a) => a.id === accountId);
  const owner = accounts.find((a) => a.id === account?.parentId) ?? account;
  return owner?.displayName.trim() || owner?.email.split("@")[0] || "";
}

/** People mail of a mailbox is already assigned to, from the lists loaded so far. */
export function useKnownAssignees(accountId: string | undefined): string[] {
  const client = useQueryClient();
  const pages = client
    .getQueriesData<{ pages: ThreadPage[] }>({ queryKey: queryKeys.threads })
    .flatMap(([, data]) => data?.pages ?? []);
  const threads: ThreadSummary[] = pages.flatMap((page) => page.threads);
  return assigneesIn(threads.filter((t) => accountId && t.accountIds.includes(accountId)).map((t) => t.keywords));
}

/** What the assign dialog is open for: conversations of one mailbox. */
export const useAssignDialog = create<{
  request: { threadIds: string[]; accountId: string } | null;
  open: (threadIds: string[], accountId: string) => void;
  close: () => void;
}>()((set) => ({
  request: null,
  open: (threadIds, accountId) => set({ request: threadIds.length > 0 ? { threadIds, accountId } : null }),
  close: () => set({ request: null }),
}));

function errorText(error: unknown) {
  if (error instanceof BackendError && error.code === "not_supported") return translate("assign.unsupported");
  return error instanceof Error ? error.message : String(error);
}

/** Assigns whole conversations or marks them done; the change goes to the server for everyone. */
export function useAssignActions() {
  const client = useQueryClient();
  const selection = useSelectionActions();

  const run = async (threadIds: readonly string[], change: (ids: string[]) => Promise<void>, done: string) => {
    try {
      const ids = (await selection.messagesOf([...threadIds])).map((m) => m.id);
      await change(ids);
      toast(done, "success");
    } catch (error) {
      toast(errorText(error), "error");
    } finally {
      void client.invalidateQueries({ queryKey: queryKeys.threads });
      void client.invalidateQueries({ queryKey: queryKeys.thread });
    }
  };

  /** `name` null takes the assignment off. */
  const assign = (threadIds: readonly string[], name: string | null) => {
    const keyword = name === null ? null : assigneeKeyword(name);
    if (name !== null && !keyword) {
      toast(translate("assign.nameInvalid"), "error");
      return Promise.resolve();
    }
    return run(
      threadIds,
      (ids) => backend().setAssignee(ids, keyword),
      name === null ? translate("assign.removed") : translate("assign.assigned", { name: name.trim() }),
    );
  };

  const setDone = (threadIds: readonly string[], done: boolean) =>
    run(
      threadIds,
      (ids) => backend().setDone(ids, done),
      translate(done ? "assign.doneToast" : "assign.openToast", { count: threadIds.length }),
    );

  return { assign, setDone };
}
