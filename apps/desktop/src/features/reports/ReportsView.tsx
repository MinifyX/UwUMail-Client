import {
  Button,
  EmptyState,
  Hint,
  Icon,
  IconButton,
  ICONS,
  Menu,
  Segmented,
  Tag,
  type TagTone,
} from "@uwusuite/design";
import clsx from "clsx";
import { useId, useState } from "react";
import type { DomainReport, ReportResult, ReportSource } from "@/backend/types";
import { NyuScene } from "@/components/nyu/scenes";
import { useT } from "@/i18n";
import { accountLabel } from "@/lib/accountLabel";
import { useIsPhone } from "@/lib/device";
import { formatFullDate } from "@/lib/format";
import { useAccounts } from "@/lib/queries";
import {
  dmarcOf,
  failedOf,
  reasonsFor,
  sortDomains,
  sortSources,
  summarize,
  type DomainSummary,
  type Reason,
  type Verdict,
} from "@/lib/reports";
import { toast } from "@/state/toasts";
import { useSettings } from "@/state/settings";
import { useUi } from "@/state/ui";
import { openReportMail, useReportAccounts, useReportOverview } from "./useReports";

type T = ReturnType<typeof useT>["t"];
type Days = "7" | "30" | "90";

const VERDICT_TONE: Record<Verdict, TagTone> = { good: "success", minor: "warning", bad: "danger", empty: "neutral" };
const RESULT_TONE: Record<ReportResult, TagTone> = { pass: "success", fail: "danger", mixed: "warning" };

/** "Alles bestanden", or what needs a look: "2 Quellen schlagen fehl", "6 TLS-Fehler". */
function verdictParts(summary: DomainSummary, t: T): string[] {
  if (summary.verdict === "good") return [t("reports.verdict.good")];
  if (summary.verdict === "empty") return [t("reports.verdict.empty")];
  return [
    summary.failingSources > 0 && t("reports.verdict.sources", { count: summary.failingSources }),
    summary.tlsFailed > 0 && t("reports.verdict.tls", { count: summary.tlsFailed }),
    summary.forensic > 0 && t("reports.verdict.forensic", { count: summary.forensic }),
  ].filter((part): part is string => Boolean(part));
}

/** Floors, so 99.97 % with failures never reads as 100 %. */
const percent = (rate: number, locale: string) =>
  (Math.floor(rate * 1000) / 1000).toLocaleString(locale, { style: "percent", maximumFractionDigits: 1 });

/** The DMARC/TLS reports of the mailboxes that collect them: one card per domain, worst first. */
export function ReportsView() {
  const { t, i18n } = useT();
  const locale = i18n.language;
  const phone = useIsPhone();
  const [days, setDays] = useState<Days>("30");
  const { data, isLoading, isError, refetch } = useReportOverview(Number(days));
  const domains = sortDomains(data?.domains ?? []);
  const summaries = domains.map(summarize);
  const needs = summaries.filter((s) => s.verdict === "bad" || s.verdict === "minor").length;
  const messages = domains.reduce((n, d) => n + d.messages, 0);
  const passed = domains.reduce((n, d) => n + d.passed, 0);

  const body = (
    <div className="mx-auto flex w-full max-w-5xl flex-col gap-5 px-4 pt-4 pb-8 sm:px-6">
      <header className="flex flex-wrap items-center gap-x-3 gap-y-2">
        <h1 className="min-w-0 flex-1 basis-40 truncate text-large leading-tight font-extrabold tracking-[-0.02em]">
          {t("nav.section.reports")}
        </h1>
        <Segmented<Days>
          label={t("reports.period")}
          value={days}
          onChange={setDays}
          options={(["7", "30", "90"] as const).map((value) => ({
            value,
            label: t("reports.days", { count: Number(value) }),
          }))}
        />
        <DigestChoice />
        <OpenAsMailbox />
      </header>

      {(data?.pending ?? 0) > 0 && (
        <p role="status" className="flex items-center gap-2 text-meta text-muted">
          <Icon icon={ICONS.loading} size="sm" className="shrink-0" />
          {t("reports.pending", { count: data!.pending })}
        </p>
      )}

      {isError ? (
        <EmptyState
          art={<NyuScene name="loadError" />}
          title={t("reports.loadError")}
          action={
            <Button size="sm" onClick={() => void refetch()}>
              {t("reports.retry")}
            </Button>
          }
        />
      ) : isLoading ? (
        <p className="py-10 text-center text-meta text-muted">{t("reports.loading")}</p>
      ) : domains.length === 0 ? (
        (data?.pending ?? 0) === 0 && (
          <EmptyState
            art={<NyuScene name="emptyFolder" />}
            title={t("reports.empty.title")}
            body={t("reports.empty.body", { count: Number(days) })}
          />
        )
      ) : (
        <>
          <Hint tone={needs > 0 ? "warning" : "success"} role="status">
            {needs > 0
              ? t("reports.overall.needs", { count: needs, total: domains.length })
              : t("reports.overall.good", {
                  count: domains.length,
                  messages: messages.toLocaleString(locale),
                  rate: messages > 0 ? percent(passed / messages, locale) : "–",
                })}
          </Hint>
          <ul className="flex flex-col gap-4">
            {domains.map((domain, index) => (
              <li key={domain.domain}>
                <DomainCard domain={domain} summary={summaries[index]!} />
              </li>
            ))}
          </ul>
        </>
      )}
      {(data?.unreadable ?? 0) > 0 && (
        <p className="text-caption text-muted">{t("reports.unreadable", { count: data!.unreadable })}</p>
      )}
    </div>
  );

  return phone ? (
    <section aria-label={t("nav.section.reports")} className="h-full overflow-y-auto bg-surface">
      {body}
    </section>
  ) : (
    <div className="flex min-h-0 flex-1 py-2 pr-3 pb-3">
      <section
        aria-label={t("nav.section.reports")}
        className="min-w-0 flex-1 overflow-y-auto rounded-[22px] border border-hairline bg-canvas"
      >
        {body}
      </section>
    </div>
  );
}

/** "Open as mailbox": the inbox with its reports as a normal list; a menu when several mailboxes collect them. */
/** How often the summary notifies (useReportDigest): daily, on Mondays or not at all. */
function DigestChoice() {
  const { t } = useT();
  const mode = useSettings((s) => s.reportDigest);
  const update = useSettings((s) => s.update);
  return (
    <Menu
      align="end"
      items={(["weekly", "daily", "off"] as const).map((choice) => ({
        label: t(`reports.digest.choice.${choice}`),
        icon: choice === mode ? ICONS.done : undefined,
        onSelect: () => update({ reportDigest: choice }),
      }))}
      trigger={(menu) => (
        <Button
          size="sm"
          variant="ghost"
          icon={mode === "off" ? ICONS.notificationsOff : ICONS.notifications}
          title={t("reports.digest.hint")}
          onClick={menu.toggle}
          aria-haspopup={menu["aria-haspopup"]}
          aria-expanded={menu["aria-expanded"]}
          aria-controls={menu["aria-controls"]}
        >
          {t(`reports.digest.current.${mode}`)}
        </Button>
      )}
    />
  );
}

function OpenAsMailbox() {
  const { t } = useT();
  const { data: reportAccounts = [] } = useReportAccounts();
  const { data: accounts = [] } = useAccounts();
  const openWithReports = useUi((s) => s.openWithReports);
  const targets = reportAccounts.flatMap((entry) => {
    const account = accounts.find((a) => a.id === entry.accountId);
    return entry.separate === true && entry.inboxFolderId && account
      ? [{ accountId: entry.accountId, folderId: entry.inboxFolderId, name: accountLabel(account) }]
      : [];
  });
  const [only] = targets;
  if (!only) return null;
  const open = (target: typeof only) =>
    openWithReports({ kind: "folder", accountId: target.accountId, folderId: target.folderId });
  if (targets.length === 1) {
    return (
      <Button size="sm" variant="secondary" icon={ICONS.inbox} onClick={() => open(only)}>
        {t("reports.openAsMailbox")}
      </Button>
    );
  }
  return (
    <Menu
      align="end"
      items={targets.map((target) => ({ label: target.name, onSelect: () => open(target) }))}
      trigger={(menu) => (
        <Button
          size="sm"
          variant="secondary"
          icon={ICONS.inbox}
          onClick={menu.toggle}
          aria-haspopup={menu["aria-haspopup"]}
          aria-expanded={menu["aria-expanded"]}
          aria-controls={menu["aria-controls"]}
        >
          {t("reports.openAsMailbox")}
        </Button>
      )}
    />
  );
}

function DomainCard({ domain, summary }: { domain: DomainReport; summary: DomainSummary }) {
  const { t, i18n } = useT();
  const locale = i18n.language;
  const headingId = useId();
  const policy = domain.policy;
  const attention = summary.verdict === "bad" || summary.verdict === "minor";
  const failedTone = summary.verdict === "bad" ? "text-danger-ink" : summary.failed > 0 ? "text-warning-ink" : "";

  return (
    <article
      aria-labelledby={headingId}
      className={clsx(
        "flex flex-col gap-4 rounded-card border bg-surface p-4 sm:p-5",
        summary.verdict === "bad"
          ? "border-danger"
          : summary.verdict === "minor"
            ? "border-warning"
            : "border-hairline",
      )}
    >
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1.5">
        <h2 id={headingId} className="min-w-0 flex-1 basis-48 text-section font-bold break-all" title={domain.domain}>
          {domain.domain}
        </h2>
        {verdictParts(summary, t).map((part) => (
          <Tag key={part} tone={VERDICT_TONE[summary.verdict]}>
            {part}
          </Tag>
        ))}
        {policy && (
          <Tag tone={policy.p === "none" ? "neutral" : "success"} title={t("reports.policy.title")}>
            p={policy.p}
            {policy.pct !== null && policy.pct < 100 && ` · pct=${policy.pct}`}
          </Tag>
        )}
      </div>

      {domain.messages > 0 && (
        <dl className="grid grid-cols-2 gap-x-6 gap-y-3 sm:grid-cols-[auto_auto_auto_1fr]">
          <div className="col-span-2 sm:col-span-1">
            <dt className="text-caption text-muted">{t("reports.stat.rate")}</dt>
            <dd className="text-title font-extrabold tabular-nums">{percent(summary.rate ?? 0, locale)}</dd>
          </div>
          <div>
            <dt className="text-caption text-muted">{t("reports.stat.messages")}</dt>
            <dd className="text-section font-bold tabular-nums">{domain.messages.toLocaleString(locale)}</dd>
          </div>
          <div>
            <dt className="text-caption text-muted">{t("reports.stat.failed")}</dt>
            <dd className={clsx("text-section font-bold tabular-nums", failedTone)}>
              {summary.failed.toLocaleString(locale)}
            </dd>
          </div>
          {(domain.quarantined > 0 || domain.rejected > 0) && (
            <div className="col-span-2 sm:col-span-1">
              <dt className="text-caption text-muted">{t("reports.stat.held")}</dt>
              <dd className="text-body tabular-nums">
                {t("reports.stat.heldValue", {
                  quarantined: domain.quarantined.toLocaleString(locale),
                  rejected: domain.rejected.toLocaleString(locale),
                })}
              </dd>
            </div>
          )}
        </dl>
      )}

      {domain.daily.length > 1 && <DailyBars daily={domain.daily} />}

      {policy?.p === "none" && (
        <Hint tone="info">{t(summary.verdict === "good" ? "reports.policy.raise" : "reports.policy.fixFirst")}</Hint>
      )}

      {domain.reporters.length > 0 && (
        <p className="text-meta text-muted">
          {t("reports.reporters", {
            list: domain.reporters.map((r) => `${r.org} (${r.reports.toLocaleString(locale)})`).join(", "),
          })}
        </p>
      )}

      <details className="group border-t border-hairline pt-3" open={attention}>
        <summary className="flex min-h-9 cursor-pointer list-none items-center gap-2 rounded-lg text-meta font-semibold text-muted select-none hover:text-ink focus-visible:shadow-focus focus-visible:outline-none [&::-webkit-details-marker]:hidden">
          <Icon icon={ICONS.next} size="sm" className="shrink-0 transition-transform group-open:rotate-90" />
          {t("reports.details", { count: domain.sources.length })}
        </summary>
        <div className="mt-3 flex flex-col gap-5">
          <FailingSources domain={domain} />
          {domain.sources.length > 0 && <SourcesTable domain={domain} />}
          {domain.tls && <TlsPart tls={domain.tls} />}
          {domain.forensic.length > 0 && <ForensicPart forensic={domain.forensic} />}
          <p className="flex flex-wrap items-center gap-x-3 gap-y-1 text-caption text-muted">
            {domain.lastReport && (
              <span>{t("reports.lastReport", { date: formatFullDate(domain.lastReport, locale) })}</span>
            )}
            {domain.messageIds[0] && (
              <Button size="sm" variant="ghost" onClick={() => openReportMail(domain.messageIds[0]!)}>
                {t("reports.openLatest")}
              </Button>
            )}
          </p>
        </div>
      </details>
    </article>
  );
}

/** One bar per day, passed below and failed on top, with the numbers as a tooltip and as text. */
function DailyBars({ daily }: { daily: DomainReport["daily"] }) {
  const { t, i18n } = useT();
  const max = Math.max(1, ...daily.map((d) => d.messages));
  const failedDays = daily.filter((d) => d.passed < d.messages).length;
  const dayText = (day: string) =>
    new Date(`${day}T12:00:00`).toLocaleDateString(i18n.language, { day: "numeric", month: "short" });
  return (
    <figure className="flex flex-col gap-1">
      <div
        role="img"
        aria-label={t("reports.daily.alt", { count: daily.length, failedDays })}
        className="flex h-12 items-end gap-px"
      >
        {daily.map((d) => {
          const failed = d.messages - d.passed;
          return (
            <span
              key={d.day}
              title={t("reports.daily.bar", { day: dayText(d.day), messages: d.messages, failed })}
              className="flex min-w-0 flex-1 flex-col justify-end overflow-hidden rounded-t-[3px]"
              style={{ height: `${Math.max(4, (d.messages / max) * 100)}%` }}
            >
              {failed > 0 && <span className="min-h-[3px] bg-danger" style={{ flexGrow: failed }} />}
              <span className="bg-success" style={{ flexGrow: d.passed || (failed > 0 ? 0 : 1) }} />
            </span>
          );
        })}
      </div>
      <figcaption className="flex justify-between text-caption text-muted">
        <span>{dayText(daily[0]!.day)}</span>
        <span>{t("reports.daily.caption", { count: failedDays })}</span>
        <span>{dayText(daily.at(-1)!.day)}</span>
      </figcaption>
    </figure>
  );
}

function ResultTag({ result, label }: { result: ReportResult; label: string }) {
  const { t } = useT();
  return (
    <Tag tone={RESULT_TONE[result]} title={`${label}: ${t(`reports.result.${result}`)}`}>
      {t(`reports.result.${result}`)}
    </Tag>
  );
}

function reasonText(reason: Reason, source: ReportSource, domain: string, t: T): string {
  if (reason.kind === "noDkim") return t("reports.reason.noDkim", { domain: source.headerFrom[0] ?? domain });
  if (reason.kind === "dkimForeign" || reason.kind === "spfForeign")
    return t(`reports.reason.${reason.kind}`, { domain: reason.domain });
  return t(`reports.reason.${reason.kind}`, { ip: source.ip });
}

const list = (items: string[]) => (items.length > 0 ? items.join(", ") : "–");

async function copyIp(ip: string, t: T) {
  try {
    await navigator.clipboard.writeText(ip);
    toast(t("reports.copied", { ip }), "success");
  } catch {
    toast(t("reports.copyFailed"), "error");
  }
}

/** At most this many failing sources get their own "what to do" entry; the table has all. */
const MAX_TODO = 8;

/** The failing sources, worst first, each with why it fails and what helps. */
function FailingSources({ domain }: { domain: DomainReport }) {
  const { t, i18n } = useT();
  const failing = sortSources(domain.sources).filter((s) => failedOf(s) > 0);
  if (failing.length === 0) return null;
  return (
    <section className="flex flex-col gap-2">
      <h3 className="text-body font-bold">{t("reports.todo.title")}</h3>
      <ul className="flex flex-col gap-2">
        {failing.slice(0, MAX_TODO).map((source) => {
          const reasons = reasonsFor(source);
          const spoof = reasons.some((r) => r.kind === "noDkim") && source.passed === 0;
          return (
            <li key={source.ip} className="flex flex-col gap-1 rounded-control bg-danger-tint px-3 py-2.5 text-meta">
              <p className="flex flex-wrap items-center gap-x-2 gap-y-0.5">
                <span className="flex min-w-0 items-center gap-1">
                  <span className="font-mono font-semibold break-all">{source.ip}</span>
                  <IconButton
                    icon={ICONS.copy}
                    size="sm"
                    label={t("reports.copyIp", { ip: source.ip })}
                    onClick={() => void copyIp(source.ip, t)}
                  />
                </span>
                <span className="text-danger-ink">
                  {t("reports.todo.failed", {
                    count: source.messages,
                    failed: failedOf(source).toLocaleString(i18n.language),
                  })}
                </span>
              </p>
              <ul className="flex flex-col gap-0.5 break-words text-ink">
                {reasons.map((reason) => (
                  <li key={reason.kind}>{reasonText(reason, source, domain.domain, t)}</li>
                ))}
                {spoof && <li className="text-muted">{t("reports.reason.unknown")}</li>}
              </ul>
            </li>
          );
        })}
      </ul>
      {failing.length > MAX_TODO && (
        <p className="text-caption text-muted">{t("reports.todo.more", { count: failing.length - MAX_TODO })}</p>
      )}
    </section>
  );
}

/** Every sending source: failing ones first and marked. */
function SourcesTable({ domain }: { domain: DomainReport }) {
  const { t, i18n } = useT();
  const captionId = useId();
  const sources = sortSources(domain.sources);
  const showDisposition = sources.some((s) => s.disposition !== "none");
  const th = "px-2.5 py-2 text-left text-caption font-semibold whitespace-nowrap text-muted";
  const td = "px-2.5 py-2 align-top whitespace-nowrap";
  return (
    <section className="flex flex-col gap-2">
      <h3 id={captionId} className="text-body font-bold">
        {t("reports.sources.title")}
      </h3>
      <div
        role="region"
        aria-labelledby={captionId}
        tabIndex={0}
        className="-mx-4 overflow-x-auto px-4 focus-visible:shadow-focus focus-visible:outline-none sm:mx-0 sm:px-0"
      >
        <table className="selectable w-full min-w-max border-collapse text-meta">
          <thead>
            <tr className="border-b border-hairline">
              <th scope="col" className={th}>
                {t("reports.sources.ip")}
              </th>
              <th scope="col" className={clsx(th, "text-right")}>
                {t("reports.sources.messages")}
              </th>
              <th scope="col" className={th}>
                DMARC
              </th>
              <th scope="col" className={th}>
                DKIM
              </th>
              <th scope="col" className={th}>
                SPF
              </th>
              {showDisposition && (
                <th scope="col" className={th}>
                  {t("reports.sources.disposition")}
                </th>
              )}
              <th scope="col" className={th}>
                {t("reports.sources.headerFrom")}
              </th>
              <th scope="col" className={th}>
                {t("reports.sources.dkimDomains")}
              </th>
              <th scope="col" className={th}>
                {t("reports.sources.reporters")}
              </th>
            </tr>
          </thead>
          <tbody>
            {sources.map((source) => {
              const failing = failedOf(source) > 0;
              return (
                <tr key={source.ip} className={clsx("border-b border-hairline", failing && "bg-danger-tint")}>
                  <th scope="row" className={clsx(td, "text-left font-semibold")}>
                    <span className="flex items-center gap-1">
                      <span className="font-mono">{source.ip}</span>
                      <IconButton
                        icon={ICONS.copy}
                        size="sm"
                        label={t("reports.copyIp", { ip: source.ip })}
                        onClick={() => void copyIp(source.ip, t)}
                      />
                    </span>
                  </th>
                  <td className={clsx(td, "text-right tabular-nums")}>
                    {source.messages.toLocaleString(i18n.language)}
                    {failing && (
                      <span className="block text-caption text-danger-ink">
                        {t("reports.sources.failedCount", { count: failedOf(source) })}
                      </span>
                    )}
                  </td>
                  <td className={td}>
                    <ResultTag result={dmarcOf(source)} label="DMARC" />
                  </td>
                  <td className={td}>
                    <ResultTag result={source.dkim} label="DKIM" />
                  </td>
                  <td className={td}>
                    <ResultTag result={source.spf} label="SPF" />
                  </td>
                  {showDisposition && <td className={td}>{t(`reports.disposition.${source.disposition}`)}</td>}
                  <td className={td}>{list(source.headerFrom)}</td>
                  <td className={td}>{list(source.dkimDomains)}</td>
                  <td className={td}>{list(source.reporters)}</td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>
      {sources.length >= 100 && <p className="text-caption text-muted">{t("reports.sources.capped")}</p>}
    </section>
  );
}

const TLS_TYPES = new Set([
  "starttls-not-supported",
  "certificate-host-mismatch",
  "certificate-expired",
  "certificate-not-trusted",
  "validation-failure",
  "sts-policy-fetch-error",
  "sts-policy-invalid",
  "sts-webpki-invalid",
  "tlsa-invalid",
  "dnssec-invalid",
  "dane-required",
]);

function TlsPart({ tls }: { tls: NonNullable<DomainReport["tls"]> }) {
  const { t, i18n } = useT();
  const locale = i18n.language;
  return (
    <section className="flex flex-col gap-2">
      <h3 className="text-body font-bold">{t("reports.tls.title")}</h3>
      <p className="text-meta">
        {t("reports.tls.summary", {
          successful: tls.successful.toLocaleString(locale),
          failed: tls.failed.toLocaleString(locale),
        })}
        {tls.reporters.length > 0 && (
          <span className="text-muted"> · {t("reports.reporters", { list: tls.reporters.join(", ") })}</span>
        )}
      </p>
      {tls.failures.length > 0 && (
        <ul className="flex flex-col gap-1.5">
          {tls.failures.map((failure) => (
            <li
              key={`${failure.resultType}|${failure.receivingMx ?? ""}`}
              className="flex flex-col rounded-control bg-danger-tint px-3 py-2 text-meta"
            >
              <span className="flex flex-wrap items-baseline gap-x-2 font-semibold break-all">
                <code>{failure.resultType}</code>
                {failure.receivingMx && <span className="font-normal text-muted">{failure.receivingMx}</span>}
                <span className="ml-auto font-normal tabular-nums">
                  {t("reports.tls.count", { count: failure.count })}
                </span>
              </span>
              {TLS_TYPES.has(failure.resultType) && (
                <span className="text-muted">{t(`reports.tls.type.${failure.resultType}`)}</span>
              )}
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

function ForensicPart({ forensic }: { forensic: DomainReport["forensic"] }) {
  const { t, i18n } = useT();
  return (
    <section className="flex flex-col gap-2">
      <h3 className="text-body font-bold">{t("reports.forensic.title")}</h3>
      <ul className="flex flex-col gap-1">
        {forensic.map((entry) => {
          const subject = entry.subject ?? t("reports.forensic.noSubject");
          return (
            <li key={entry.messageId}>
              <button
                type="button"
                onClick={() => openReportMail(entry.messageId)}
                className="flex w-full min-w-0 flex-col rounded-control px-3 py-2 text-left text-meta hover:bg-elevated focus-visible:shadow-focus focus-visible:outline-none"
              >
                <span className="flex min-w-0 items-baseline gap-2">
                  <span className="min-w-0 flex-1 truncate font-semibold" title={subject}>
                    {subject}
                  </span>
                  <span className="shrink-0 text-caption text-muted">{formatFullDate(entry.date, i18n.language)}</span>
                </span>
                <span className="truncate text-muted" title={[entry.from, entry.sourceIp].filter(Boolean).join(" · ")}>
                  {[
                    entry.from,
                    entry.sourceIp && t("reports.forensic.ip", { ip: entry.sourceIp }),
                    entry.authFailure && t("reports.forensic.failure", { what: entry.authFailure }),
                  ]
                    .filter(Boolean)
                    .join(" · ")}
                </span>
              </button>
            </li>
          );
        })}
      </ul>
    </section>
  );
}
