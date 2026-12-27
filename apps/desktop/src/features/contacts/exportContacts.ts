import { backend } from "@/backend/backend";
import { translate } from "@/i18n";
import { toast } from "@/state/toasts";

/** Saves contacts as one vCard file; quiet when the person cancels the save dialog. */
export async function exportContacts(ids: string[], name: string) {
  try {
    if (await backend().exportContacts(ids, name)) toast(translate("contacts.toast.exported"), "success");
  } catch (error) {
    const reason = error instanceof Error ? error.message : String(error);
    toast(translate("contacts.toast.failed", { reason }), "error");
  }
}
