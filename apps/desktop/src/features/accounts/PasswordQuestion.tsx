import { useState, type FormEvent } from "react";
import { Button } from "@uwusuite/design";
import { backend } from "@/backend/backend";
import { Dialog } from "@/components/ui/Dialog";
import { useT } from "@/i18n";
import { toast } from "@/state/toasts";
import { usePasswordPrompt } from "./PasswordPrompt";

/**
 * The server refused a mailbox's password: ask for the new one here, verify it with the server
 * (the engine does nothing until it works), and carry on. No deleting and re-adding the mailbox.
 */
export function PasswordQuestion() {
  const { t } = useT();
  const pending = usePasswordPrompt((s) => s.pending);
  const close = usePasswordPrompt((s) => s.answer);
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (!pending || !password.trim()) return;
    setBusy(true);
    setError(null);
    try {
      await backend().setAccountPassword(pending.accountId, password.trim());
      setPassword("");
      close();
      toast(t("account.passwordUpdated"), "success");
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : String(reason));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog
      open={pending !== null}
      onClose={() => {
        setPassword("");
        setError(null);
        close();
      }}
      width="sm"
    >
      {pending && (
        <form onSubmit={(event) => void submit(event)} className="flex flex-col gap-3 px-6 pt-2 pb-6">
          <h2 className="text-[18px] font-extrabold text-balance">{t("account.passwordTitle")}</h2>
          <p className="text-[13.5px] text-muted">
            {pending.message
              ? t("account.passwordBody", { email: pending.email })
              : t("account.passwordManual", { email: pending.email })}
          </p>
          <label className="flex flex-col gap-1 text-[12.5px] font-semibold">
            {t("account.password")}
            <input
              autoFocus
              type="password"
              autoComplete="current-password"
              value={password}
              onChange={(event) => {
                setPassword(event.target.value);
                setError(null);
              }}
              className="h-10 rounded-control border border-line bg-surface px-3 text-[14px] font-normal focus:border-pink focus:shadow-focus focus:outline-none"
            />
          </label>
          {error && <p className="text-[12.5px] text-danger-ink">{error}</p>}
          <div className="flex flex-wrap justify-end gap-2 pt-1">
            <Button
              type="button"
              variant="ghost"
              onClick={() => {
                setPassword("");
                setError(null);
                close();
              }}
            >
              {t("common.cancel")}
            </Button>
            <Button type="submit" variant="primary" busy={busy} disabled={!password.trim()}>
              {t("account.passwordUpdate")}
            </Button>
          </div>
        </form>
      )}
    </Dialog>
  );
}
