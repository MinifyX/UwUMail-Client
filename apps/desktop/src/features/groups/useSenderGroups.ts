import { useQuery } from "@tanstack/react-query";
import { create } from "zustand";
import { backend } from "@/backend/backend";
import type { Address, SenderGroup } from "@/backend/types";
import { translate } from "@/i18n";
import { queryKeys } from "@/lib/queries";
import { matchesRule } from "@/lib/senderGroups";
import { toast } from "@/state/toasts";
import { useUi } from "@/state/ui";

export function useSenderGroups() {
  return useQuery({ queryKey: queryKeys.senderGroups, queryFn: () => backend().senderGroups() });
}

/** What the group dialog is open for: putting senders in a group, or a group's name and icon. */
export type GroupRequest = { kind: "assign"; senders: Address[] } | { kind: "edit"; group: SenderGroup };

export const useGroupDialog = create<{
  request: GroupRequest | null;
  open: (request: GroupRequest) => void;
  close: () => void;
}>()((set) => ({
  request: null,
  open: (request) => set({ request }),
  close: () => set({ request: null }),
}));

export function openGroup(groupId: string) {
  const ui = useUi.getState();
  ui.setSection("mail");
  ui.setView({ kind: "group", groupId });
}

const errorText = (error: unknown) => (error instanceof Error ? error.message : String(error));

/**
 * Takes senders out of a group (the rules that take them in, so a domain rule goes as a whole);
 * their mail is back in the inbox. The engine's `mail:changed` reloads lists and counts.
 */
export async function removeFromGroup(group: SenderGroup, emails: string[]) {
  const rules = group.rules.filter((rule) => emails.some((email) => matchesRule(rule, email)));
  if (rules.length === 0) return;
  try {
    for (const rule of rules) await backend().removeGroupRule(group.id, rule);
    const undo = () =>
      void Promise.all(rules.map((rule) => backend().addGroupRule(group.id, rule))).catch((error: unknown) =>
        toast(errorText(error), "error"),
      );
    toast(translate("groups.removed", { name: group.name, count: rules.length }), "success", undefined, {
      duration: 8000,
      action: { label: translate("toast.undo"), run: undo },
    });
  } catch (error) {
    toast(errorText(error), "error");
  }
}

export { errorText as groupErrorText };
