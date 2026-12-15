import clsx from "clsx";
import { Button, Hint, Icon, ICONS, Tag, type TagTone } from "@uwusuite/design";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState, type ReactNode } from "react";
import { BackendError, backend } from "@/backend/backend";
import type { McpApproval, McpApprovalKind, McpApprovalStatus, McpPerson } from "@/backend/types";
import { Dialog } from "@/components/ui/Dialog";
import { useT } from "@/i18n";
import { formatFullDate, formatSize } from "@/lib/format";
import { queryKeys, useAccounts } from "@/lib/queries";
import { toast } from "@/state/toasts";
import { useUi, type ApprovalRef } from "@/state/ui";
import { isWaiting, useApprovals } from "./useApprovals";

const KIND_ICONS: Record<McpApprovalKind, (typeof ICONS)[keyof typeof ICONS]> = {
  send: ICONS.send,
  delete: ICONS.delete,
  emptyTrash: ICONS.delete,
  vacation: ICONS.vacation,
  vacationOff: ICONS.vacation,
  invite: ICONS.invitation,
  respond: ICONS.invitation,
  cancel: ICONS.calendar,
  prmDelete: ICONS.contacts,
};

const STATUS_TONES: Record<McpApprovalStatus, TagTone> = {
  pending: "warning",
  approved: "success",
  declined: "neutral",
  expired: "neutral",
  changed: "danger",
  failed: "danger",
};

/** "PT1H30M" as "1 h 30 min"; anything else as it came. */
export function formatDuration(duration: string): string {
  const match = /^P(?:(\d+)D)?(?:T(?:(\d+)H)?(?:(\d+)M)?)?$/.exec(duration);
  if (!match || duration === "P" || duration.endsWith("T")) return duration;
  const [, days, hours, minutes] = match;
  return [days && `${days} d`, hours && `${hours} h`, minutes && `${minutes} min`].filter(Boolean).join(" ");
}

/** What an approval asks for, when the server's sentence is missing: a change of an event too. */
function kindText(approval: McpApproval, t: (key: string) => string): string {
  if (approval.kind === "invite" && (approval.details.changes.length > 0 || approval.details.changesCut))
    return t("approvals.kind.change");
  return t(`approvals.kind.${approval.kind}`);
}

/**
 * Whether the app can't show all that would happen (a list or the changes of an event cut or
 * unreadable): then only "Reject" is offered.
 */
export function onlyReject(approval: McpApproval): boolean {
  return approval.details.listsCut || approval.details.changesCut;
}

/** The status an approval shows: a pending one past its time is expired. */
function shownStatus(approval: McpApproval): McpApprovalStatus {
  return approval.status === "pending" && !isWaiting(approval) ? "expired" : approval.status;
}

function StatusTag({ approval }: { approval: McpApproval }) {
  const { t } = useT();
  const status = shownStatus(approval);
  return <Tag tone={STATUS_TONES[status]}>{t(`approvals.status.${status}`)}</Tag>;
}

/** Text written by others or by the assistant: plain text, whitespace kept, never HTML. */
function PlainText({ text, className }: { text: string; className?: string }) {
  return (
    <div dir="auto" data-plain-text className={clsx("break-words whitespace-pre-wrap", className)}>
      {text}
    </div>
  );
}

function Person({ person }: { person: McpPerson }) {
  const { t } = useT();
  return (
    <li className="flex flex-wrap items-center gap-x-2 gap-y-0.5" data-person={person.email}>
      <span dir="auto" className="min-w-0 break-all text-ink">
        {person.name ? (
          <>
            <span className="font-bold">{person.name}</span> <span className="text-muted">&lt;{person.email}&gt;</span>
          </>
        ) : (
          person.email
        )}
      </span>
      {person.known === true && <Tag tone="success">{t("approvals.person.known")}</Tag>}
      {person.known === false && <Tag tone="warning">{t("approvals.person.unknown")}</Tag>}
    </li>
  );
}

function Row({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="grid gap-1 sm:grid-cols-[7.5rem_1fr] sm:gap-3">
      <dt className="text-[12.5px] font-bold text-muted sm:pt-0.5">{label}</dt>
      <dd className="min-w-0 text-[13.5px] text-ink">{children}</dd>
    </div>
  );
}

function People({ label, people }: { label: string; people: McpPerson[] }) {
  if (people.length === 0) return null;
  return (
    <Row label={label}>
      <ul className="grid gap-1">
        {people.map((person, index) => (
          <Person key={`${index}/${person.email}`} person={person} />
        ))}
      </ul>
    </Row>
  );
}

/** Exactly what will happen when the person says yes, by the approval's kind. */
export function ApprovalDetails({ approval }: { approval: McpApproval }) {
  const { t, i18n } = useT();
  const d = approval.details;
  const date = (iso: string | null) => (iso ? formatFullDate(iso, i18n.language) : "–");
  switch (approval.kind) {
    case "send":
      return (
        <dl className="grid gap-3">
          {d.from && <People label={t("approvals.field.from")} people={[d.from]} />}
          {d.sendAs && d.sendAs !== "self" && (
            <Row label={t("approvals.field.sendAs")}>{t(`approvals.sendAs.${d.sendAs}`)}</Row>
          )}
          <People label={t("approvals.field.to")} people={d.to} />
          <People label={t("approvals.field.cc")} people={d.cc} />
          <People label={t("approvals.field.bcc")} people={d.bcc} />
          <Row label={t("approvals.field.subject")}>
            <PlainText text={d.subject || t("approvals.noSubject")} className="font-bold" />
          </Row>
          <Row label={t("approvals.field.text")}>
            <PlainText
              text={d.text ?? ""}
              className="max-h-[40vh] overflow-y-auto rounded-xl border border-hairline bg-canvas p-3 font-normal"
            />
            {d.textCut && (
              <Hint tone="warning" className="mt-2">
                {t("approvals.textCut")}
              </Hint>
            )}
          </Row>
          {d.attachments.length > 0 && (
            <Row label={t("approvals.field.attachments")}>
              <ul className="grid gap-1">
                {d.attachments.map((attachment, index) => (
                  <li key={`${attachment.name}-${index}`} className="flex items-center gap-2">
                    <Icon icon={ICONS.attachment} size="sm" className="shrink-0 text-muted" />
                    <span dir="auto" className="min-w-0 break-all">
                      {attachment.name || t("approvals.unnamedFile")}
                    </span>
                    <span className="shrink-0 text-muted">{formatSize(attachment.size, i18n.language)}</span>
                  </li>
                ))}
              </ul>
            </Row>
          )}
        </dl>
      );
    case "delete":
      return (
        <dl className="grid gap-3">
          <Row label={t("approvals.field.emails", { count: d.emails.length })}>
            <ul className="grid gap-2">
              {d.emails.map((email) => (
                <li key={email.id} className="rounded-xl border border-hairline p-2">
                  <PlainText text={email.subject || t("approvals.noSubject")} className="font-bold" />
                  <div className="text-[12.5px] text-muted" dir="auto">
                    {email.from
                      ? email.from.name
                        ? `${email.from.name} <${email.from.email}>`
                        : email.from.email
                      : "–"}
                    {email.receivedAt && ` · ${date(email.receivedAt)}`}
                  </div>
                </li>
              ))}
            </ul>
          </Row>
        </dl>
      );
    case "emptyTrash":
      return (
        <dl className="grid gap-3">
          <Row label={t("approvals.field.trash")}>{t("approvals.emptyTrash", { count: d.count ?? 0 })}</Row>
        </dl>
      );
    case "vacation":
      return (
        <dl className="grid gap-3">
          <Row label={t("approvals.field.vacation")}>
            {d.isEnabled ? t("approvals.vacation.on") : t("approvals.vacation.off")}
          </Row>
          {d.isEnabled && (
            <>
              <Row label={t("approvals.field.period")}>
                {d.fromDate || d.toDate
                  ? t("approvals.vacation.period", { from: date(d.fromDate), to: date(d.toDate) })
                  : t("approvals.vacation.always")}
              </Row>
              {d.subject && (
                <Row label={t("approvals.field.subject")}>
                  <PlainText text={d.subject} className="font-bold" />
                </Row>
              )}
              <Row label={t("approvals.field.text")}>
                <PlainText text={d.textBody ?? ""} className="rounded-xl border border-hairline bg-canvas p-3" />
              </Row>
            </>
          )}
        </dl>
      );
    case "vacationOff":
      return (
        <dl className="grid gap-3">
          <Row label={t("approvals.field.vacation")}>{t("approvals.vacationOff")}</Row>
          {d.subject && (
            <Row label={t("approvals.field.subject")}>
              <PlainText text={d.subject} className="font-bold" />
            </Row>
          )}
        </dl>
      );
    case "invite":
    case "respond":
    case "cancel":
      return (
        <dl className="grid gap-3">
          <Row label={t("approvals.field.event")}>
            <PlainText text={d.title || t("approvals.noTitle")} className="font-bold" />
          </Row>
          {d.start && (
            <Row label={t("approvals.field.when")}>
              {date(d.start)}
              {d.duration && ` · ${formatDuration(d.duration)}`}
            </Row>
          )}
          {d.participation && (
            <Row label={t("approvals.field.answer")}>{t(`approvals.participation.${d.participation}`)}</Row>
          )}
          <People label={t("approvals.field.attendees")} people={d.attendees} />
          {d.note && (
            <Row label={t("approvals.field.note")}>
              <PlainText text={d.note} className="rounded-xl border border-hairline bg-canvas p-3" />
            </Row>
          )}
          {d.changes.length > 0 && (
            <Row label={t("approvals.field.changes")}>
              <ul className="grid gap-2" data-approval-changes>
                {d.changes.map((change, index) => (
                  <li key={`${index}/${change.property}`} className="rounded-xl border border-hairline bg-canvas p-2">
                    <PlainText
                      text={`${change.property}: ${change.old ?? t("approvals.noValue")} → ${change.new ?? t("approvals.noValue")}`}
                      className="max-h-[30vh] overflow-y-auto"
                    />
                  </li>
                ))}
              </ul>
            </Row>
          )}
        </dl>
      );
    case "prmDelete":
      return (
        <dl className="grid gap-3">
          <Row label={t("approvals.field.entries", { count: d.entries.length })}>
            <ul className="grid gap-2">
              {d.entries.map((entry) => (
                <li key={entry.id} className="rounded-xl border border-hairline p-2">
                  <div className="text-[12.5px] text-muted" dir="auto">
                    {entry.contactName} · {entry.kind}
                  </div>
                  {entry.title && <PlainText text={entry.title} className="font-bold" />}
                  {entry.text && <PlainText text={entry.text} />}
                </li>
              ))}
            </ul>
          </Row>
        </dl>
      );
  }
}

/** What became of an approval after the person decided. */
function resultText(approval: McpApproval, t: (key: string, options?: Record<string, unknown>) => string) {
  const status = shownStatus(approval);
  if (status === "approved") return t(`approvals.result.approved.${approval.kind === "send" ? "send" : "other"}`);
  if (status === "failed" && approval.outcome === "scope_removed") return t("approvals.result.scopeRemoved");
  if (status === "failed")
    return approval.outcome
      ? t("approvals.result.failedWhy", { reason: approval.outcome })
      : t("approvals.result.failed");
  return t(`approvals.result.${status}`);
}

function ApprovalRow({ approval, onOpen }: { approval: McpApproval; onOpen: () => void }) {
  const { t, i18n } = useT();
  return (
    <li>
      <button
        type="button"
        onClick={onOpen}
        data-approval={approval.id}
        className="flex w-full items-start gap-3 rounded-2xl px-3 py-2.5 text-left hover:bg-accent-tint/50 focus-visible:shadow-focus focus-visible:outline-none"
      >
        <Icon icon={KIND_ICONS[approval.kind]} size="sm" className="mt-0.5 shrink-0 text-accent-ink" />
        <span className="min-w-0 flex-1">
          <span dir="auto" className="block text-[13.5px] text-ink">
            {approval.summary || kindText(approval, t)}
          </span>
          <span className="block text-[12px] text-muted">
            {t("approvals.askedBy", {
              name: approval.connectionName,
              date: formatFullDate(approval.createdAt, i18n.language),
            })}
          </span>
        </span>
        <StatusTag approval={approval} />
      </button>
    </li>
  );
}

function ApprovalDetail({
  approval,
  decided,
  onDecided,
}: {
  approval: McpApproval;
  decided: boolean;
  onDecided: (approval: McpApproval) => void;
}) {
  const { t, i18n } = useT();
  const { data: accounts = [] } = useAccounts();
  const mailbox = accounts.find((account) => account.id === approval.accountId);
  return (
    <div className="grid gap-4" data-approval-detail={approval.id}>
      <div className="flex items-start gap-3">
        <Icon icon={KIND_ICONS[approval.kind]} className="mt-0.5 shrink-0 text-accent-ink" />
        <div className="min-w-0 flex-1">
          <p dir="auto" className="text-[14px] font-bold text-ink">
            {approval.summary || kindText(approval, t)}
          </p>
          <p className="text-[12px] text-muted">
            {t("approvals.askedBy", {
              name: approval.connectionName,
              date: formatFullDate(approval.createdAt, i18n.language),
            })}
            {mailbox && accounts.length > 1 && ` · ${mailbox.email}`}
          </p>
        </div>
        <StatusTag approval={approval} />
      </div>
      <ApprovalDetails approval={approval} />
      {isWaiting(approval) && approval.details.changesCut && (
        <Hint tone="warning" data-approval-only-reject>
          {t("approvals.changesCut")}
        </Hint>
      )}
      {isWaiting(approval) && approval.details.listsCut && (
        <Hint tone="warning" data-approval-only-reject>
          {t("approvals.listsCut")}
        </Hint>
      )}
      {decided && (
        <Hint
          tone={
            shownStatus(approval) === "approved" ? "success" : shownStatus(approval) === "declined" ? "info" : "warning"
          }
          data-approval-result
        >
          {resultText(approval, t)}
        </Hint>
      )}
      {!decided && !isWaiting(approval) && <Hint tone="info">{resultText(approval, t)}</Hint>}
      {isWaiting(approval) && (
        <p className="text-[12px] text-muted">
          {t("approvals.expires", { date: formatFullDate(approval.expiresAt, i18n.language) })}
        </p>
      )}
      <DecideButtons approval={approval} onDecided={onDecided} />
    </div>
  );
}

function DecideButtons({ approval, onDecided }: { approval: McpApproval; onDecided: (approval: McpApproval) => void }) {
  const { t } = useT();
  const client = useQueryClient();
  const decide = useMutation({
    mutationFn: (approve: boolean) => backend().decideMcpApproval(approval.accountId, approval.id, approve),
    onSuccess: (decided) => onDecided(decided),
    onError: (error) => {
      const code = error instanceof BackendError ? error.code : null;
      toast(
        code === "not_found"
          ? t("approvals.error.gone")
          : code === "invalid_input"
            ? t("approvals.error.notWaiting")
            : code === "not_supported"
              ? t("approvals.error.off")
              : t("approvals.error.failed"),
        "error",
      );
    },
    onSettled: () => void client.invalidateQueries({ queryKey: queryKeys.mcpApprovals }),
  });
  if (!isWaiting(approval)) return null;
  const busy = decide.isPending ? decide.variables : null;
  return (
    <div className="flex flex-wrap justify-end gap-2">
      <Button
        variant="secondary"
        icon={ICONS.close}
        busy={busy === false}
        disabled={decide.isPending}
        onClick={() => decide.mutate(false)}
      >
        {t("approvals.reject")}
      </Button>
      {!onlyReject(approval) && (
        <Button
          variant="primary"
          icon={approval.kind === "send" ? ICONS.send : ICONS.done}
          busy={busy === true}
          disabled={decide.isPending}
          onClick={() => decide.mutate(true)}
        >
          {approval.kind === "send" ? t("approvals.send") : t("approvals.approve")}
        </Button>
      )}
    </div>
  );
}

/** The approvals AI assistants wait for: the list, and one approval with exactly what happens. */
export function ApprovalsDialog() {
  const { t } = useT();
  const open = useUi((s) => s.approvalsOpen);
  const focus = useUi((s) => s.approvalFocus);
  const close = useUi((s) => s.closeApprovals);
  const { approvals, loading } = useApprovals();
  // The approval shown; none for the list.
  const selected = focus;
  const setSelected = (ref: ApprovalRef | null) => useUi.setState({ approvalFocus: ref });
  const [decided, setDecided] = useState<McpApproval | null>(null);

  const listed = selected
    ? approvals.find((each) => each.accountId === selected.accountId && each.id === selected.approvalId)
    : undefined;
  // Read again on open: the list may be older, or not hold it (opened from a notification).
  const fresh = useQuery({
    queryKey: queryKeys.mcpApproval(selected?.accountId ?? "", selected?.approvalId ?? ""),
    queryFn: () => backend().mcpApproval(selected!.accountId, selected!.approvalId),
    enabled: open && selected !== null,
    retry: false,
  });
  const decidedHere =
    decided && selected && decided.id === selected.approvalId && decided.accountId === selected.accountId
      ? decided
      : null;
  const shown = decidedHere ?? fresh.data ?? listed;

  const waiting = approvals.filter((approval) => isWaiting(approval));
  const rest = approvals.filter((approval) => !isWaiting(approval));

  const back = () => {
    setSelected(null);
    setDecided(null);
  };

  return (
    <Dialog open={open} onClose={close} title={t("approvals.title")} width="md">
      {selected ? (
        <div className="grid gap-3">
          <div>
            <Button variant="ghost" size="sm" icon={ICONS.back} onClick={back}>
              {t("approvals.backToList")}
            </Button>
          </div>
          {shown ? (
            <ApprovalDetail
              approval={shown}
              decided={decidedHere !== null}
              onDecided={(approval) => setDecided(approval)}
            />
          ) : fresh.isError ? (
            <Hint tone="warning">{t("approvals.error.gone")}</Hint>
          ) : (
            <p className="text-[13.5px] text-muted">{t("approvals.loading")}</p>
          )}
        </div>
      ) : (
        <div className="grid gap-4">
          <p className="text-[13px] text-muted">{t("approvals.intro")}</p>
          {approvals.length === 0 && (
            <p className="text-[13.5px] text-muted">{loading ? t("approvals.loading") : t("approvals.empty")}</p>
          )}
          {waiting.length > 0 && (
            <section>
              <h3 className="mb-1 px-3 text-[12.5px] font-bold text-muted">{t("approvals.waiting")}</h3>
              <ul className="grid">
                {waiting.map((approval) => (
                  <ApprovalRow
                    key={`${approval.accountId}/${approval.id}`}
                    approval={approval}
                    onOpen={() => setSelected({ accountId: approval.accountId, approvalId: approval.id })}
                  />
                ))}
              </ul>
            </section>
          )}
          {rest.length > 0 && (
            <section>
              <h3 className="mb-1 px-3 text-[12.5px] font-bold text-muted">{t("approvals.earlier")}</h3>
              <ul className="grid">
                {rest.map((approval) => (
                  <ApprovalRow
                    key={`${approval.accountId}/${approval.id}`}
                    approval={approval}
                    onOpen={() => setSelected({ accountId: approval.accountId, approvalId: approval.id })}
                  />
                ))}
              </ul>
            </section>
          )}
        </div>
      )}
    </Dialog>
  );
}
