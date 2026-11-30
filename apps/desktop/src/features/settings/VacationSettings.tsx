import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { Button, Field, TextArea, TextInput, Toggle } from "@uwusuite/design";
import { backend } from "@/backend/backend";
import type { VacationResponse } from "@/backend/types";
import { useT } from "@/i18n";
import { useAccounts } from "@/lib/queries";
import { toast } from "@/state/toasts";

/** RFC 3339 UTC for a local `<input type="datetime-local">` value. */
function toUtc(local: string): string | null {
  if (!local) return null;
  const date = new Date(local);
  return Number.isNaN(date.getTime()) ? null : date.toISOString();
}

/** A local `<input>` value for an RFC 3339 UTC string. */
function toLocal(utc?: string | null): string {
  if (!utc) return "";
  const date = new Date(utc);
  if (Number.isNaN(date.getTime())) return "";
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}T${pad(date.getHours())}:${pad(date.getMinutes())}`;
}

function VacationForm({ accountId, initial }: { accountId: string; initial: VacationResponse | null }) {
  const { t } = useT();
  const client = useQueryClient();
  const [form, setForm] = useState<VacationResponse>({
    enabled: initial?.enabled ?? false,
    fromDate: initial?.fromDate ?? null,
    toDate: initial?.toDate ?? null,
    subject: initial?.subject ?? "",
    textBody: initial?.textBody ?? "",
  });
  const [busy, setBusy] = useState(false);
  const change = (patch: Partial<VacationResponse>) => setForm((current) => ({ ...current, ...patch }));

  const save = async () => {
    if (form.fromDate && form.toDate && form.fromDate > form.toDate) {
      toast(t("vacation.badRange"), "error");
      return;
    }
    setBusy(true);
    try {
      await backend().saveVacationResponse(accountId, {
        ...form,
        subject: form.subject.trim().slice(0, 200),
        textBody: form.textBody.slice(0, 20_000),
      });
      await client.invalidateQueries({ queryKey: ["vacation", accountId] });
      toast(t("vacation.saved"), "success");
    } catch (error) {
      toast(t("vacation.failed", { reason: error instanceof Error ? error.message : String(error) }), "error");
    } finally {
      setBusy(false);
    }
  };

  return (
    <>
      <Toggle
        checked={form.enabled}
        onChange={(enabled) => change({ enabled })}
        label={t("vacation.enabled")}
        description={t("vacation.enabledHint")}
      />
      <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
        <Field label={t("vacation.from")}>
          {(id) => (
            <TextInput
              id={id}
              type="datetime-local"
              value={toLocal(form.fromDate)}
              onChange={(event) => change({ fromDate: toUtc(event.target.value) })}
            />
          )}
        </Field>
        <Field label={t("vacation.to")}>
          {(id) => (
            <TextInput
              id={id}
              type="datetime-local"
              value={toLocal(form.toDate)}
              onChange={(event) => change({ toDate: toUtc(event.target.value) })}
            />
          )}
        </Field>
      </div>
      <Field label={t("vacation.subject")}>
        {(id) => (
          <TextInput id={id} value={form.subject} onChange={(event) => change({ subject: event.target.value })} />
        )}
      </Field>
      <Field label={t("vacation.body")}>
        {(id) => (
          <TextArea
            id={id}
            rows={5}
            value={form.textBody}
            onChange={(event) => change({ textBody: event.target.value })}
          />
        )}
      </Field>
      <Button size="sm" busy={busy} onClick={() => void save()}>
        {t("vacation.save")}
      </Button>
    </>
  );
}

/** Out-of-office replies on JMAP servers that offer VacationResponse. */
export function VacationSettings() {
  const { t } = useT();
  const { data: accounts = [] } = useAccounts();
  const jmap = accounts.filter((a) => a.protocol === "jmap");
  const [accountId, setAccountId] = useState("");
  const selected = jmap.find((a) => a.id === accountId)?.id ?? jmap[0]?.id ?? "";
  const { data, isError } = useQuery({
    queryKey: ["vacation", selected],
    enabled: Boolean(selected),
    queryFn: () => backend().vacationResponse(selected),
  });

  if (jmap.length === 0) {
    return <div className="border-b border-hairline py-4 text-[13px] text-muted">{t("vacation.noServer")}</div>;
  }

  return (
    <div className="flex flex-col gap-3 border-b border-hairline py-4">
      <p className="text-[13px] font-bold">{t("vacation.title")}</p>
      <p className="text-[12px] text-muted">{t("vacation.hint")}</p>
      {jmap.length > 1 && (
        <Field label={t("vacation.account")}>
          {(id) => (
            <select
              id={id}
              className="w-full rounded-xl border border-hairline bg-canvas px-3 py-2 text-[13px]"
              value={selected}
              onChange={(event) => setAccountId(event.target.value)}
            >
              {jmap.map((account) => (
                <option key={account.id} value={account.id}>
                  {account.email}
                </option>
              ))}
            </select>
          )}
        </Field>
      )}
      {isError ? (
        <p className="text-[12px] text-danger-ink">{t("vacation.loadFailed")}</p>
      ) : !data ? (
        <p className="text-[12px] text-muted">{t("vacation.loading")}</p>
      ) : (
        <VacationForm key={`${selected}:${data ? 1 : 0}`} accountId={selected} initial={data} />
      )}
    </div>
  );
}
