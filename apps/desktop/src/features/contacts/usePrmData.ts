import { useInfiniteQuery, useQuery, useQueryClient } from "@tanstack/react-query";
import { backend } from "@/backend/backend";
import type {
  ContactEntry,
  ContactEntryInput,
  ContactPrivate,
  ContactRecord,
  ContactsAccount,
  PrmSettings,
} from "@/backend/types";
import { translate } from "@/i18n";
import { queryKeys } from "@/lib/queries";
import { toast } from "@/state/toasts";
import { useContactsAccounts } from "./useContactsData";

/** The accounts whose server keeps people data (`urn:uwumail:jmap:prm`); empty without any. */
export function usePrmAccounts(): ContactsAccount[] {
  const { data: accounts = [] } = useContactsAccounts();
  return accounts.filter((account) => account.prm);
}

export function useContactEntries(contactId: string | null, enabled = true) {
  return useQuery({
    queryKey: [...queryKeys.contactEntries, contactId],
    queryFn: () => backend().contactEntries(contactId!),
    enabled: enabled && contactId !== null,
  });
}

export function useContactMails(contactId: string, enabled = true) {
  return useInfiniteQuery({
    queryKey: [...queryKeys.contactMails, contactId],
    queryFn: ({ pageParam }) => backend().contactMails(contactId, pageParam),
    initialPageParam: 0,
    getNextPageParam: (page) => page.next ?? undefined,
    enabled,
  });
}

const reason = (error: unknown) => (error instanceof Error ? error.message : String(error));

/** Star, archive, stay in touch and the entries, with the toasts and the refresh after each. */
export function usePrmActions() {
  const client = useQueryClient();
  // Entries and mails sit under the contacts' key, so this refreshes them too (a mirror, the last contact).
  const refresh = () => client.invalidateQueries({ queryKey: queryKeys.contacts });

  const run = async (work: () => Promise<unknown>, done?: string): Promise<boolean> => {
    try {
      await work();
      await refresh();
      if (done) toast(translate(done), "success");
      return true;
    } catch (error) {
      toast(translate("contacts.toast.failed", { reason: reason(error) }), "error");
      await refresh();
      return false;
    }
  };

  return {
    setPrivate: (
      contact: ContactRecord,
      patch: Partial<Pick<ContactPrivate, "favorite" | "archived" | "stayInTouchDays">>,
    ) =>
      run(
        () => backend().updateContactPrivate(contact.id, patch),
        "archived" in patch ? (patch.archived ? "prm.toast.archived" : "prm.toast.unarchived") : undefined,
      ),
    saveEntry: (before: ContactEntry | null, input: ContactEntryInput) =>
      run(
        () => (before ? backend().updateContactEntry(before, input) : backend().createContactEntry(input)),
        "prm.toast.saved",
      ),
    removeEntry: (entry: ContactEntry) => run(() => backend().deleteContactEntry(entry.id), "prm.toast.deleted"),
  };
}

/** Which calendars activities and reminders of an account go to. */
export function usePrmSettings(accountId: string | null) {
  return useQuery({
    queryKey: [...queryKeys.prmSettings, accountId],
    queryFn: () => backend().prmSettings(accountId!),
    enabled: accountId !== null,
  });
}

export function useSavePrmSetting(accountId: string) {
  const client = useQueryClient();
  return async (settings: PrmSettings) => {
    try {
      await backend().setPrmSettings(accountId, settings);
    } catch (error) {
      toast(translate("contacts.toast.failed", { reason: reason(error) }), "error");
    }
    await client.invalidateQueries({ queryKey: queryKeys.prmSettings });
  };
}
