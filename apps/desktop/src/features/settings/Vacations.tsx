import clsx from "clsx";
import { useQueryClient } from "@tanstack/react-query";
import { Button, Field, ICONS, Icon, Select, Tag, TextArea, TextInput, Toggle } from "@uwusuite/design";
import { useEffect, useId, useState, type FormEvent } from "react";
import { backend } from "@/backend/backend";
import type { Account, AccountVacation, Vacation, VacationAudience } from "@/backend/types";
import { AccountDot } from "@/components/ui/Avatar";
import { useT } from "@/i18n";
import { queryKeys, useAccounts, useVacations } from "@/lib/queries";
import {
  PROVIDER_SETTINGS,
  dayAfter,
  dayStart,
  fromDay,
  sameVacation,
  untilDay,
  vacationState,
  type VacationState,
} from "@/lib/vacation";
import { openLinkNow } from "@/state/links";
import { toast } from "@/state/toasts";
import { useUi } from "@/state/ui";
import { Row } from "./Row";

const TONES: Record<VacationState, "neutral" | "success" | "pink"> = {
  off: "neutral",
  on: "success",
  planned: "pink",
  over: "neutral",
};

/**
 * The out-of-office reply of every mailbox at one place: one row each, opened to edit. Mailboxes
 * whose reply UwUMail can't set say why and where it's done instead.
 */
export function Vacations() {
  const { t } = useT();
  const { data: accounts = [] } = useAccounts();
  const { data: vacations, isPending } = useVacations();
  const [open, setOpen] = useState<string | null>(null);
  const byAccount = new Map((vacations ?? []).map((entry) => [entry.accountId, entry]));
  const settable = accounts.filter((a) => {
    const entry = byAccount.get(a.id);
    return entry && (entry.support === "jmap" || entry.support === "exchange");
  });
  const others = accounts.filter((a) => byAccount.has(a.id) && !settable.includes(a));

  return (
    <Row label={t("vacation.title")} description={t("vacation.desc")}>
      {isPending ? (
        <p className="text-[13px] text-muted">{t("vacation.loading")}</p>
      ) : (
        <div className="flex flex-col gap-2">
          {settable.map((account) => (
            <VacationRow
              key={account.id}
              account={account}
              entry={byAccount.get(account.id)!}
              open={open === account.id}
              onOpen={(next) => setOpen(next ? account.id : null)}
            />
          ))}
          {settable.length === 0 && <p className="text-[13px] text-muted">{t("vacation.noneSettable")}</p>}
          {others.map((account) => (
            <Unsupported key={account.id} account={account} entry={byAccount.get(account.id)!} />
          ))}
        </div>
      )}
    </Row>
  );
}

function AccountLabel({ account }: { account: Account }) {
  return (
    <span className="flex min-w-0 flex-1 items-center gap-2">
      <AccountDot color={account.color} />
      <span className="min-w-0">
        <span className="block truncate text-[13.5px] font-semibold text-ink">{account.name}</span>
        <span className="block truncate text-[12px] text-muted">{account.email}</span>
      </span>
    </span>
  );
}

function useStatusText() {
  const { t, i18n } = useT();
  const day = (iso: string) => new Date(iso).toLocaleDateString(i18n.language, { day: "numeric", month: "short" });
  return (vacation: Vacation | null) => {
    const state = vacationState(vacation);
    if (!vacation || state === "off") return t("vacation.state.off");
    if (state === "planned") return t("vacation.state.planned", { date: day(vacation.from!) });
    if (state === "over") return t("vacation.state.over");
    return vacation.to
      ? t("vacation.state.onUntil", { date: day(new Date(Date.parse(vacation.to) - 1).toISOString()) })
      : t("vacation.state.on");
  };
}

function VacationRow({
  account,
  entry,
  open,
  onOpen,
}: {
  account: Account;
  entry: AccountVacation;
  open: boolean;
  onOpen: (open: boolean) => void;
}) {
  const { t } = useT();
  const status = useStatusText();
  const bodyId = useId();
  const state = vacationState(entry.vacation);
  return (
    <div className="rounded-2xl border border-hairline">
      <button
        type="button"
        aria-expanded={open}
        aria-controls={bodyId}
        onClick={() => onOpen(!open)}
        className="flex min-h-12 w-full items-center gap-3 rounded-2xl px-3 py-2 text-left hover:bg-accent-tint/40 focus-visible:shadow-focus focus-visible:outline-none"
      >
        <AccountLabel account={account} />
        {entry.error ? (
          <Tag tone="warning">{t("vacation.unreachable")}</Tag>
        ) : (
          <Tag tone={TONES[state]}>{status(entry.vacation)}</Tag>
        )}
        <Icon
          icon={ICONS.expand}
          size="sm"
          className={clsx("shrink-0 text-muted transition-transform", !open && "-rotate-90")}
        />
      </button>
      {open && (
        <div id={bodyId} className="border-t border-hairline px-3 pt-3 pb-3">
          {entry.error || !entry.vacation ? (
            <p className="text-[13px] text-muted">{entry.error ?? t("vacation.unreachable")}</p>
          ) : (
            <VacationForm entry={entry} vacation={entry.vacation} onDone={() => onOpen(false)} />
          )}
        </div>
      )}
    </div>
  );
}

function VacationForm({ entry, vacation, onDone }: { entry: AccountVacation; vacation: Vacation; onDone: () => void }) {
  const { t } = useT();
  const client = useQueryClient();
  const exchange = entry.support === "exchange";
  const [enabled, setEnabled] = useState(vacation.enabled);
  const [timed, setTimed] = useState(Boolean(vacation.from || vacation.to));
  const [from, setFrom] = useState(fromDay(vacation.from));
  const [until, setUntil] = useState(untilDay(vacation.to));
  const [subject, setSubject] = useState(vacation.subject ?? "");
  const [text, setText] = useState(vacation.text);
  const [audience, setAudience] = useState<VacationAudience>(vacation.external?.audience ?? "all");
  const [ownExternal, setOwnExternal] = useState(Boolean(vacation.external?.text));
  const [externalText, setExternalText] = useState(vacation.external?.text ?? "");
  const [busy, setBusy] = useState(false);

  const wanted: Vacation = {
    enabled,
    from: timed ? dayStart(from) : null,
    to: timed ? dayAfter(until) : null,
    subject: exchange ? null : subject.trim() || null,
    text,
    external: exchange ? { audience, text: ownExternal ? externalText : "" } : null,
  };
  // Exchange plans only with both days; JMAP takes either one alone.
  const missingDay = timed && (exchange ? !wanted.from || !wanted.to : !wanted.from && !wanted.to);
  const backwards = Boolean(timed && wanted.from && wanted.to && wanted.from >= wanted.to);
  const emptyText = enabled && !text.trim();
  const dirty = !sameVacation(wanted, vacation);

  const setDirty = useUi((s) => s.setSettingsFormDirty);
  useEffect(() => {
    setDirty(dirty);
    return () => setDirty(false);
  }, [dirty, setDirty]);

  const save = async (event: FormEvent) => {
    event.preventDefault();
    if (missingDay || backwards || emptyText) return;
    setBusy(true);
    try {
      const saved = await backend().saveVacation(entry.accountId, wanted);
      client.setQueryData<AccountVacation[]>(queryKeys.vacations, (old) =>
        old?.map((other) => (other.accountId === saved.accountId ? saved : other)),
      );
      toast(t("vacation.saved"), "success");
      onDone();
    } catch (reason) {
      toast(reason instanceof Error ? reason.message : String(reason), "error");
    } finally {
      setBusy(false);
    }
  };

  return (
    <form onSubmit={save} className="flex flex-col gap-3">
      <Toggle checked={enabled} onChange={setEnabled} label={t("vacation.enabled")} />
      <Toggle
        checked={timed}
        onChange={(on) => {
          setTimed(on);
          // Most replies start today: one day less to pick.
          if (on && !from) setFrom(fromDay(new Date().toISOString()));
        }}
        label={t("vacation.timed")}
        description={exchange ? t("vacation.timedExchange") : t("vacation.timedDesc")}
      />
      {timed && (
        <div className="grid gap-3 sm:grid-cols-2">
          <Field label={t("vacation.from")} error={missingDay ? t("vacation.missingDay") : undefined}>
            {(id, describedBy) => (
              <TextInput
                id={id}
                type="date"
                value={from}
                aria-describedby={describedBy}
                aria-invalid={missingDay && !wanted.from ? true : undefined}
                onChange={(event) => setFrom(event.target.value)}
              />
            )}
          </Field>
          <Field label={t("vacation.until")} error={backwards ? t("vacation.backwards") : undefined}>
            {(id, describedBy) => (
              <TextInput
                id={id}
                type="date"
                value={until}
                min={from || undefined}
                aria-describedby={describedBy}
                aria-invalid={backwards || (missingDay && !wanted.to) ? true : undefined}
                onChange={(event) => setUntil(event.target.value)}
              />
            )}
          </Field>
        </div>
      )}
      {!exchange && (
        <Field label={t("vacation.subject")} hint={t("vacation.subjectHint")}>
          {(id, describedBy) => (
            <TextInput
              id={id}
              value={subject}
              maxLength={200}
              aria-describedby={describedBy}
              onChange={(event) => setSubject(event.target.value)}
            />
          )}
        </Field>
      )}
      <Field
        label={exchange ? t("vacation.textInternal") : t("vacation.text")}
        error={emptyText ? t("vacation.emptyText") : undefined}
      >
        {(id, describedBy) => (
          <TextArea
            id={id}
            rows={5}
            value={text}
            placeholder={t("vacation.placeholder")}
            aria-describedby={describedBy}
            aria-invalid={emptyText || undefined}
            onChange={(event) => setText(event.target.value)}
          />
        )}
      </Field>
      {exchange && (
        <>
          <Field label={t("vacation.audience")}>
            {(id) => (
              <Select
                id={id}
                value={audience}
                onChange={(event) => setAudience(event.target.value as VacationAudience)}
              >
                <option value="all">{t("vacation.audienceAll")}</option>
                <option value="known">{t("vacation.audienceKnown")}</option>
                <option value="none">{t("vacation.audienceNone")}</option>
              </Select>
            )}
          </Field>
          {audience !== "none" && (
            <Toggle checked={ownExternal} onChange={setOwnExternal} label={t("vacation.ownExternal")} />
          )}
          {audience !== "none" && ownExternal && (
            <Field label={t("vacation.textExternal")}>
              {(id) => (
                <TextArea
                  id={id}
                  rows={4}
                  value={externalText}
                  onChange={(event) => setExternalText(event.target.value)}
                />
              )}
            </Field>
          )}
        </>
      )}
      <div className="flex justify-end gap-2">
        <Button type="button" variant="ghost" onClick={onDone}>
          {t("vacation.cancel")}
        </Button>
        <Button type="submit" variant="primary" busy={busy} disabled={!dirty || missingDay || backwards || emptyText}>
          {t("vacation.save")}
        </Button>
      </div>
    </form>
  );
}

function Unsupported({ account, entry }: { account: Account; entry: AccountVacation }) {
  const { t } = useT();
  const link = PROVIDER_SETTINGS[entry.support];
  return (
    <div className="flex min-h-12 items-center gap-3 rounded-2xl bg-canvas px-3 py-2">
      <AccountLabel account={account} />
      <span className="max-w-[55%] text-right text-[12px] text-muted">{t(`vacation.why.${entry.support}`)}</span>
      {link && (
        <Button size="sm" variant="ghost" icon={ICONS.openExternal} onClick={() => void openLinkNow(link)}>
          {t("vacation.openProvider")}
        </Button>
      )}
    </div>
  );
}
