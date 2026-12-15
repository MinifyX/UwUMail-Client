import {
  Button,
  EmptyState,
  Field,
  formatAmount,
  formatDay,
  Hint,
  Icon,
  ICONS,
  Segmented,
  Select,
  Spinner,
  Tag,
  TextInput,
} from "@uwusuite/design";
import { useQuery } from "@tanstack/react-query";
import clsx from "clsx";
import { useDeferredValue, useId, useState, type ReactNode } from "react";
import type { Receipt, ReceiptDocument, ReceiptKind, UwuDocsDocument, UwuDocsLibrary } from "@/backend/types";
import { backend } from "@/backend/backend";
import { NyuScene } from "@/components/nyu/scenes";
import { Avatar } from "@/components/ui/Avatar";
import { useT } from "@/i18n";
import { invoiceOf, spanOf } from "@/lib/receipts";
import { useUi } from "@/state/ui";
import { AttachmentPreview } from "../attachments/previews";
import { showShipment } from "../shipments/useShipments";
import { ExportReceipts, MonthOptions, yearsBack } from "./ExportReceipts";
import { LoadFailed, RowMenu, Trash } from "./ReceiptsView";
import {
  docDate,
  docTitle,
  fileReceipt,
  fileReceipts,
  partOfReceipt,
  useUwudocsActions,
  useUwudocsLibraries,
} from "../uwudocs/useUwudocs";
import { saveDocument, useReceiptAccount, useReceiptActions, useReceiptLabels, useReceipts } from "./useReceipts";
import { DocDetail, kindName, UwudocsLogin } from "./UwudocsParts";

const keyOf = (receipt: Receipt) => `${receipt.accountId}:${receipt.id}`;

type View = "all" | "business" | "noPdf" | "notFiled";
const KINDS: ReceiptKind[] = ["payment", "invoice", "refund"];

/** A UwUDocs document with the mailbox it came through. */
interface Doc {
  library: UwuDocsLibrary;
  document: UwuDocsDocument;
}

/** One line of the list: a receipt (with its UwUDocs document when it was filed), or a document alone. */
interface Row {
  key: string;
  /** `YYYY-MM-DD`. */
  date: string;
  receipt?: Receipt;
  doc?: Doc;
  /** The server filed (part of) the receipt in UwUDocs. */
  filed: boolean;
}

function openMail(emailId: string) {
  const ui = useUi.getState();
  ui.setSection("mail");
  ui.selectThread(`m:${emailId}`);
}

/** The currency most receipts use, and their sum in it; the rest as a second line. */
function sumOf(receipts: Receipt[], locale: string) {
  const sums = new Map<string, { total: number; count: number }>();
  for (const { currency, amount } of receipts) {
    const sum = sums.get(currency) ?? { total: 0, count: 0 };
    sums.set(currency, { total: sum.total + amount, count: sum.count + 1 });
  }
  const [main, ...others] = [...sums]
    .sort(([a, x], [b, y]) => y.count - x.count || a.localeCompare(b))
    .map(([currency, { total }]) => ({ currency, total }));
  return {
    main: main ? formatAmount(main.total, main.currency, locale, main.total < 0) : formatAmount(0, "EUR", locale),
    currency: main?.currency ?? "EUR",
    others: others.map((o) => formatAmount(o.total, o.currency, locale, o.total < 0)).join(" · "),
  };
}

/** Receipts and UwUDocs documents as one list: a document filed from a receipt's mail joins its row. */
export function rowsOf(receipts: Receipt[], libraries: UwuDocsLibrary[]): Row[] {
  const joined = new Map<string, Doc>();
  const alone: Row[] = [];
  for (const library of libraries) {
    for (const document of library.documents) {
      const source = document.source;
      const receipt =
        source &&
        receipts.find((r) => r.accountId === library.accountId && !joined.has(keyOf(r)) && partOfReceipt(r, source));
      if (receipt) joined.set(keyOf(receipt), { library, document });
      else
        alone.push({
          key: `doc:${library.accountId}:${document.id}`,
          date: docDate(document),
          doc: { library, document },
          filed: true,
        });
    }
  }
  const rows = receipts.map((receipt) => {
    const library = libraries.find((l) => l.accountId === receipt.accountId);
    const doc = joined.get(keyOf(receipt));
    const filed = doc !== undefined || (library?.filed.some((part) => partOfReceipt(receipt, part)) ?? false);
    return { key: keyOf(receipt), date: receipt.date, receipt, doc, filed };
  });
  return [...rows, ...alone];
}

/** By month, newest first. */
function groupRows(rows: Row[]): { month: string; rows: Row[] }[] {
  const months = new Map<string, Row[]>();
  for (const row of [...rows].sort((a, b) => b.date.localeCompare(a.date))) {
    const month = row.date.slice(0, 7);
    months.set(month, [...(months.get(month) ?? []), row]);
  }
  return [...months].map(([month, items]) => ({ month, rows: items }));
}

const docMatches = (document: UwuDocsDocument, query: string) =>
  [docTitle(document), document.filename, document.fields?.sender ?? "", document.fields?.invoice_number ?? ""]
    .join(" ")
    .toLowerCase()
    .includes(query.toLowerCase());

/**
 * Desktop "Dokumente" in three columns: filters, the list by month, the chosen receipt or UwUDocs
 * document with its file. Sum tiles (receipts only) on top. UwUDocs documents join once this device
 * is logged in there; a receipt filed in UwUDocs is one row with both.
 */
export function ReceiptsDesk() {
  const { t, i18n } = useT();
  const locale = i18n.language;
  const support = useReceiptAccount(undefined);
  const now = new Date();
  const [year, setYear] = useState(now.getFullYear());
  const [month, setMonth] = useState(0);
  const [view, setView] = useState<View>("all");
  const [kind, setKind] = useState<ReceiptKind | null>(null);
  const [area, setArea] = useState<string | null>(null);
  const [trash, setTrash] = useState(false);
  const [exporting, setExporting] = useState(false);
  const [text, setText] = useState("");
  const [chosenId, setChosenId] = useState<string | null>(null);
  const [selected, setSelected] = useState<ReadonlySet<string>>(new Set());
  const [filing, setFiling] = useState(false);
  const [loginFor, setLoginFor] = useState<UwuDocsLibrary | null>(null);
  const query = useDeferredValue(text.trim());
  const { data, isLoading, isError, refetch } = useReceipts({ ...spanOf(year), ...(query && { text: query }) });
  const { data: libraries = [] } = useUwudocsLibraries();
  const docsActions = useUwudocsActions();

  const yearReceipts = data?.receipts ?? [];
  const inYear = (date: string) => Number(date.slice(0, 4)) === year;
  const all = rowsOf(
    yearReceipts,
    libraries.map((l) => ({
      ...l,
      documents: l.documents.filter((d) => inYear(docDate(d)) && (!query || docMatches(d, query))),
    })),
  );
  const inMonth = (row: Row, m: number) => Number(row.date.slice(5, 7)) === m;
  const period = month ? all.filter((r) => inMonth(r, month)) : all;
  const periodReceipts = period.flatMap((r) => (r.receipt ? [r.receipt] : []));
  const matchesView = (row: Row, value: View) =>
    value === "all"
      ? true
      : !row.receipt
        ? false
        : value === "business"
          ? row.receipt.business
          : value === "noPdf"
            ? invoiceOf(row.receipt) === null
            : !row.filed;
  const areas = libraries.flatMap((l) =>
    l.areas.map((a) => ({ ...a, key: `${l.accountId}:${a.id}`, accountId: l.accountId })),
  );
  const inArea = (row: Row) =>
    area === null ||
    (row.doc !== undefined && row.doc.document.areas.some((a) => `${row.doc!.library.accountId}:${a}` === area));
  const shown = period.filter((r) => matchesView(r, view) && (kind === null || r.receipt?.kind === kind) && inArea(r));
  const months = groupRows(shown);
  const chosen = shown.find((r) => r.key === chosenId) ?? months[0]?.rows[0];
  const filtered = month !== 0 || view !== "all" || kind !== null || area !== null || query !== "";
  const selecting = view === "notFiled";
  const selectable = shown.filter((r) => r.receipt && !r.filed);
  const chosenRows = selectable.filter((r) => selected.has(r.key));
  const fileSelected = async () => {
    setFiling(true);
    await fileReceipts(chosenRows.map((r) => r.receipt!));
    setSelected(new Set());
    setFiling(false);
    await docsActions.refresh();
  };

  return (
    <div className="flex min-h-0 flex-1 py-2 pr-3 pb-3">
      <section
        aria-label={t("receipts.desk.title")}
        className="flex min-w-0 flex-1 flex-col overflow-hidden rounded-[22px] border border-hairline bg-surface"
      >
        <header className="flex flex-wrap items-center gap-3 border-b border-hairline px-5 pt-4 pb-4">
          <div className="min-w-0 flex-1 basis-40">
            <h1 className="text-large leading-tight font-extrabold tracking-[-0.02em]">{t("receipts.desk.title")}</h1>
            {libraries.length > 0 && <p className="truncate text-caption text-muted">{t("receipts.desk.subtitle")}</p>}
          </div>
          <TextInput
            type="search"
            value={text}
            aria-label={t("receipts.filter.search")}
            placeholder={t("receipts.filter.searchHint")}
            onChange={(event) => setText(event.target.value)}
            className="w-full max-w-md"
          />
          <Button icon={ICONS.download} size="sm" onClick={() => setExporting(true)}>
            {t("receipts.export")}
          </Button>
        </header>

        {!trash && yearReceipts.length > 0 && (
          <Tiles receipts={yearReceipts} year={year} month={month} now={now} locale={locale} />
        )}

        <div className="flex min-h-0 flex-1">
          <nav
            aria-label={t("receipts.filter.label")}
            className="flex w-56 shrink-0 flex-col gap-5 overflow-y-auto border-r border-hairline px-3 py-4"
          >
            <FilterGroup title={t("receipts.desk.view")}>
              {(libraries.length > 0
                ? (["all", "business", "noPdf", "notFiled"] as const)
                : (["all", "business", "noPdf"] as const)
              ).map((value) => (
                <FilterItem
                  key={value}
                  icon={
                    value === "all"
                      ? ICONS.receipt
                      : value === "business"
                        ? ICONS.work
                        : value === "notFiled"
                          ? ICONS.document
                          : ICONS.file
                  }
                  label={t(`receipts.desk.views.${value}`)}
                  count={period.filter((r) => matchesView(r, value)).length}
                  current={!trash && view === value}
                  onClick={() => {
                    setTrash(false);
                    setView(value);
                  }}
                />
              ))}
            </FilterGroup>
            <FilterGroup title={t("receipts.desk.kind")}>
              {KINDS.map((value) => (
                <FilterItem
                  key={value}
                  icon={ICONS.file}
                  label={t(`receipts.desk.kinds.${value}`)}
                  count={periodReceipts.filter((r) => r.kind === value).length}
                  current={!trash && kind === value}
                  onClick={() => {
                    setTrash(false);
                    setKind(kind === value ? null : value);
                  }}
                />
              ))}
            </FilterGroup>
            {areas.length > 0 && (
              <FilterGroup title={t("uwudocs.docs.areas")}>
                {areas.map((value) => (
                  <FilterItem
                    key={value.key}
                    icon={ICONS.folder}
                    label={value.name}
                    count={
                      period.filter(
                        (r) => r.doc?.library.accountId === value.accountId && r.doc.document.areas.includes(value.id),
                      ).length
                    }
                    current={!trash && area === value.key}
                    onClick={() => {
                      setTrash(false);
                      setArea(area === value.key ? null : value.key);
                    }}
                  />
                ))}
              </FilterGroup>
            )}
            <FilterGroup title={t("receipts.desk.span")}>
              <Field label={t("receipts.filter.year")}>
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
              <Field label={t("receipts.filter.month")}>
                {(id) => (
                  <Select id={id} value={month} onChange={(event) => setMonth(Number(event.target.value))}>
                    <option value={0}>{t("receipts.filter.allMonths")}</option>
                    <MonthOptions locale={locale} />
                  </Select>
                )}
              </Field>
            </FilterGroup>
            <div className="mt-auto flex flex-col gap-3">
              {libraries.map((library) => (
                <LibraryStatus
                  key={library.accountId}
                  library={library}
                  several={libraries.length > 1}
                  onLogin={() => setLoginFor(library)}
                  onLogout={() => void docsActions.logout(library.accountId)}
                />
              ))}
              <FilterItem
                icon={ICONS.delete}
                label={t("receipts.trash")}
                current={trash}
                onClick={() => setTrash(true)}
              />
            </div>
          </nav>

          {trash ? (
            <div className="flex min-w-0 flex-1 flex-col gap-4 overflow-y-auto px-5 py-4">
              <Trash />
            </div>
          ) : (
            <>
              <div className="flex w-80 shrink-0 flex-col gap-4 overflow-y-auto border-r border-hairline px-3 py-4 xl:w-[26rem]">
                {data && !data.complete && (
                  <Hint tone="warning" role="status">
                    {t("receipts.incomplete")}
                  </Hint>
                )}
                {selecting && selectable.length > 0 && (
                  <div className="flex items-center gap-2 rounded-control border border-hairline px-2 py-1.5">
                    <input
                      type="checkbox"
                      className="size-4 shrink-0"
                      aria-label={t("uwudocs.docs.selectAll")}
                      checked={chosenRows.length === selectable.length}
                      ref={(box) => {
                        if (box) box.indeterminate = chosenRows.length > 0 && chosenRows.length < selectable.length;
                      }}
                      onChange={(event) =>
                        setSelected(new Set(event.target.checked ? selectable.map((r) => r.key) : []))
                      }
                    />
                    <span className="min-w-0 flex-1 truncate text-meta text-muted">
                      {chosenRows.length > 0
                        ? t("uwudocs.docs.selected", { count: chosenRows.length })
                        : t("uwudocs.docs.selectAll")}
                    </span>
                    <Button
                      size="sm"
                      variant="primary"
                      icon={ICONS.upload}
                      busy={filing}
                      disabled={chosenRows.length === 0}
                      onClick={() => void fileSelected()}
                    >
                      {t("uwudocs.file")}
                    </Button>
                  </div>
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
                  months.map(({ month: key, rows }) => (
                    <MonthGroup
                      key={key}
                      month={key}
                      rows={rows}
                      chosen={chosen}
                      onChoose={(r) => setChosenId(r.key)}
                      selected={selecting ? selected : null}
                      onSelect={(r, on) => {
                        const next = new Set(selected);
                        if (on) next.add(r.key);
                        else next.delete(r.key);
                        setSelected(next);
                      }}
                      locale={locale}
                    />
                  ))
                )}
              </div>
              <div className="min-w-0 flex-1 overflow-y-auto px-6 py-5">
                {chosen ? (
                  <ChosenDetail
                    key={chosen.key}
                    row={chosen}
                    related={shown.flatMap((r) => (r.receipt ? [r.receipt] : []))}
                    onChoose={(r) => setChosenId(keyOf(r))}
                    onLogin={setLoginFor}
                    libraries={libraries}
                    locale={locale}
                  />
                ) : (
                  <p className="py-16 text-center text-meta text-muted">{t("receipts.desk.choose")}</p>
                )}
              </div>
            </>
          )}
        </div>
      </section>
      {exporting && <ExportReceipts onClose={() => setExporting(false)} />}
      {loginFor && <UwudocsLogin library={loginFor} onClose={() => setLoginFor(null)} />}
    </div>
  );
}

/** Whether this device is logged in at the mailbox's UwUDocs, and the way in or out. */
function LibraryStatus({
  library,
  several,
  onLogin,
  onLogout,
}: {
  library: UwuDocsLibrary;
  several: boolean;
  onLogin: () => void;
  onLogout: () => void;
}) {
  const { t } = useT();
  const host = library.url.replace(/^https?:\/\//, "").replace(/\/.*$/, "");
  return (
    <section
      aria-label={t("uwudocs.title")}
      className="flex flex-col gap-1.5 rounded-control border border-hairline px-2.5 py-2 text-meta"
    >
      <p className="flex items-center gap-2 font-semibold">
        <Icon icon={ICONS.document} size="sm" className="shrink-0 text-muted" />
        <span className="min-w-0 flex-1 truncate">{several ? host : t("uwudocs.title")}</span>
      </p>
      <p className={clsx("text-caption", library.state === "failed" ? "text-danger" : "text-muted")} role="status">
        {library.state === "ok"
          ? t("uwudocs.docs.count", { count: library.documents.length })
          : library.state === "failed"
            ? (library.error ?? t("uwudocs.docs.unreachable"))
            : t(`uwudocs.docs.${library.state}`)}
      </p>
      {library.state === "ok" ? (
        <Button size="sm" variant="ghost" icon={ICONS.signOut} className="self-start" onClick={onLogout}>
          {t("uwudocs.docs.logout")}
        </Button>
      ) : library.state !== "failed" ? (
        <Button size="sm" icon={ICONS.signIn} className="self-start" onClick={onLogin}>
          {t("uwudocs.docs.loginShort")}
        </Button>
      ) : null}
    </section>
  );
}

/** The chosen row: a receipt (with a switch to its UwUDocs document), or a document alone. */
function ChosenDetail({
  row,
  related,
  onChoose,
  onLogin,
  libraries,
  locale,
}: {
  row: Row;
  related: Receipt[];
  onChoose: (receipt: Receipt) => void;
  onLogin: (library: UwuDocsLibrary) => void;
  libraries: UwuDocsLibrary[];
  locale: string;
}) {
  const { t } = useT();
  const [side, setSide] = useState<"receipt" | "doc">("receipt");
  const sides =
    row.receipt && row.doc ? (
      <Segmented
        label={t("uwudocs.docs.sides")}
        value={side}
        onChange={setSide}
        options={[
          { value: "receipt", label: t("uwudocs.docs.sideMail") },
          { value: "doc", label: t("uwudocs.docs.sideDoc") },
        ]}
        className="self-start"
      />
    ) : undefined;
  if (row.doc && (!row.receipt || side === "doc"))
    return <DocDetail library={row.doc.library} document={row.doc.document} locale={locale} aside={sides} />;
  const receipt = row.receipt!;
  return (
    <Detail
      receipt={receipt}
      related={related}
      onChoose={onChoose}
      locale={locale}
      aside={sides}
      slot={
        <UwudocsSlot
          row={row}
          library={libraries.find((l) => l.accountId === receipt.accountId)}
          onLogin={onLogin}
          onShowDoc={() => setSide("doc")}
        />
      }
    />
  );
}

/** Under a receipt: whether it is in UwUDocs, filing it, and the login to see the documents here. */
function UwudocsSlot({
  row,
  library,
  onLogin,
  onShowDoc,
}: {
  row: Row;
  library: UwuDocsLibrary | undefined;
  onLogin: (library: UwuDocsLibrary) => void;
  onShowDoc: () => void;
}) {
  const { t } = useT();
  const { refresh } = useUwudocsActions();
  const [busy, setBusy] = useState(false);
  if (!library) return null;
  const doc = row.doc?.document;
  const areaNames = (doc?.areas ?? []).map((id) => library.areas.find((a) => a.id === id)?.name).filter(Boolean);
  return (
    <div className="flex flex-wrap items-center gap-2">
      {row.filed ? (
        <p className="flex items-center gap-1.5 text-meta font-semibold text-success-ink">
          <Icon icon={ICONS.done} size="sm" />
          {[
            t("uwudocs.docs.filed"),
            ...(areaNames.length ? [t("uwudocs.docs.inArea", { area: areaNames.join(", ") })] : []),
          ].join(" · ")}
        </p>
      ) : (
        <Button
          size="sm"
          icon={ICONS.upload}
          busy={busy}
          onClick={() => {
            setBusy(true);
            void fileReceipt(row.receipt!, () => void refresh()).finally(() => setBusy(false));
          }}
        >
          {t("uwudocs.file")}
        </Button>
      )}
      {doc ? (
        <Button size="sm" variant="ghost" icon={ICONS.document} onClick={onShowDoc}>
          {t("uwudocs.docs.showDoc")}
        </Button>
      ) : (
        library.state !== "ok" &&
        library.state !== "failed" && (
          <Button size="sm" variant="ghost" icon={ICONS.signIn} onClick={() => onLogin(library)}>
            {t(library.state === "expired" ? "uwudocs.docs.loginAgain" : "uwudocs.docs.loginToSee")}
          </Button>
        )
      )}
    </div>
  );
}

function Tiles({
  receipts,
  year,
  month,
  now,
  locale,
}: {
  receipts: Receipt[];
  year: number;
  month: number;
  now: Date;
  locale: string;
}) {
  const { t } = useT();
  const thisYear = year === now.getFullYear();
  // The month the first tile names: the chosen one, else this month (or December of a past year).
  const tileMonth = month || (thisYear ? now.getMonth() + 1 : 12);
  const monthItems = receipts.filter((r) => Number(r.date.slice(5, 7)) === tileMonth);
  const period = month ? monthItems : receipts;
  const business = period.filter((r) => r.business);
  const noPdf = period.filter((r) => !invoiceOf(r));
  const all = sumOf(receipts, locale);
  const perMonth = Array.from({ length: 12 }, (_, i) =>
    receipts
      .filter((r) => Number(r.date.slice(5, 7)) === i + 1 && r.currency === all.currency)
      .reduce((sum, r) => sum + r.amount, 0),
  );
  const months = thisYear ? now.getMonth() + 1 : 12;
  const yearTotal = perMonth.reduce((a, b) => a + b, 0);
  const highest = Math.max(1, ...perMonth);
  const monthName = new Date(year, tileMonth - 1, 1).toLocaleDateString(locale, { month: "long", year: "numeric" });
  const monthSum = sumOf(monthItems, locale);
  const businessSum = sumOf(business, locale);

  return (
    <div className="grid grid-cols-4 gap-3 border-b border-hairline px-5 py-4">
      <Tile label={monthName} value={monthSum.main}>
        {[monthSum.others, t("receipts.desk.count", { count: monthItems.length })].filter(Boolean).join(" · ")}
      </Tile>
      <Tile label={t("receipts.labels.business")} value={businessSum.main}>
        {[businessSum.others, t("receipts.desk.forTax")].filter(Boolean).join(" · ")}
      </Tile>
      <Tile label={t("receipts.desk.views.noPdf")} value={String(noPdf.length)}>
        {noPdf
          .slice(0, 2)
          .map((r) => r.payee)
          .join(", ")}
      </Tile>
      <Tile
        label={t("receipts.desk.yearSpend", { year })}
        value={formatAmount(yearTotal, all.currency, locale, yearTotal < 0)}
        aside={
          <div aria-hidden className="hidden h-12 items-end gap-1 2xl:flex">
            {perMonth.map((value, i) => (
              <span
                key={i}
                className={clsx("w-2 rounded-t-sm", i + 1 === tileMonth ? "bg-accent" : "bg-accent-tint")}
                style={{ height: `${Math.max(6, (Math.max(0, value) / highest) * 100)}%` }}
              />
            ))}
          </div>
        }
      >
        {t("receipts.desk.average", {
          amount: formatAmount(Math.round(yearTotal / months), all.currency, locale, yearTotal < 0),
        })}
      </Tile>
    </div>
  );
}

function Tile({
  label,
  value,
  aside,
  children,
}: {
  label: string;
  value: string;
  aside?: ReactNode;
  children: ReactNode;
}) {
  return (
    <div className="flex min-w-0 items-end gap-3 rounded-card border border-hairline px-4 py-3">
      <div className="min-w-0 flex-1">
        <p className="truncate text-caption font-semibold tracking-wide text-muted uppercase">{label}</p>
        <p className="truncate text-large font-extrabold whitespace-nowrap tabular-nums">{value}</p>
        <p className="truncate text-caption text-muted">{children}</p>
      </div>
      {aside}
    </div>
  );
}

function FilterGroup({ title, children }: { title: string; children: ReactNode }) {
  const id = useId();
  return (
    <section aria-labelledby={id} className="flex flex-col gap-1">
      <h2 id={id} className="px-2 text-caption font-semibold tracking-wide text-muted uppercase">
        {title}
      </h2>
      {children}
    </section>
  );
}

function FilterItem({
  icon,
  label,
  count,
  current,
  onClick,
}: {
  icon: (typeof ICONS)[keyof typeof ICONS];
  label: string;
  count?: number;
  current: boolean;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      aria-pressed={current}
      onClick={onClick}
      className={clsx(
        "flex w-full items-center gap-2 rounded-control px-2 py-1.5 text-left text-meta hover:bg-accent-tint/50 focus-visible:shadow-focus focus-visible:outline-hidden",
        current && "bg-accent-tint font-semibold",
      )}
    >
      <Icon icon={icon} size="sm" className="shrink-0 text-muted" />
      <span className="min-w-0 flex-1 truncate">{label}</span>
      {count !== undefined && <span className="text-caption text-muted tabular-nums">{count}</span>}
    </button>
  );
}

function MonthGroup({
  month,
  rows,
  chosen,
  onChoose,
  selected,
  onSelect,
  locale,
}: {
  month: string;
  rows: Row[];
  chosen: Row | undefined;
  onChoose: (row: Row) => void;
  /** While choosing receipts to file: the chosen ones. */
  selected: ReadonlySet<string> | null;
  onSelect: (row: Row, on: boolean) => void;
  locale: string;
}) {
  const { t } = useT();
  const id = useId();
  const sum = sumOf(
    rows.flatMap((r) => (r.receipt ? [r.receipt] : [])),
    locale,
  );
  const [y, m] = month.split("-").map(Number);
  return (
    <section aria-labelledby={id} className="flex flex-col gap-1">
      <h2 id={id} className="flex items-baseline gap-2 px-2 text-meta font-semibold">
        <span className="flex-1">
          {new Date(y!, m! - 1, 1).toLocaleDateString(locale, { month: "long", year: "numeric" })}
        </span>
        <span className="text-caption font-normal text-muted tabular-nums">
          {[sum.main, sum.others].filter(Boolean).join(" · ")}
        </span>
      </h2>
      <ul className="flex flex-col gap-0.5">
        {rows.map((row) => (
          <li key={row.key} className="flex items-center gap-1">
            {selected && row.receipt && !row.filed && (
              <input
                type="checkbox"
                className="ml-1 size-4 shrink-0"
                aria-label={t("uwudocs.docs.select", { name: row.receipt.payee || t("receipts.desk.unknownPayee") })}
                checked={selected.has(row.key)}
                onChange={(event) => onSelect(row, event.target.checked)}
              />
            )}
            <div className="min-w-0 flex-1">
              {row.receipt ? (
                <ReceiptListRow
                  receipt={row.receipt}
                  inDocs={row.filed}
                  current={chosen?.key === row.key}
                  onClick={() => onChoose(row)}
                  locale={locale}
                />
              ) : (
                <DocListRow
                  doc={row.doc!}
                  current={chosen?.key === row.key}
                  onClick={() => onChoose(row)}
                  locale={locale}
                />
              )}
            </div>
          </li>
        ))}
      </ul>
    </section>
  );
}

function DocListRow({
  doc,
  current,
  onClick,
  locale,
}: {
  doc: Doc;
  current: boolean;
  onClick: () => void;
  locale: string;
}) {
  const { t } = useT();
  const { document, library } = doc;
  const areaNames = document.areas.map((id) => library.areas.find((a) => a.id === id)?.name).filter(Boolean);
  const sub = [document.fields?.sender, ...areaNames].filter(Boolean).join(" · ");
  return (
    <button
      type="button"
      aria-current={current ? "true" : undefined}
      onClick={onClick}
      className={clsx(
        "flex w-full items-center gap-3 rounded-control px-2 py-2 text-left hover:bg-accent-tint/50 focus-visible:shadow-focus focus-visible:outline-hidden",
        current && "bg-accent-tint",
      )}
    >
      <span aria-hidden className="grid size-9 shrink-0 place-items-center rounded-full bg-accent-tint text-accent-ink">
        <Icon icon={ICONS.document} size="sm" />
      </span>
      <span className="min-w-0 flex-1">
        <span className="block truncate text-body font-semibold">{docTitle(document)}</span>
        <span className="block truncate text-meta text-muted">{sub || t("uwudocs.title")}</span>
      </span>
      <span className="shrink-0 text-right">
        <span className="block max-w-28 truncate text-meta font-semibold">
          {typeof document.fields?.total_cents === "number"
            ? formatAmount(document.fields.total_cents, "EUR", locale)
            : document.fields?.kind && kindName(t, document.fields.kind) !== docTitle(document)
              ? kindName(t, document.fields.kind)
              : null}
        </span>
        <time dateTime={docDate(document)} className="block text-caption text-muted tabular-nums">
          {formatDay(docDate(document), locale, { day: "numeric", month: "short" })}
        </time>
      </span>
    </button>
  );
}

function PayeePicture({ receipt, size }: { receipt: Receipt; size: "list" | "lg" }) {
  if (receipt.payeeAddress)
    return (
      <Avatar
        address={{ email: receipt.payeeAddress, name: receipt.payee }}
        messageId={receipt.emailIds.at(-1)}
        size={size}
      />
    );
  return (
    <span
      aria-hidden
      className={clsx(
        "grid shrink-0 place-items-center rounded-full bg-accent-tint font-semibold text-accent-ink",
        size === "lg" ? "size-12 text-body" : "size-9 text-meta",
      )}
    >
      {(receipt.payee || "?").slice(0, 1).toUpperCase()}
    </span>
  );
}

function ReceiptListRow({
  receipt,
  inDocs,
  current,
  onClick,
  locale,
}: {
  receipt: Receipt;
  /** Filed in UwUDocs. */
  inDocs: boolean;
  current: boolean;
  onClick: () => void;
  locale: string;
}) {
  const { t } = useT();
  const sub = [receipt.invoiceRef ?? receipt.orderRef, receipt.method].filter(Boolean).join(" · ");
  return (
    <button
      type="button"
      aria-current={current ? "true" : undefined}
      onClick={onClick}
      className={clsx(
        "flex w-full items-center gap-3 rounded-control px-2 py-2 text-left hover:bg-accent-tint/50 focus-visible:shadow-focus focus-visible:outline-hidden",
        current && "bg-accent-tint",
      )}
    >
      <PayeePicture receipt={receipt} size="list" />
      <span className="min-w-0 flex-1">
        <span className="flex items-center gap-1.5">
          <span className="truncate text-body font-semibold">{receipt.payee || t("receipts.desk.unknownPayee")}</span>
          {invoiceOf(receipt) && <Icon icon={ICONS.file} size="sm" className="shrink-0 text-muted" />}
          {inDocs && (
            <Tag tone="success" className="shrink-0">
              {t("uwudocs.title")}
            </Tag>
          )}
        </span>
        <span className="block truncate text-meta text-muted">{sub || t(`receipts.desk.kinds.${receipt.kind}`)}</span>
      </span>
      <span className="shrink-0 text-right">
        <span className={clsx("block text-meta font-semibold tabular-nums", receipt.amount < 0 && "text-success-ink")}>
          {formatAmount(receipt.amount, receipt.currency, locale, receipt.amount < 0)}
        </span>
        <time dateTime={receipt.date} className="block text-caption text-muted tabular-nums">
          {formatDay(receipt.date, locale, { day: "numeric", month: "short" })}
        </time>
      </span>
    </button>
  );
}

function Detail({
  receipt,
  related,
  onChoose,
  locale,
  aside,
  slot,
}: {
  receipt: Receipt;
  related: Receipt[];
  onChoose: (receipt: Receipt) => void;
  locale: string;
  /** Above the title: the switch to its UwUDocs document. */
  aside?: ReactNode;
  /** Its UwUDocs mark and "In UwUDocs ablegen". */
  slot?: ReactNode;
}) {
  const { t } = useT();
  const labels = useReceiptLabels();
  const actions = useReceiptActions();
  const pdf = invoiceOf(receipt);
  const mail = receipt.emailIds.at(-1);
  const linked = related
    .filter((r) => keyOf(r) !== keyOf(receipt) && r.payee !== "" && r.payee === receipt.payee)
    .slice(0, 5);
  const rows: [string, ReactNode][] = [
    [t("receipts.desk.date"), formatDay(receipt.date, locale, { day: "numeric", month: "long", year: "numeric" })],
    ...(receipt.method || receipt.provider
      ? [
          [
            t("receipts.desk.method"),
            [receipt.method, receipt.provider]
              .filter((v, i, all) => v && (i === 0 || !all[0]?.toLowerCase().includes(v.toLowerCase())))
              .join(" · "),
          ] as [string, ReactNode],
        ]
      : []),
    [
      t("receipts.desk.kind"),
      [
        t(`receipts.desk.kinds.${receipt.kind}`),
        receipt.invoiceRef && t("receipts.desk.number", { ref: receipt.invoiceRef }),
      ]
        .filter(Boolean)
        .join(" · "),
    ],
    ...(receipt.orderRef ? [[t("receipts.desk.order"), receipt.orderRef] as [string, ReactNode]] : []),
    ...(receipt.transactionId
      ? [
          [t("receipts.desk.transaction"), <span className="selectable font-mono">{receipt.transactionId}</span>] as [
            string,
            ReactNode,
          ],
        ]
      : []),
  ];

  return (
    <article aria-labelledby={`receipt-${receipt.id}`} className="flex flex-col gap-5">
      {aside}
      <div className="flex items-start gap-3">
        <PayeePicture receipt={receipt} size="lg" />
        <div className="min-w-0 flex-1">
          <h2 id={`receipt-${receipt.id}`} className="truncate text-title font-extrabold">
            {receipt.payee || t("receipts.desk.unknownPayee")}
          </h2>
          {receipt.payeeAddress && <p className="truncate text-meta text-muted">{receipt.payeeAddress}</p>}
        </div>
        <RowMenu receipt={receipt} />
      </div>

      <p
        className={clsx(
          "text-[2.5rem] leading-none font-extrabold tabular-nums",
          receipt.amount < 0 && "text-success-ink",
        )}
      >
        {formatAmount(receipt.amount, receipt.currency, locale, receipt.amount < 0)}
      </p>

      <dl className="grid grid-cols-[9rem_1fr] gap-x-4 gap-y-2 text-meta">
        {rows.map(([term, value]) => (
          <div key={term} className="contents">
            <dt className="text-muted">{term}</dt>
            <dd className="min-w-0 break-words">{value}</dd>
          </div>
        ))}
        <dt className="self-center text-muted">{t("receipts.desk.tags")}</dt>
        <dd className="flex flex-wrap items-center gap-2">
          <Button
            size="sm"
            variant={receipt.business ? "primary" : "secondary"}
            icon={ICONS.work}
            aria-pressed={receipt.business}
            onClick={() => void actions.setBusiness(receipt, !receipt.business)}
          >
            {labels.business}
          </Button>
          {receipt.kind === "refund" && <Tag tone="success">{labels.refund}</Tag>}
        </dd>
        {(mail || receipt.shipmentId) && (
          <>
            <dt className="self-center text-muted">{t("receipts.desk.source")}</dt>
            <dd className="flex flex-wrap gap-2">
              {mail && (
                <Button size="sm" variant="ghost" icon={ICONS.mail} onClick={() => openMail(mail)}>
                  {t("receipts.toMail")}
                </Button>
              )}
              {receipt.shipmentId && (
                <Button
                  size="sm"
                  variant="ghost"
                  icon={ICONS.parcel}
                  onClick={() => showShipment({ accountId: receipt.accountId, id: receipt.shipmentId! })}
                >
                  {labels.toShipment}
                </Button>
              )}
            </dd>
          </>
        )}
      </dl>

      {pdf ? (
        <section aria-label={pdf.name} className="flex flex-col overflow-hidden rounded-card border border-hairline">
          <p className="flex items-center gap-2 border-b border-hairline px-3 py-2 text-caption text-muted">
            <Icon icon={ICONS.file} size="sm" />
            <span className="min-w-0 flex-1 truncate">{pdf.name}</span>
          </p>
          <PdfFrame receipt={receipt} pdf={pdf} />
        </section>
      ) : (
        <p className="rounded-card border border-dashed border-hairline px-4 py-6 text-center text-meta text-muted">
          {t("receipts.desk.noPdf")}
        </p>
      )}

      <div className="flex flex-wrap items-center gap-2">
        <div data-slot="uwudocs" className="min-w-0 flex-1">
          {slot}
        </div>
        {pdf && (
          <Button size="sm" icon={ICONS.download} onClick={() => void saveDocument(receipt, pdf)}>
            {t("receipts.desk.savePdf")}
          </Button>
        )}
      </div>

      {linked.length > 0 && (
        <section className="flex flex-col gap-1">
          <h3 className="text-caption font-semibold tracking-wide text-muted uppercase">{t("receipts.desk.linked")}</h3>
          <ul className="flex flex-col divide-y divide-hairline text-meta">
            {linked.map((r) => (
              <li key={keyOf(r)}>
                <button
                  type="button"
                  onClick={() => onChoose(r)}
                  className="flex w-full items-center gap-2 rounded-control py-1.5 text-left hover:text-accent-ink focus-visible:shadow-focus focus-visible:outline-hidden"
                >
                  <Icon icon={ICONS.receipt} size="sm" className="text-muted" />
                  <span className="min-w-0 flex-1 truncate">
                    {r.payee} · {formatDay(r.date, locale, { day: "numeric", month: "short" })}
                  </span>
                  <span className="tabular-nums">{formatAmount(r.amount, r.currency, locale, r.amount < 0)}</span>
                </button>
              </li>
            ))}
          </ul>
        </section>
      )}
    </article>
  );
}

/** The receipt's PDF, fetched once into the attachment cache and shown like an attachment. */
function PdfFrame({ receipt, pdf }: { receipt: Receipt; pdf: ReceiptDocument }) {
  const { t } = useT();
  const { data, isError } = useQuery({
    queryKey: ["receiptDocument", receipt.accountId, pdf.blobId],
    queryFn: () => backend().receiptDocument(receipt.accountId, pdf),
    staleTime: Infinity,
  });
  if (isError) return <p className="px-4 py-6 text-center text-meta text-muted">{t("receipts.loadFailed")}</p>;
  if (!data) return <Spinner className="mx-auto my-6" />;
  return (
    <div className="h-[32rem]">
      <AttachmentPreview kind="pdf" file={data} />
    </div>
  );
}
