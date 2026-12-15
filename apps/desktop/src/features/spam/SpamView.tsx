import clsx from "clsx";
import {
  Button,
  Card,
  Dialog,
  EmptyState,
  Field,
  Hint,
  Icon,
  IconButton,
  ICONS,
  Pill,
  Segmented,
  Select,
  SettingRow,
  Switch,
  TabPanel,
  Tabs,
  Tag,
  TextArea,
  TextInput,
  useTabsId,
} from "@uwusuite/design";
import { useState, type FormEvent } from "react";
import type { SpamAccount, SpamFinding, SpamRule, SpamSettings, SpamSettingValue } from "@/backend/types";
import { NyuScene } from "@/components/nyu/scenes";
import { useT } from "@/i18n";
import { accountLabel } from "@/lib/accountLabel";
import { useIsPhone } from "@/lib/device";
import { openExternal } from "@/lib/platform";
import { useAccounts } from "@/lib/queries";
import { toast } from "@/state/toasts";
import {
  changedSettings,
  cleanupRules,
  filterRules,
  findingsOf,
  findingText,
  knownDomains,
  scopeLabel,
  SpamError,
  spamErrorText,
  type RuleFilter,
  type SpamScope,
} from "./spam";
import {
  useSpamAccount,
  useSpamAccounts,
  useSpamActions,
  useSpamFindings,
  useSpamRules,
  useSpamSettings,
  useSpamUi,
  type SpamTab,
} from "./useSpam";

/**
 * The spam filter in place of the mail: one's own allowed and blocked senders and, for the server's
 * admins, its and its domains' rules and the settings, like the portal's Spamfilter page. On phones
 * it is a page of the settings (`embedded`: the page has the title).
 */
export function SpamView({ embedded = false }: { embedded?: boolean }) {
  const { t } = useT();
  const phone = useIsPhone();
  const account = useSpamAccount();
  const { data: spamAccounts = [] } = useSpamAccounts();
  const { data: accounts = [] } = useAccounts();
  const chosenTab = useSpamUi((s) => s.tab);
  const tabsId = useTabsId();
  const tab: SpamTab = account?.admin ? chosenTab : "own";
  const email = accounts.find((a) => a.id === account?.accountId)?.email;

  const body = !account ? (
    <EmptyState art={<NyuScene name="emptyFolder" />} title={t("spam.none")} />
  ) : (
    <div className="mx-auto flex w-full max-w-5xl flex-col gap-4 px-4 pt-4 pb-8 sm:px-6">
      <header className="flex flex-wrap items-center gap-x-3 gap-y-2">
        {!embedded && (
          <h1 className="min-w-0 flex-1 basis-40 truncate text-large leading-tight font-extrabold tracking-[-0.02em]">
            {t("nav.section.spam")}
          </h1>
        )}
        {spamAccounts.length > 1 && (
          <Select
            aria-label={t("spam.account")}
            value={account.accountId}
            onChange={(event) => useSpamUi.getState().setAccount(event.target.value)}
            className="w-auto max-w-full"
          >
            {spamAccounts.map(({ accountId }) => {
              const known = accounts.find((a) => a.id === accountId);
              return (
                <option key={accountId} value={accountId}>
                  {known ? accountLabel(known) : accountId}
                </option>
              );
            })}
          </Select>
        )}
        <PortalLink account={account} />
      </header>
      {account.admin && (
        <Tabs
          label={t("spam.tabs")}
          idPrefix={tabsId}
          variant={phone ? "segmented" : "line"}
          // The design's segmented tabs are 32 px; touch needs 44.
          className={phone ? "[&_[role=tab]]:min-h-11" : undefined}
          value={tab}
          onChange={(next) => useSpamUi.getState().setTab(next)}
          tabs={[
            { id: "own", label: t("spam.tab.own") },
            { id: "server", label: t("spam.tab.server") },
            { id: "settings", label: t("spam.tab.settings") },
          ]}
        />
      )}
      {account.admin ? (
        <TabPanel idPrefix={tabsId} tab={tab}>
          {tab === "settings" ? (
            <SettingsPanel key={account.accountId} account={account} />
          ) : (
            <RulesPanel key={`${account.accountId}:${tab}`} accountId={account.accountId} scope={tab} email={email} />
          )}
        </TabPanel>
      ) : (
        <RulesPanel key={account.accountId} accountId={account.accountId} scope="own" email={email} />
      )}
    </div>
  );

  if (embedded || phone) return <div className="h-full overflow-y-auto bg-surface">{body}</div>;
  return (
    <div className="flex min-h-0 flex-1 py-2 pr-3 pb-3">
      <section
        aria-label={t("nav.section.spam")}
        className="min-w-0 flex-1 overflow-y-auto rounded-[22px] border border-hairline bg-canvas"
      >
        {body}
      </section>
    </div>
  );
}

/** Everything the app leaves to the portal (lists, learning, antivirus, history) is one click away. */
function PortalLink({ account }: { account: SpamAccount }) {
  const { t } = useT();
  if (!account.portalUrl) return null;
  return (
    <Button
      variant="ghost"
      size="sm"
      icon={ICONS.openExternal}
      onClick={() => void openExternal(`${account.portalUrl}/${account.admin ? "admin" : "account"}/spam`)}
    >
      {t("spam.portal")}
    </Button>
  );
}

const LIST_ICON = { allow: ICONS.done, block: ICONS.block, points: ICONS.filter } as const;

function RulesPanel({ accountId, scope, email }: { accountId: string; scope: SpamScope; email?: string }) {
  const { t } = useT();
  const rules = useSpamRules(accountId, scope);
  const checked = useSpamFindings(accountId, scope);
  const findings = checked.data ?? [];
  const actions = useSpamActions(accountId, scope);
  const [filter, setFilter] = useState<RuleFilter>({ text: "", list: "all", withFinding: false });
  const [editing, setEditing] = useState<SpamRule | "new" | null>(null);
  const [cleaning, setCleaning] = useState(false);
  const all = rules.data ?? [];
  const shown = filterRules(all, findings, filter);
  // SpamRule/findings covers people's own lists too: count only the rules shown here.
  const flagged = all.filter((rule) => findingsOf(rule, findings).length > 0).length;
  const domains = knownDomains(all, email);

  const remove = (rule: SpamRule) =>
    void actions
      .remove([rule])
      .then(() =>
        toast(t("spam.removed", { value: rule.value }), "info", undefined, {
          action: {
            label: t("spam.check.undo"),
            run: () => void actions.restore([rule]).catch((error: unknown) => toast(spamErrorText(error), "error")),
          },
        }),
      )
      .catch((error: unknown) => toast(spamErrorText(error), "error"));

  return (
    <Card
      title={scope === "own" ? t("spam.own.title") : t("spam.server.title")}
      subtitle={scope === "own" ? t("spam.own.intro") : t("spam.server.intro")}
      level={2}
      aside={
        <Button size="sm" icon={ICONS.add} onClick={() => setEditing("new")}>
          {t("spam.add")}
        </Button>
      }
    >
      <search className="flex flex-wrap items-center gap-2">
        <TextInput
          type="search"
          aria-label={t("spam.search")}
          placeholder={t("spam.search")}
          value={filter.text}
          onChange={(event) => setFilter({ ...filter, text: event.target.value })}
          autoCorrect="off"
          autoCapitalize="none"
          spellCheck={false}
          className="max-w-xs min-w-40 flex-1"
        />
        <Segmented
          label={t("spam.listFilter")}
          value={filter.list}
          onChange={(list) => setFilter({ ...filter, list })}
          options={(scope === "own"
            ? (["all", "allow", "block"] as const)
            : (["all", "allow", "block", "points"] as const)
          ).map((value) => ({ value, label: t(`spam.lists.${value}`) }))}
        />
        <Pill
          active={filter.withFinding}
          count={flagged}
          aria-pressed={filter.withFinding}
          onClick={() => setFilter({ ...filter, withFinding: !filter.withFinding })}
        >
          {t("spam.check.filter")}
        </Pill>
        <Button variant="ghost" size="sm" onClick={() => setCleaning(true)}>
          {t("spam.check.cleanup")}
        </Button>
      </search>

      {checked.isError && (
        <Hint tone="danger" role="alert" className="mt-3">
          {spamErrorText(checked.error)}
        </Hint>
      )}
      {rules.isError ? (
        <Hint tone="danger" role="alert" className="mt-3">
          {spamErrorText(rules.error)}
        </Hint>
      ) : rules.isLoading ? (
        <p className="py-8 text-center text-meta text-muted">{t("spam.loading")}</p>
      ) : shown.length === 0 ? (
        <p className="mt-3 rounded-2xl border border-dashed border-line px-4 py-3 text-[13px] text-muted">
          {all.length === 0 ? t("spam.empty") : t("spam.noMatch")}
        </p>
      ) : (
        <ul className="mt-3 flex flex-col divide-y divide-hairline">
          {shown.map((rule) => (
            <RuleRow
              key={rule.id}
              rule={rule}
              findings={findingsOf(rule, findings)}
              showScope={scope !== "own"}
              onEdit={() => setEditing(rule)}
              onRemove={() => remove(rule)}
            />
          ))}
        </ul>
      )}

      {editing && (
        <RuleDialog
          rule={editing === "new" ? null : editing}
          scope={scope}
          domains={domains}
          actions={actions}
          onClose={() => setEditing(null)}
        />
      )}
      <CleanupDialog
        open={cleaning}
        rules={cleanupRules(all, findings)}
        findings={findings}
        actions={actions}
        onClose={() => setCleaning(false)}
      />
    </Card>
  );
}

function RuleRow({
  rule,
  findings,
  showScope,
  onEdit,
  onRemove,
}: {
  rule: SpamRule;
  findings: SpamFinding[];
  showScope: boolean;
  onEdit: () => void;
  onRemove: () => void;
}) {
  const { t } = useT();
  return (
    <li className="flex items-start gap-3 py-2.5">
      <Icon
        icon={LIST_ICON[rule.list]}
        className={clsx("mt-0.5 shrink-0", rule.list === "allow" ? "text-success-ink" : "text-muted")}
        aria-label={t(`spam.lists.${rule.list}`)}
      />
      <div className="min-w-0 flex-1">
        <p className="flex flex-wrap items-center gap-x-2 gap-y-1">
          <span className="selectable font-mono text-[13.5px] break-all">{rule.value}</span>
          <Tag>{t(`spam.kinds.${rule.kind}`, { defaultValue: rule.kind })}</Tag>
          {showScope && <Tag tone="pink">{scopeLabel(rule.scope)}</Tag>}
          {rule.type === "word" && <Tag>{t("spam.pointsValue", { points: rule.points ?? 2.5 })}</Tag>}
        </p>
        {rule.note && <p className="truncate text-[12.5px] text-muted">{rule.note}</p>}
        {findings.map((finding, index) => (
          <p key={index} className="mt-1 flex items-start gap-1.5 text-[12.5px] text-warning-ink">
            <Icon icon={ICONS.warning} size="sm" className="mt-px shrink-0" />
            {findingText(finding, rule.scope)}
          </p>
        ))}
      </div>
      <IconButton icon={ICONS.edit} size="sm" label={t("spam.edit", { value: rule.value })} onClick={onEdit} />
      <IconButton icon={ICONS.delete} size="sm" label={t("spam.remove", { value: rule.value })} onClick={onRemove} />
    </li>
  );
}

type Actions = ReturnType<typeof useSpamActions>;

/** Adding or changing a rule; the rule check speaks first, "Save anyway" goes past it. */
function RuleDialog({
  rule,
  scope,
  domains,
  actions,
  onClose,
}: {
  rule: SpamRule | null;
  scope: SpamScope;
  domains: string[];
  actions: Actions;
  onClose: () => void;
}) {
  const { t } = useT();
  const [draft, setDraft] = useState<SpamRule>(
    () =>
      rule ?? {
        id: "",
        type: "sender",
        list: "block",
        kind: "",
        value: "",
        note: "",
        scope: scope === "own" ? "own" : "server",
        points: null,
        createdAt: 0,
      },
  );
  const [warnings, setWarnings] = useState<SpamFinding[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const change = (patch: Partial<SpamRule>) => {
    // A new value is the server's to classify again (`kind` stays only while the value does).
    setDraft({ ...draft, ...patch, ...(patch.value !== undefined && { kind: "" }) });
    setWarnings(null);
    setError(null);
  };
  const word = draft.type === "word";

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    setBusy(true);
    setError(null);
    try {
      if (!warnings) {
        const found = await actions.check(draft, rule?.id);
        if (found.length > 0) return setWarnings(found);
      }
      await actions.save(draft, rule ?? undefined);
      onClose();
    } catch (failure) {
      setError(
        failure instanceof SpamError && failure.type === "invalidArguments"
          ? t("spam.error.invalid")
          : spamErrorText(failure),
      );
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog
      open
      onClose={onClose}
      title={rule ? t("spam.dialog.edit") : t("spam.dialog.add")}
      width="md"
      padded
      footer={
        <>
          <Button variant="secondary" type="button" onClick={onClose}>
            {t("common.cancel")}
          </Button>
          <Button type="submit" form="spam-rule" busy={busy}>
            {warnings ? t("spam.check.saveAnyway") : t("common.save")}
          </Button>
        </>
      }
    >
      <form id="spam-rule" onSubmit={(event) => void submit(event)} className="flex flex-col gap-4">
        {scope === "server" && !rule && (
          <Segmented
            label={t("spam.dialog.type")}
            value={draft.type}
            onChange={(type) => change({ type, list: type === "word" ? "points" : "block" })}
            options={[
              { value: "sender", label: t("spam.dialog.sender") },
              { value: "word", label: t("spam.dialog.word") },
            ]}
          />
        )}
        {!word && (
          <Segmented
            label={t("spam.dialog.list")}
            value={draft.list as "allow" | "block"}
            onChange={(list) => change({ list })}
            options={[
              { value: "block", label: t("spam.lists.block") },
              { value: "allow", label: t("spam.lists.allow") },
            ]}
          />
        )}
        <Field
          label={word ? t("spam.dialog.wordValue") : t("spam.dialog.value")}
          hint={!word && t("spam.dialog.valueHint")}
        >
          {(id, describedBy) => (
            <TextInput
              id={id}
              name="value"
              required
              autoFocus
              aria-describedby={describedBy}
              autoComplete="off"
              autoCorrect="off"
              autoCapitalize="none"
              spellCheck={false}
              value={draft.value}
              onChange={(event) => change({ value: event.target.value })}
            />
          )}
        </Field>
        {word && (
          <Field label={t("spam.dialog.points")} hint={t("spam.dialog.pointsHint")}>
            {(id, describedBy) => (
              <TextInput
                id={id}
                name="points"
                inputMode="decimal"
                aria-describedby={describedBy}
                value={draft.points ?? ""}
                onChange={(event) =>
                  change({
                    points: event.target.value.trim() === "" ? null : Number(event.target.value.replace(",", ".")),
                  })
                }
              />
            )}
          </Field>
        )}
        {scope === "server" && (
          <Field label={t("spam.dialog.scope")}>
            {(id) => (
              <Select
                id={id}
                name="scope"
                value={draft.scope}
                onChange={(event) => change({ scope: event.target.value })}
              >
                <option value="server">{t("spam.scope.server")}</option>
                {/* shortcut: only domains some rule or the own login names; a field for any domain once admins ask. */}
                {[...new Set([...domains, ...(draft.scope.startsWith("domain:") ? [draft.scope.slice(7)] : [])])].map(
                  (domain) => (
                    <option key={domain} value={`domain:${domain}`}>
                      {domain}
                    </option>
                  ),
                )}
              </Select>
            )}
          </Field>
        )}
        <Field label={t("spam.dialog.note")}>
          {(id) => (
            <TextInput
              id={id}
              name="note"
              maxLength={200}
              value={draft.note}
              onChange={(event) => change({ note: event.target.value })}
            />
          )}
        </Field>
        <div aria-live="polite">
          {warnings && (
            <Hint tone="warning">
              <p className="font-semibold">{t("spam.check.warning")}</p>
              <ul className="mt-1 list-disc pl-5">
                {warnings.map((finding, index) => (
                  <li key={index}>{findingText(finding, draft.scope)}</li>
                ))}
              </ul>
            </Hint>
          )}
          {error && (
            <Hint tone="danger" role="alert">
              {error}
            </Hint>
          )}
        </div>
      </form>
    </Dialog>
  );
}

/** Removes the redundant and duplicate rules after a look at them; the toast brings them back. */
function CleanupDialog({
  open,
  rules,
  findings,
  actions,
  onClose,
}: {
  open: boolean;
  rules: SpamRule[];
  findings: SpamFinding[];
  actions: Actions;
  onClose: () => void;
}) {
  const { t } = useT();
  const [busy, setBusy] = useState(false);
  const run = async () => {
    setBusy(true);
    try {
      await actions.remove(rules);
      onClose();
      toast(t("spam.check.cleanupDone", { count: rules.length }), "success", undefined, {
        action: {
          label: t("spam.check.undo"),
          run: () =>
            void actions
              .restore(rules)
              .then((failed) =>
                failed > 0
                  ? toast(t("spam.check.restoreFailed", { count: failed }), "error")
                  : toast(t("spam.check.restored")),
              )
              .catch((error: unknown) => toast(spamErrorText(error), "error")),
        },
      });
    } catch (error) {
      toast(spamErrorText(error), "error");
    } finally {
      setBusy(false);
    }
  };
  return (
    <Dialog
      open={open}
      onClose={onClose}
      title={rules.length ? t("spam.check.cleanupTitle", { count: rules.length }) : t("spam.check.cleanup")}
      width="md"
      padded
      tone="warning"
      footer={
        rules.length > 0 ? (
          <>
            <Button variant="secondary" onClick={onClose}>
              {t("common.cancel")}
            </Button>
            <Button variant="danger" busy={busy} onClick={() => void run()}>
              {t("spam.check.cleanupConfirm")}
            </Button>
          </>
        ) : (
          <Button onClick={onClose}>{t("common.close")}</Button>
        )
      }
    >
      {rules.length === 0 ? (
        <p>{t("spam.check.cleanupNone")}</p>
      ) : (
        <>
          <p className="text-muted">{t("spam.check.cleanupHint")}</p>
          <ul className="mt-3 flex max-h-72 flex-col gap-1.5 overflow-y-auto">
            {rules.map((rule) => (
              <li key={rule.id} className="text-[13px]">
                <span className="font-mono break-all">{rule.value}</span>{" "}
                <span className="text-muted">
                  ·{" "}
                  {findingsOf(rule, findings)
                    .filter((f) => f.kind === "redundant" || f.kind === "duplicate")
                    .map((f) => findingText(f, rule.scope))
                    .join(" · ")}
                </span>
              </li>
            ))}
          </ul>
        </>
      )}
    </Dialog>
  );
}

const BOOLS = ["spam.blocklists", "spam.uri_blocklists", "spam.bayes", "spam.greylist_hold"] as const;
const NUMBERS = ["spam.junk_score", "spam.greylist_score", "spam.greylist_delay_secs", "spam.reject_score"] as const;
const RECEIVING = ["smtp.verify_senders", "smtp.enforce_dmarc_reject"] as const;
/** The delay is kept in seconds and shown in minutes, like the portal. */
const SCALE: Record<string, number> = { "spam.greylist_delay_secs": 60 };

/** The portal's Spamfilter → Einstellungen tab. */
function SettingsPanel({ account }: { account: SpamAccount }) {
  const { t } = useT();
  const settings = useSpamSettings(account.accountId, true);
  if (settings.isLoading) return <p className="py-8 text-center text-meta text-muted">{t("spam.loading")}</p>;
  if (settings.isError || !settings.data) {
    const portalOnly = settings.error instanceof SpamError && settings.error.type === "accountNotSupportedByMethod";
    return (
      <Hint tone={portalOnly ? "info" : "danger"} role="alert">
        {portalOnly ? t("spam.settings.portalOnly") : spamErrorText(settings.error)}
      </Hint>
    );
  }
  // Fresh values from the server (after saving) start the form over.
  return <SettingsForm key={settings.dataUpdatedAt} accountId={account.accountId} settings={settings.data} />;
}

function SettingsForm({ accountId, settings }: { accountId: string; settings: SpamSettings }) {
  const { t } = useT();
  const actions = useSpamActions(accountId, "server");
  const [values, setValues] = useState(settings.values);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // The traps as typed, so a new line survives until the next address is in.
  const [traps, setTraps] = useState(() => ((settings.values["spam.traps"] as string[] | null) ?? []).join("\n"));
  const changed = changedSettings(settings.values, values);
  const dirty = Object.keys(changed).length > 0;
  const set = (key: string, value: SpamSettingValue) => {
    setValues({ ...values, [key]: value });
    setError(null);
  };
  const locked = (key: string) => settings.locked.includes(key);
  const enabled = Boolean(values["spam.enabled"]);
  const label = (key: string) => t(`spam.settings.${key.replace(/\./g, "_")}`);
  const hint = (key: string) =>
    locked(key) ? t("spam.settings.locked") : t(`spam.settings.${key.replace(/\./g, "_")}_hint`);

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    setBusy(true);
    try {
      await actions.saveSettings(changed);
      toast(t("spam.settings.saved"), "success");
    } catch (failure) {
      setError(
        failure instanceof SpamError && ["invalidProperties", "settingsInvalid"].includes(failure.type)
          ? t("spam.settings.invalid", { reason: failure.message })
          : spamErrorText(failure),
      );
    } finally {
      setBusy(false);
    }
  };

  const toggle = (key: string) => (
    <SettingRow key={key} label={label(key)} description={hint(key)} wrap={false} disabled={locked(key)}>
      {({ id, describedBy }) => (
        <Switch
          id={id}
          describedBy={describedBy}
          checked={Boolean(values[key])}
          disabled={locked(key)}
          onChange={(checked) => set(key, checked)}
        />
      )}
    </SettingRow>
  );
  const number = (key: string) => {
    const scale = SCALE[key] ?? 1;
    const value = values[key];
    const spec = settings.specs[key];
    return (
      <Field key={key} label={label(key)} hint={hint(key)}>
        {(id, describedBy) => (
          <TextInput
            id={id}
            name={key}
            type="number"
            step={spec?.type === "integer" ? 1 : "any"}
            min={spec?.min !== undefined ? spec.min / scale : undefined}
            max={spec?.max !== undefined ? spec.max / scale : undefined}
            aria-describedby={describedBy}
            disabled={locked(key)}
            placeholder={key === "spam.reject_score" ? t("spam.settings.never") : undefined}
            value={typeof value === "number" ? value / scale : ""}
            onChange={(event) =>
              set(
                key,
                event.target.value === ""
                  ? key === "spam.reject_score"
                    ? null
                    : (value ?? null)
                  : Math.round(Number(event.target.value) * scale * 1000) / 1000,
              )
            }
          />
        )}
      </Field>
    );
  };

  return (
    <form onSubmit={(event) => void submit(event)} aria-label={t("spam.tab.settings")} className="flex flex-col gap-4">
      <Card title={t("spam.settings.title")} subtitle={t("spam.settings.intro")} level={2}>
        <div className="flex flex-col divide-y divide-hairline">
          {toggle("spam.enabled")}
          {enabled && BOOLS.map(toggle)}
        </div>
        {enabled && (
          <div className="mt-4 grid gap-4 sm:grid-cols-2">
            {NUMBERS.map(number)}
            <Field label={label("spam.traps")} hint={hint("spam.traps")} className="sm:col-span-2">
              {(id, describedBy) => (
                <TextArea
                  id={id}
                  name="spam.traps"
                  rows={2}
                  aria-describedby={describedBy}
                  disabled={locked("spam.traps")}
                  autoCorrect="off"
                  autoCapitalize="none"
                  spellCheck={false}
                  className="font-mono text-[13px]"
                  value={traps}
                  onChange={(event) => {
                    setTraps(event.target.value);
                    set("spam.traps", event.target.value.split(/\s+/).filter(Boolean));
                  }}
                />
              )}
            </Field>
          </div>
        )}
      </Card>
      <Card title={t("spam.settings.receiving")} level={2}>
        <div className="flex flex-col divide-y divide-hairline">{RECEIVING.map(toggle)}</div>
      </Card>
      <div aria-live="polite">
        {error && (
          <Hint tone="danger" role="alert">
            {error}
          </Hint>
        )}
      </div>
      <div className="flex justify-end gap-2">
        <Button
          variant="secondary"
          type="button"
          disabled={!dirty || busy}
          onClick={() => {
            setValues(settings.values);
            setTraps(((settings.values["spam.traps"] as string[] | null) ?? []).join("\n"));
          }}
        >
          {t("common.cancel")}
        </Button>
        <Button type="submit" disabled={!dirty} busy={busy}>
          {t("common.save")}
        </Button>
      </div>
    </form>
  );
}
