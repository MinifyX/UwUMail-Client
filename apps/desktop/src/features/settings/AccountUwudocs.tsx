import { useQueryClient } from "@tanstack/react-query";
import { useRef, useState, type ComponentProps, type FormEvent } from "react";
import { Button, Field, Segmented, TextInput } from "@uwusuite/design";
import { backend } from "@/backend/backend";
import type { Account, UwuDocsKind, UwuDocsPatch } from "@/backend/types";
import { Dialog } from "@/components/ui/Dialog";
import { i18n, useT } from "@/i18n";
import { keepFocus } from "@/lib/focus";
import { formatFullDate } from "@/lib/format";
import { queryKeys } from "@/lib/queries";
import { toast } from "@/state/toasts";
import { FILING_NAMES, useFilingKinds, useUwudocsStatus } from "../uwudocs/useUwudocs";

const EMPTY = { code: "", url: "", token: "", organizationId: "" };

/** Settings → Mailboxes, per mailbox whose UwUMail server can file documents: link with a service, unlink. */
export function AccountUwudocs({ account }: { account: Account }) {
  const { t } = useT();
  const client = useQueryClient();
  const kinds = useFilingKinds(account.id);
  const { data: status } = useUwudocsStatus(account.id);
  const [chosen, setChosen] = useState<UwuDocsKind | null>(null);
  const [form, setForm] = useState(EMPTY);
  const [busy, setBusy] = useState(false);
  const [asking, setAsking] = useState(false);
  const title = useRef<HTMLParagraphElement>(null);
  if (!status) return null;
  const connected = status.connected ? (status.kind ?? "uwudocs") : null;
  const kind = connected ?? chosen ?? kinds[0] ?? "uwudocs";
  const id = `uwudocs-${account.id}`;

  const save = async (patch: UwuDocsPatch, done?: string) => {
    const giveBack = keepFocus(() => title.current);
    setBusy(true);
    try {
      client.setQueryData(queryKeys.uwudocs(account.id), await backend().setUwudocs(account.id, patch));
      // What was filed belongs to the connection it went out over.
      void client.invalidateQueries({ queryKey: ["uwudocsFiled"] });
      setForm(EMPTY);
      if (done) toast(done, "success");
    } catch (error) {
      toast(error instanceof Error ? error.message : String(error), "error");
    } finally {
      setBusy(false);
      giveBack();
    }
  };
  const field = (name: keyof typeof EMPTY) => ({
    value: form[name],
    onChange: (value: string) => setForm((current) => ({ ...current, [name]: value })),
  });
  const submit = (event: FormEvent) => {
    event.preventDefault();
    const url = form.url.trim();
    const token = form.token.trim();
    const done = t("uwudocs.connected", { service: FILING_NAMES[kind] });
    if (connected) void save({ url }, t("uwudocs.saved"));
    else if (kind === "uwudocs") void save({ code: form.code.trim(), ...(url ? { url } : {}) }, done);
    else if (kind === "paperless") void save({ kind, url, token }, done);
    else void save({ kind, url, token, organizationId: form.organizationId.trim() }, done);
  };

  return (
    <div className="basis-full border-t border-hairline pt-2.5">
      <p ref={title} className="text-[13.5px] font-semibold" id={`${id}-title`}>
        {t("uwudocs.title")}
      </p>
      {connected ? (
        <div className="text-[12px] break-words text-muted">
          <p>
            {t("uwudocs.connected", { service: FILING_NAMES[connected] })}
            {status.url && ` · ${status.url}`}
          </p>
          {status.organizationId && (
            <p>
              {t("uwudocs.organizationId")}: {status.organizationId}
            </p>
          )}
          {status.lastSentAt !== null && (
            <p>{t("uwudocs.lastSent", { time: formatFullDate(status.lastSentAt, i18n.language) })}</p>
          )}
        </div>
      ) : (
        <p className="text-[12px] text-muted">{t("uwudocs.intro")}</p>
      )}
      {connected && status.lastError && (
        <p className="mt-1 text-[12px] text-danger-ink" role="status">
          {t("uwudocs.lastError", { error: status.lastError })}
        </p>
      )}
      <form className="mt-2 flex flex-col gap-2.5" aria-labelledby={`${id}-title`} onSubmit={submit}>
        {!connected && kinds.length > 1 && (
          <Segmented
            label={t("uwudocs.service")}
            value={kind}
            options={kinds.map((value) => ({ value, label: FILING_NAMES[value] }))}
            onChange={(value) => {
              setChosen(value);
              // A token typed for one service has no business in another.
              setForm(EMPTY);
            }}
          />
        )}
        {!connected && kind === "uwudocs" && (
          <Entry
            label={t("uwudocs.code")}
            hint={t("uwudocs.codeHint")}
            placeholder="uwudocs1:…"
            required
            {...field("code")}
          />
        )}
        {kind === "uwudocs" && (
          <Entry
            label={t(connected ? "uwudocs.newAddress" : "uwudocs.url")}
            hint={t("uwudocs.urlHint")}
            type="url"
            required={connected !== null}
            {...field("url")}
          />
        )}
        {!connected && kind !== "uwudocs" && (
          <>
            <Entry
              label={t("uwudocs.address")}
              placeholder={`https://${kind}.example.com`}
              type="url"
              required
              {...field("url")}
            />
            <Entry
              label={t("uwudocs.token")}
              hint={t(`uwudocs.tokenHint.${kind}`)}
              type="password"
              required
              {...field("token")}
            />
          </>
        )}
        {!connected && kind === "papra" && (
          <Entry
            label={t("uwudocs.organizationId")}
            hint={t("uwudocs.organizationIdHint")}
            required
            {...field("organizationId")}
          />
        )}
        <div className="flex flex-wrap gap-2">
          {(!connected || form.url.trim()) && (
            <Button size="sm" type="submit" busy={busy}>
              {t(connected ? "uwudocs.saveAddress" : "uwudocs.connect")}
            </Button>
          )}
          {connected && (
            <Button size="sm" variant="danger" disabled={busy} onClick={() => setAsking(true)}>
              {t("uwudocs.disconnect")}
            </Button>
          )}
        </div>
      </form>
      <Dialog
        open={asking}
        onClose={() => setAsking(false)}
        title={t("uwudocs.disconnectTitle", { service: FILING_NAMES[kind] })}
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
                void save({ disconnect: true }, t("uwudocs.disconnected", { service: FILING_NAMES[kind] }));
              }}
            >
              {t("uwudocs.disconnect")}
            </Button>
          </>
        }
      >
        <p className="px-6 pt-1 pb-5 text-[13px] text-muted">
          {t("uwudocs.disconnectConfirm", {
            email: account.email,
            service: FILING_NAMES[kind],
          })}
        </p>
      </Dialog>
    </div>
  );
}

function Entry({
  label,
  hint,
  onChange,
  ...input
}: { label: string; hint?: string; onChange: (value: string) => void } & Omit<
  ComponentProps<typeof TextInput>,
  "onChange"
>) {
  return (
    <Field label={label} hint={hint}>
      {(fieldId, describedBy) => (
        <TextInput
          {...input}
          id={fieldId}
          // Browsers ignore "off" on password fields and would fill in the mail login.
          autoComplete={input.type === "password" ? "new-password" : "off"}
          autoCorrect="off"
          autoCapitalize="none"
          spellCheck={false}
          aria-describedby={describedBy}
          onChange={(event) => onChange(event.target.value)}
        />
      )}
    </Field>
  );
}
