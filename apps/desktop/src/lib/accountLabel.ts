import type { Account } from "@/backend/types";
import { translate } from "@/i18n";
import { isLocalAccount } from "./localAccount";

/** What a mailbox is called in UUMail: its own name, or its address when it has none. */
export function accountLabel(account: Pick<Account, "name" | "email"> & { id?: string }): string {
  // The device's own folders carry a name this build can say in the person's language.
  if (isLocalAccount(account.id)) return translate("account.local");
  return account.name?.trim() || account.email;
}

/** Whether the mailbox has a name of its own, other than its address. */
export function hasOwnName(account: Pick<Account, "name" | "email">): boolean {
  const name = account.name?.trim();
  return Boolean(name) && name!.toLowerCase() !== account.email.toLowerCase();
}

/** A shared mailbox under its account: its own name, else the name the server gives it, else its address. */
export function sharedMailboxLabel(account: Pick<Account, "name" | "email" | "displayName">): string {
  return hasOwnName(account) ? account.name.trim() : account.displayName || account.email;
}
