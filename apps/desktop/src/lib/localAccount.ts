/**
 * The device-local folder account. Its id is reserved and shared with the engine
 * (`crates/uumail-core/src/local.rs`); its mail lives only on this computer and
 * never joins the unified views with the servers' mail.
 */
export const LOCAL_ACCOUNT_ID = "__local__";

export function isLocalAccount(id: string | null | undefined): boolean {
  return id === LOCAL_ACCOUNT_ID;
}

/** A name for the local account in the person's language. */
export function localAccountName(language: string): string {
  return language.startsWith("zh") ? "本地文件夹" : "Local Folders";
}
