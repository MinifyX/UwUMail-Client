import {
  Button,
  EmptyState,
  Field,
  formatAmount,
  formatDay,
  Hint,
  IconButton,
  ICONS,
  Menu,
  Pill,
  ReceiptMonthHeader,
  ReceiptPurgeBadge,
  ReceiptRow,
  Select,
  Spinner,
  TextInput,
  type MenuEntry,
} from "@uwusuite/design";
import { useDeferredValue, useId, useState } from "react";
import type { Receipt } from "@/backend/types";
import { NyuScene } from "@/components/nyu/scenes";
import { useT } from "@/i18n";
import { useBackLayer } from "@/lib/backStack";
import { useIsPhone } from "@/lib/device";
import { canRemember, groupByMonth, invoiceOf, receiptData, spanOf } from "@/lib/receipts";
import { useUi } from "@/state/ui";
import { showShipment } from "../shipments/useShipments";
import { DeleteReceipt } from "./DeleteReceipt";
import { ExportReceipts, MonthOptions, yearsBack } from "./ExportReceipts";
import { saveDocument, useReceiptAccount, useReceiptActions, useReceiptLabels, useReceipts } from "./useReceipts";

function openMail(emailId: string) {
  const ui = useUi.getState();
  ui.setSection("mail");
  ui.selectThread(`m:${emailId}`);
}

const toParcels = () => useUi.getState().setSection("shipments");

/** The receipts by month with their sums, filtered by year, month, business and text; and the trash. */
export function ReceiptsView() {
  const { t } = useT();
  const phone = useIsPhone();
  const [trash, setTrash] = useState(false);
  const [exporting, setExporting] = useState(false);
  // On a phone the receipts open from the parcels (no tab of their own): back goes there.
  useBackLayer(phone && !trash, toParcels);
  useBackLayer(trash, () => setTrash(false));

  const body = (
    <div className="mx-auto flex w-full max-w-3xl flex-col gap-5 px-4 pt-4 pb-8 sm:px-6">
      <header className="flex flex-wrap items-center gap-2">
        {trash ? (
          <IconButton icon={ICONS.back} label={t("receipts.back")} onClick={() => setTrash(false)} />
        ) : (
          phone && <IconButton icon={ICONS.back} label={t("receipts.toParcels")} onClick={toParcels} />
        )}
        <h1 className="min-w-0 flex-1 basis-40 text-large leading-tight font-extrabold tracking-[-0.02em]">
          {trash ? t("receipts.trash") : t("nav.section.receipts")}
        </h1>
        {!trash && (
          <div className="flex gap-2">
            <Button icon={ICONS.delete} size="sm" variant="ghost" onClick={() => setTrash(true)}>
              {t("receipts.trash")}
            </Button>
            <Button icon={ICONS.download} size="sm" onClick={() => setExporting(true)}>
              {t("receipts.export")}
            </Button>
          </div>
        )}
      </header>
      {trash ? <Trash /> : <List />}
      {exporting && <ExportReceipts onClose={() => setExporting(false)} />}
    </div>
  );

  return phone ? (
    <section aria-label={t("nav.section.receipts")} className="h-full overflow-y-auto bg-surface">
      {body}
    </section>
  ) : (
    <div className="flex min-h-0 flex-1 py-2 pr-3 pb-3">
      <section
        aria-label={t("nav.section.receipts")}
        className="min-w-0 flex-1 overflow-y-auto rounded-[22px] border border-hairline bg-surface"
      >
        {body}
      </section>
    </div>
  );
}

function List() {
  const { t, i18n } = useT();
  const locale = i18n.language;
  const labels = useReceiptLabels();
  const support = useReceiptAccount(undefined);
  const [year, setYear] = useState(new Date().getFullYear());
  const [month, setMonth] = useState(0);
  const [business, setBusiness] = useState(false);
  const [text, setText] = useState("");
  const query = useDeferredValue(text.trim());
  const { data, isLoading, isError, refetch } = useReceipts({
    ...spanOf(year, month || undefined),
    ...(business && { business: true }),
    ...(query && { text: query }),
  });
  const months = groupByMonth(data?.receipts ?? []);
  const filtered = month !== 0 || business || query !== "" || year !== new Date().getFullYear();

  return (
    <>
      <div role="group" aria-label={t("receipts.filter.label")} className="flex flex-wrap items-end gap-3">
        <Field label={t("receipts.filter.year")} className="w-28">
          {(id) => (
            <Select id={id} value={year} onChange={(event) => setYear(Number(event.target.value))}>
              {yearsBack(support?.retentionYears ?? 10).map((value) => (
                <option key={value} value={value}>
                  {value}
                </option>
              ))}
            </Select>
          )}
        </Field>
        <Field label={t("receipts.filter.month")} className="w-40">
          {(id) => (
            <Select id={id} value={month} onChange={(event) => setMonth(Number(event.target.value))}>
              <option value={0}>{t("receipts.filter.allMonths")}</option>
              <MonthOptions locale={locale} />
            </Select>
          )}
        </Field>
        <Field label={t("receipts.filter.search")} className="min-w-48 flex-1">
          {(id) => (
            <TextInput
              id={id}
              type="search"
              value={text}
              placeholder={t("receipts.filter.searchHint")}
              onChange={(event) => setText(event.target.value)}
            />
          )}
        </Field>
        <Pill active={business} onClick={() => setBusiness((v) => !v)} className="h-11">
          {t("receipts.filter.business")}
        </Pill>
      </div>

      {data && !data.complete && (
        <Hint tone="warning" role="status">
          {t("receipts.incomplete")}
        </Hint>
      )}
      {isLoading ? (
        <Spinner className="self-center" />
      ) : isError ? (
        <LoadFailed onRetry={() => void refetch()} />
      ) : months.length === 0 ? (
        filtered ? (
          <p className="py-8 text-center text-meta text-muted">{t("receipts.empty.filtered")}</p>
        ) : (
          <EmptyState
            art={<NyuScene name="emptyFolder" />}
            title={t("receipts.empty.title")}
            body={t("receipts.empty.body")}
          />
        )
      ) : (
        months.map(({ month: key, totals, receipts: items }) => {
          const [main, ...others] = totals;
          return (
            <section key={key} className="flex flex-col">
              <ReceiptMonthHeader
                month={key}
                total={main!.total}
                currency={main!.currency}
                locale={locale}
                labels={labels}
                level={2}
              />
              {others.length > 0 && (
                <p className="pt-1 text-right text-caption text-muted tabular-nums">
                  {t("receipts.otherTotals", {
                    list: others.map((o) => formatAmount(o.total, o.currency, locale, o.total < 0)).join(" · "),
                  })}
                </p>
              )}
              <ul className="flex flex-col divide-y divide-hairline">
                {items.map((receipt) => (
                  <li key={`${receipt.accountId}:${receipt.id}`} className="py-1">
                    <ReceiptRow
                      receipt={receiptData(receipt)}
                      locale={locale}
                      labels={labels}
                      showPayee
                      aside={
                        // The row has no date of its own; the month is the heading, the day goes here.
                        <span className="flex items-center gap-1">
                          <time dateTime={receipt.date} className="text-caption text-muted tabular-nums">
                            {formatDay(receipt.date, locale, { day: "numeric", month: "short" })}
                          </time>
                          <RowMenu receipt={receipt} />
                        </span>
                      }
                    />
                  </li>
                ))}
              </ul>
            </section>
          );
        })
      )}
    </>
  );
}

function LoadFailed({ onRetry }: { onRetry: () => void }) {
  const { t } = useT();
  return (
    <div role="alert" className="flex flex-col items-center gap-3 py-8 text-center">
      <p className="text-meta text-muted">{t("receipts.loadFailed")}</p>
      <Button size="sm" onClick={onRetry}>
        {t("common.retry")}
      </Button>
    </div>
  );
}

function RowMenu({ receipt }: { receipt: Receipt }) {
  const { t } = useT();
  const labels = useReceiptLabels();
  const actions = useReceiptActions();
  const [deleting, setDeleting] = useState(false);
  const pdf = invoiceOf(receipt);
  const mail = receipt.emailIds.at(-1);
  const shipmentId = receipt.shipmentId;
  const items: MenuEntry[] = [
    {
      label: receipt.business ? t("receipts.unmarkBusiness") : t("receipts.markBusiness"),
      icon: ICONS.work,
      onSelect: () => void actions.setBusiness(receipt, !receipt.business),
    },
    ...(canRemember(receipt)
      ? [
          {
            label: receipt.merchantRemembered ? t("receipts.forget") : t("receipts.remember"),
            icon: ICONS.pin,
            onSelect: () => void actions.remember(receipt, !receipt.merchantRemembered),
          },
        ]
      : []),
    ...(pdf
      ? [
          {
            label: labels.invoicePdf,
            icon: ICONS.file,
            onSelect: () => void saveDocument(receipt, pdf),
          },
        ]
      : []),
    ...(mail ? [{ label: t("receipts.toMail"), icon: ICONS.mail, onSelect: () => openMail(mail) }] : []),
    ...(shipmentId
      ? [
          {
            label: labels.toShipment,
            icon: ICONS.parcel,
            onSelect: () => showShipment({ accountId: receipt.accountId, id: shipmentId }),
          },
        ]
      : []),
    "separator",
    { label: t("receipts.delete"), icon: ICONS.delete, danger: true, onSelect: () => setDeleting(true) },
  ];
  return (
    <>
      <Menu
        align="end"
        items={items}
        trigger={(menu) => (
          <IconButton
            icon={ICONS.more}
            size="sm"
            label={t("receipts.actions", { payee: receipt.payee })}
            onClick={menu.toggle}
            aria-haspopup={menu["aria-haspopup"]}
            aria-expanded={menu["aria-expanded"]}
            aria-controls={menu["aria-controls"]}
          />
        )}
      />
      {deleting && <DeleteReceipt receipt={receipt} onClose={() => setDeleting(false)} />}
    </>
  );
}

/** Deleted business receipts, each with the day it goes for good and a way back. */
function Trash() {
  const { t, i18n } = useT();
  const labels = useReceiptLabels();
  const support = useReceiptAccount(undefined);
  const { data, isLoading, isError, refetch } = useReceipts({ trashed: true });
  const receipts = data?.receipts;
  const actions = useReceiptActions();
  const [busy, setBusy] = useState<string | null>(null);
  const hintId = useId();
  const restore = async (receipt: Receipt) => {
    setBusy(receipt.id);
    await actions.restore(receipt);
    setBusy(null);
  };
  return (
    <>
      <Hint tone="info" id={hintId}>
        {t("receipts.trashHint", { days: support?.graceDays ?? 30 })}
      </Hint>
      {isLoading ? (
        <Spinner className="self-center" />
      ) : isError ? (
        <LoadFailed onRetry={() => void refetch()} />
      ) : !receipts?.length ? (
        <p className="py-8 text-center text-meta text-muted">{t("receipts.empty.trash")}</p>
      ) : (
        <ul aria-describedby={hintId} className="flex flex-col divide-y divide-hairline">
          {receipts.map((receipt) => (
            <li key={`${receipt.accountId}:${receipt.id}`} className="flex flex-col gap-1.5 py-2">
              <ReceiptRow
                receipt={receiptData(receipt)}
                locale={i18n.language}
                labels={labels}
                showPayee
                aside={
                  <Button
                    size="sm"
                    variant="ghost"
                    icon={ICONS.undo}
                    busy={busy === receipt.id}
                    onClick={() => void restore(receipt)}
                  >
                    {t("receipts.restore")}
                  </Button>
                }
              />
              {receipt.purgeAfter && (
                <ReceiptPurgeBadge
                  purgeAfter={receipt.purgeAfter}
                  locale={i18n.language}
                  labels={labels}
                  className="self-start"
                />
              )}
            </li>
          ))}
        </ul>
      )}
    </>
  );
}
