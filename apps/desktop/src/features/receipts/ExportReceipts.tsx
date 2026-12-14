import { Button, Field, formatDay, Segmented, Select, TextInput } from "@uwusuite/design";
import { useId, useState, type FormEvent } from "react";
import { backend, BackendError } from "@/backend/backend";
import type { ReceiptExportFormat } from "@/backend/types";
import { Dialog } from "@/components/ui/Dialog";
import { useT } from "@/i18n";
import { accountLabel } from "@/lib/accountLabel";
import { localDay, spanBetween, spanOf, type Span } from "@/lib/receipts";
import { useAccounts } from "@/lib/queries";
import { toast } from "@/state/toasts";
import { receiptErrorText, useReceiptAccounts } from "./useReceipts";

type SpanKind = "month" | "year" | "free";

/** The years a list or export offers: this one and the ones the server keeps receipts for. */
export function yearsBack(count: number, now = new Date()): number[] {
  return Array.from({ length: count }, (_, index) => now.getFullYear() - index);
}

/** January … December in the reader's language, as select options (1–12). */
export function MonthOptions({ locale }: { locale: string }) {
  return (
    <>
      {Array.from({ length: 12 }, (_, index) => (
        <option key={index} value={index + 1}>
          {formatDay(`2026-${String(index + 1).padStart(2, "0")}`, locale, { month: "long" })}
        </option>
      ))}
    </>
  );
}

/**
 * Month, year or a span of days; CSV or ZIP; business receipts only unless unticked. With more than
 * one mailbox with receipts, which one: the server makes the file of one account.
 */
export function ExportReceipts({ onClose }: { onClose: () => void }) {
  const { t, i18n } = useT();
  const { data: receiptAccounts = [] } = useReceiptAccounts();
  const { data: accounts = [] } = useAccounts();
  const [accountId, setAccountId] = useState(receiptAccounts[0]?.accountId ?? "");
  const support = receiptAccounts.find((account) => account.accountId === accountId) ?? receiptAccounts[0];
  const now = new Date();
  const [kind, setKind] = useState<SpanKind>("month");
  const [year, setYear] = useState(now.getFullYear());
  const [month, setMonth] = useState(now.getMonth() + 1);
  const [from, setFrom] = useState(`${now.getFullYear()}-01-01`);
  const [to, setTo] = useState(localDay(now));
  const formats = support?.exportFormats.length ? support.exportFormats : (["csv"] as ReceiptExportFormat[]);
  const [format, setFormat] = useState<ReceiptExportFormat>(formats[0]!);
  const [business, setBusiness] = useState(true);
  const [busy, setBusy] = useState(false);
  const formId = useId();
  const years = yearsBack(support?.retentionYears ?? 10);

  const span: Span | null =
    kind === "month" ? spanOf(year, month) : kind === "year" ? spanOf(year) : spanBetween(from, to);

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (!span || !support) return;
    setBusy(true);
    try {
      // False when the person cancelled the save dialog: the dialog stays for another go.
      if (!(await backend().exportReceipts(support.accountId, { ...span, business, format }))) return;
      toast(t("receipts.toast.exported"), "success");
      onClose();
    } catch (error) {
      const tooLarge = error instanceof BackendError && error.code === "invalid_input";
      toast(tooLarge ? t("receipts.error.tooLarge") : receiptErrorText(error), "error");
    } finally {
      setBusy(false);
    }
  };

  const yearSelect = (
    <Field label={t("receipts.exportDialog.year")}>
      {(id) => (
        <Select id={id} value={year} onChange={(event) => setYear(Number(event.target.value))}>
          {years.map((value) => (
            <option key={value} value={value}>
              {value}
            </option>
          ))}
        </Select>
      )}
    </Field>
  );

  return (
    <Dialog
      open
      onClose={onClose}
      title={t("receipts.exportDialog.title")}
      width="sm"
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            {t("common.cancel")}
          </Button>
          <Button variant="primary" type="submit" form={formId} busy={busy} disabled={!span || !support}>
            {t("receipts.exportDialog.button")}
          </Button>
        </>
      }
    >
      <form id={formId} className="flex flex-col gap-4 px-6 pt-1 pb-5" onSubmit={(event) => void submit(event)}>
        {receiptAccounts.length > 1 && (
          <Field label={t("receipts.exportDialog.account")}>
            {(id) => (
              <Select id={id} value={support?.accountId} onChange={(event) => setAccountId(event.target.value)}>
                {receiptAccounts.map(({ accountId: value }) => {
                  const account = accounts.find((a) => a.id === value);
                  return (
                    <option key={value} value={value}>
                      {account ? accountLabel(account) : value}
                    </option>
                  );
                })}
              </Select>
            )}
          </Field>
        )}
        {/* The group's name for the eye; Segmented names it for screen readers itself. */}
        <p aria-hidden className="-mb-2.5 text-meta font-semibold">
          {t("receipts.exportDialog.span")}
        </p>
        <Segmented
          label={t("receipts.exportDialog.span")}
          value={kind}
          onChange={setKind}
          className="w-full"
          options={[
            { value: "month", label: t("receipts.exportDialog.month") },
            { value: "year", label: t("receipts.exportDialog.year") },
            { value: "free", label: t("receipts.exportDialog.free") },
          ]}
        />
        {kind === "month" && (
          <div className="grid grid-cols-2 gap-3">
            <Field label={t("receipts.exportDialog.month")}>
              {(id) => (
                <Select id={id} value={month} onChange={(event) => setMonth(Number(event.target.value))}>
                  <MonthOptions locale={i18n.language} />
                </Select>
              )}
            </Field>
            {yearSelect}
          </div>
        )}
        {kind === "year" && yearSelect}
        {kind === "free" && (
          <div className="grid grid-cols-2 gap-3">
            <Field label={t("receipts.exportDialog.from")}>
              {(id) => (
                <TextInput id={id} type="date" value={from} required onChange={(e) => setFrom(e.target.value)} />
              )}
            </Field>
            <Field
              label={t("receipts.exportDialog.to")}
              error={from && to && !span ? t("receipts.exportDialog.invalid") : undefined}
            >
              {(id, describedBy) => (
                <TextInput
                  id={id}
                  type="date"
                  value={to}
                  min={from}
                  required
                  aria-describedby={describedBy}
                  aria-invalid={!span || undefined}
                  onChange={(e) => setTo(e.target.value)}
                />
              )}
            </Field>
          </div>
        )}
        {formats.length > 1 && (
          <>
            <p aria-hidden className="-mb-2.5 text-meta font-semibold">
              {t("receipts.exportDialog.format")}
            </p>
            <Segmented
              label={t("receipts.exportDialog.format")}
              value={format}
              onChange={setFormat}
              className="w-full"
              options={formats.map((value) => ({ value, label: t(`receipts.exportDialog.${value}`) }))}
            />
          </>
        )}
        <label className="flex items-start gap-2.5 text-body">
          <input
            type="checkbox"
            className="mt-1 size-4 shrink-0"
            checked={business}
            onChange={(event) => setBusiness(event.target.checked)}
          />
          {t("receipts.exportDialog.business")}
        </label>
      </form>
    </Dialog>
  );
}
