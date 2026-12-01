import { Button, Toggle } from "@uwusuite/design";
import { useState } from "react";
import { backend } from "@/backend/backend";
import type { Message } from "@/backend/types";
import { Dialog } from "@/components/ui/Dialog";
import { useT } from "@/i18n";
import { useQueryClient } from "@tanstack/react-query";
import {
  newRule,
  ruleMatchesMessage,
  type MailRule,
  type MatchableMessage,
  type RuleField,
  type RuleSet,
} from "@/lib/sieveRules";
import { useSelectionActions } from "../mail/selection";
import { RuleEditor } from "./RuleEditor";
import { useMailRules, useMailRulesAccounts } from "./useMailRules";
import { useUi, type CreateRuleRequest } from "@/state/ui";
import { toast } from "@/state/toasts";

/** Only these fields can be prefilled from a list row and matched against the loaded rows. */
const FIELDS: readonly RuleField[] = ["from", "subject"];

type Stage = "edit" | "confirm";

/**
 * "Create rule…" from a message's right-click menu. Prefills the condition from the clicked mail,
 * saves the rule as a server Sieve script, and — when asked — runs it once on the mail already in
 * this folder, the way Outlook's "run this rule now on messages already here" works.
 */
export function CreateRuleDialog() {
  const { t } = useT();
  const request = useUi((s) => s.creatingRule);
  const close = useUi((s) => s.closeCreateRule);
  return (
    <Dialog open={request !== null} onClose={close} title={t("ruleFromMail.title")} width="md">
      {request && <CreateRuleForm key={request.source.threadId} request={request} onDone={close} />}
    </Dialog>
  );
}

function CreateRuleForm({ request, onDone }: { request: CreateRuleRequest; onDone: () => void }) {
  const { t } = useT();
  const client = useQueryClient();
  const { data: accounts = [] } = useMailRulesAccounts();
  const account = accounts.find((account) => account.id === request.accountId);
  const { query, save, saving } = useMailRules(request.accountId);
  const selection = useSelectionActions();
  const [stage, setStage] = useState<Stage>("edit");
  const [retroactive, setRetroactive] = useState(true);
  const [rule, setRule] = useState<MailRule>(() => prefill(request));

  // The mails this folder currently shows, in the shape the rule conditions can match.
  const matchable = (mail: (typeof request.mails)[number]): MatchableMessage => ({
    from: mail.from ? [mail.from] : [],
    to: [],
    cc: [],
    subject: mail.subject,
    listId: "",
    keywords: mail.keywords ?? [],
  });
  // A rule belongs to one account: never touch mail from another one, even in a unified view.
  const scoped = scopeToAccount(request.mails, request.accountId);
  const matches = scoped.filter((mail) => ruleMatchesMessage(rule, matchable(mail)));
  const runnable = rule.actions.some((action) => action.type !== "forward") ? matches : [];

  const saveAndRun = async () => {
    const current = query.data?.parsed;
    if (query.isPending) {
      toast(t("ruleFromMail.loading"), "error");
      return;
    }
    if (query.isError || current?.kind !== "rules") {
      toast(t("ruleFromMail.loadFailed"), "error");
      return;
    }
    if ((query.data?.otherActive ?? null) !== null) return;
    const full: MailRule = { ...rule, enabled: true };
    // Append to the rules already on the server. Replacing the whole set here would silently
    // delete every rule the person made in Settings (or in an earlier right-click).
    const next = appendRule(current.set, full);
    if (!(await save(next))) return;
    if (retroactive && runnable.length > 0) {
      try {
        await applyActions(
          runnable.map((mail) => mail.threadId),
          request.accountId,
          full,
          selection,
          client,
        );
        toast(t("ruleFromMail.applied", { count: runnable.length }), "success");
      } catch (error) {
        toast(
          t("ruleFromMail.applyFailed", { reason: error instanceof Error ? error.message : String(error) }),
          "error",
        );
      }
    }
    onDone();
  };

  // The account may not support server rules; settings hides the section for the same reason.
  if (!account) {
    return (
      <div className="flex flex-col gap-3 px-6 py-4">
        <p className="text-[13.5px] text-muted">{t("ruleFromMail.unsupported")}</p>
        <div className="flex justify-end">
          <Button variant="ghost" onClick={onDone}>
            {t("common.close")}
          </Button>
        </div>
      </div>
    );
  }

  // Never replace a script UUMail doesn't manage (or one another app currently filters with).
  const parsed = query.data?.parsed;
  const blocked = parsed?.kind === "foreign" || (query.data?.otherActive ?? null) !== null;
  if (blocked) {
    return (
      <div className="flex flex-col gap-3 px-6 py-4">
        <p className="text-[13.5px] text-muted">{t("ruleFromMail.conflict")}</p>
        <div className="flex justify-end">
          <Button variant="ghost" onClick={onDone}>
            {t("common.close")}
          </Button>
        </div>
      </div>
    );
  }

  if (stage === "confirm") {
    const actionable = runnable.length;
    const hasForwardOnly = matches.length > actionable && actionable === 0;
    return (
      <div className="flex flex-col gap-4 px-6 py-4">
        <p className="text-[13.5px]">
          {hasForwardOnly
            ? t("ruleFromMail.forwardOnly")
            : t("ruleFromMail.confirm", { count: actionable, name: rule.name })}
        </p>
        {actionable > 0 && <p className="text-[12.5px] text-muted">{t("ruleFromMail.confirmHint")}</p>}
        <div className="flex justify-end gap-2">
          <Button variant="ghost" onClick={() => setStage("edit")}>
            {t("common.cancel")}
          </Button>
          <Button variant="primary" busy={saving} onClick={() => void saveAndRun()}>
            {t("common.save")}
          </Button>
        </div>
      </div>
    );
  }

  return (
    <div className="px-6 py-4">
      <RuleEditor
        accountId={request.accountId}
        rule={rule}
        isNew
        busy={saving}
        fields={FIELDS}
        onCancel={onDone}
        onSave={(saved) => {
          setRule(saved);
          setStage("confirm");
        }}
        extraBeforeActions={
          <div className="flex flex-col gap-1 rounded-xl bg-canvas px-3 py-2.5">
            <Toggle
              checked={retroactive}
              onChange={setRetroactive}
              label={t("ruleFromMail.retroactive")}
              description={t("ruleFromMail.retroactiveDesc", { count: matches.length })}
            />
          </div>
        }
      />
    </div>
  );
}

/** Add a new rule to the set already on the server; never replace the existing rules. */
export function appendRule(set: RuleSet, rule: MailRule): RuleSet {
  return { v: 1, rules: [...set.rules, rule] };
}

/** Only the rows of the account the rule belongs to may take part in a retroactive run. */
export function scopeToAccount<T extends { accountId: string }>(mails: readonly T[], accountId: string): T[] {
  return mails.filter((mail) => mail.accountId === accountId);
}

/** Start from the clicked mail: sender is the address, subject the whole line. */
export function prefill(request: CreateRuleRequest): MailRule {
  const rule = newRule();
  const from = request.source.from.trim();
  const subject = request.source.subject.trim();
  const conditions = [
    ...(from ? [{ field: "from" as const, op: "is" as const, value: from }] : []),
    ...(subject ? [{ field: "subject" as const, op: "contains" as const, value: subject }] : []),
  ];
  return {
    ...rule,
    name: from || subject,
    conditions: conditions.length > 0 ? conditions : rule.conditions,
    actions: [],
  };
}

/**
 * Apply a rule's actions to messages already in the folder. Forward is deliberately skipped: it
 * would resend old mail. Each action goes straight to the backend, without opening a dialog.
 */
async function applyActions(
  threadIds: string[],
  accountId: string,
  rule: MailRule,
  selection: ReturnType<typeof useSelectionActions>,
  client: ReturnType<typeof useQueryClient>,
): Promise<void> {
  const messages: Message[] = scopeToAccount(await selection.messagesOf(threadIds), accountId);
  if (messages.length === 0) return;
  const ids = messages.map((message) => message.id);
  for (const action of rule.actions) {
    switch (action.type) {
      case "markRead":
        await backend().setFlags(ids, { seen: true });
        break;
      case "flag":
        await backend().setFlags(ids, { flagged: true });
        break;
      case "label":
        await backend().setKeywords(ids, { [action.keyword]: true });
        break;
      case "trash":
        await backend().trash(ids);
        break;
      case "move":
        await backend().moveMessages(ids, action.mailboxId);
        break;
      case "forward":
        break;
    }
  }
  await client.invalidateQueries();
}
