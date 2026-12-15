import { useQueryClient } from "@tanstack/react-query";
import { useState, type FormEvent } from "react";
import { Button, Field, TextInput, Toggle } from "@uwusuite/design";
import { backend } from "@/backend/backend";
import type { Account, UwuDocsPatch } from "@/backend/types";
import { Dialog } from "@/components/ui/Dialog";
import { i18n, useT } from "@/i18n";
import { formatFullDate } from "@/lib/format";
import { queryKeys } from "@/lib/queries";
import { toast } from "@/state/toasts";
import { useUwudocsStatus } from "../uwudocs/useUwudocs";

/** Settings → Mailboxes, per mailbox whose UwUMail server can file in UwUDocs: link, automatic receipts, unlink. */
export function AccountUwudocs({ account }: { account: Account }) {
  const { t } = useT();
  const client = useQueryClient();
  const { data: status } = useUwudocsStatus(account.id);
  const [code, setCode] = useState("");
  const [url, setUrl] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [asking, setAsking] = useState(false);
  if (!status) return null;
  const address = url ?? status.url ?? "";
  const id = `uwudocs-${account.id}`;

  const save = async (patch: UwuDocsPatch, done?: string) => {
    setBusy(true);
    try {
      client.setQueryData(queryKeys.uwudocs(account.id), await backend().setUwudocs(account.id, patch));
      setCode("");
      setUrl(null);
      if (done) toast(done, "success");
    } catch (error) {
      toast(t("uwudocs.failed", { reason: error instanceof Error ? error.message : String(error) }), "error");
    } finally {
      setBusy(false);
    }
  };
  const submit = (event: FormEvent) => {
    event.preventDefault();
    const changedUrl = address.trim() && address.trim() !== status.url ? address.trim() : undefined;
    if (!status.connected) void save({ code: code.trim(), url: changedUrl }, t("uwudocs.connected"));
    else if (changedUrl) void save({ url: changedUrl }, t("uwudocs.saved"));
  };

  return (
    <div className="basis-full border-t border-hairline pt-2.5">
      <p className="text-[13.5px] font-semibold" id={`${id}-title`}>
        {t("uwudocs.title")}
      </p>
      {status.connected ? (
        <p className="text-[12px] text-muted">
          {t("uwudocs.connectedTo", { url: status.url ?? "" })}
          {status.lastSentAt !== null &&
            ` · ${t("uwudocs.lastSent", { date: formatFullDate(status.lastSentAt, i18n.language) })}`}
        </p>
      ) : (
        <p className="text-[12px] text-muted">{t("uwudocs.hint")}</p>
      )}
      {status.connected && status.lastError && (
        <p className="mt-1 text-[12px] text-danger" role="status">
          {t("uwudocs.lastError", { error: status.lastError })}
        </p>
      )}
      <form className="mt-2 flex flex-col gap-2.5" aria-labelledby={`${id}-title`} onSubmit={submit}>
        {!status.connected && (
          <Field label={t("uwudocs.code")}>
            {(fieldId, describedBy) => (
              <TextInput
                id={fieldId}
                value={code}
                required
                placeholder="uwudocs1:…"
                autoComplete="off"
                autoCorrect="off"
                autoCapitalize="none"
                spellCheck={false}
                aria-describedby={describedBy}
                onChange={(event) => setCode(event.target.value)}
              />
            )}
          </Field>
        )}
        <Field label={t("uwudocs.address")} hint={t("uwudocs.addressHint")}>
          {(fieldId, describedBy) => (
            <TextInput
              id={fieldId}
              type="url"
              value={address}
              placeholder="https://docs.example.com"
              autoComplete="off"
              autoCorrect="off"
              autoCapitalize="none"
              spellCheck={false}
              aria-describedby={describedBy}
              onChange={(event) => setUrl(event.target.value)}
            />
          )}
        </Field>
        <div className="flex flex-wrap gap-2">
          {status.connected ? (
            <>
              {url !== null && url.trim() !== (status.url ?? "") && (
                <Button size="sm" type="submit" busy={busy}>
                  {t("uwudocs.saveAddress")}
                </Button>
              )}
              <Button size="sm" variant="danger" disabled={busy} onClick={() => setAsking(true)}>
                {t("uwudocs.disconnect")}
              </Button>
            </>
          ) : (
            <Button size="sm" type="submit" busy={busy} disabled={!code.trim()}>
              {t("uwudocs.connect")}
            </Button>
          )}
        </div>
      </form>
      {status.connected && (
        <div className="mt-2.5">
          <Toggle
            checked={status.autoReceipts}
            disabled={busy}
            onChange={(on) => void save({ autoReceipts: on })}
            label={t("uwudocs.autoReceipts")}
            description={t("uwudocs.autoReceiptsDescription")}
          />
        </div>
      )}
      <Dialog
        open={asking}
        onClose={() => setAsking(false)}
        title={t("uwudocs.disconnectTitle")}
        tone="warning"
        width="sm"
        footer={
          <>
            <Button variant="ghost" autoFocus onClick={() => setAsking(false)}>
              {t("common.cancel")}
            </Button>
            <Button
              variant="danger"
              onClick={() => {
                setAsking(false);
                void save({ disconnect: true }, t("uwudocs.disconnected"));
              }}
            >
              {t("uwudocs.disconnect")}
            </Button>
          </>
        }
      >
        <p className="text-[13px] text-muted">{t("uwudocs.disconnectConfirm", { email: account.email })}</p>
      </Dialog>
    </div>
  );
}
