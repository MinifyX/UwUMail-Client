import clsx from "clsx";
import { Button, Field, Icon, ICONS, Menu, type MenuEntry, TextInput } from "@uwusuite/design";
import { useState } from "react";
import type { Account, ThreadSummary } from "@/backend/types";
import { Dialog } from "@/components/ui/Dialog";
import { useT } from "@/i18n";
import { assigneeOf, isDone } from "@/lib/assignment";
import { useAccounts } from "@/lib/queries";
import { keepsMarks, marksShown, myName, useAssignActions, useAssignDialog, useKnownAssignees } from "./useAssign";

/** The quick picks of the assign menu: me, then people already assigned in the mailbox. */
function usePicks(accountId: string, current: string | null) {
  const { data: accounts = [] } = useAccounts();
  const me = myName(accounts, accountId);
  const known = useKnownAssignees(accountId).filter(
    (name) => name.toLowerCase() !== me.toLowerCase() && name !== current,
  );
  return { me, known };
}

/** Names someone to assign conversations to: me, someone assigned before, or any name. */
export function AssignDialog() {
  const { t } = useT();
  const request = useAssignDialog((s) => s.request);
  const close = useAssignDialog((s) => s.close);
  return (
    <Dialog open={request !== null} onClose={close} title={t("assign.title")} width="sm">
      {request && (
        <AssignForm
          key={request.threadIds.join("|")}
          threadIds={request.threadIds}
          accountId={request.accountId}
          onDone={close}
        />
      )}
    </Dialog>
  );
}

function AssignForm({ threadIds, accountId, onDone }: { threadIds: string[]; accountId: string; onDone: () => void }) {
  const { t } = useT();
  const { assign } = useAssignActions();
  const { me, known } = usePicks(accountId, null);
  const [name, setName] = useState("");
  const pick = (who: string | null) => {
    onDone();
    void assign(threadIds, who);
  };
  return (
    <form
      className="flex flex-col gap-4 px-6 pb-6"
      onSubmit={(event) => {
        event.preventDefault();
        if (name.trim()) pick(name);
      }}
    >
      <div className="flex flex-wrap gap-1.5">
        {me && (
          <Button size="sm" variant="secondary" icon={ICONS.account} onClick={() => pick(me)}>
            {t("assign.me", { name: me })}
          </Button>
        )}
        {known.map((who) => (
          <Button key={who} size="sm" variant="ghost" onClick={() => pick(who)}>
            {who}
          </Button>
        ))}
      </div>
      <Field label={t("assign.name")} hint={t("assign.nameHint")}>
        {(id, describedBy) => (
          <TextInput
            id={id}
            aria-describedby={describedBy}
            value={name}
            maxLength={40}
            autoFocus
            onChange={(event) => setName(event.target.value)}
          />
        )}
      </Field>
      <div className="flex flex-wrap justify-end gap-2">
        <Button variant="ghost" className="mr-auto" onClick={() => pick(null)}>
          {t("assign.remove")}
        </Button>
        <Button variant="primary" type="submit" disabled={!name.trim()}>
          {t("assign.submit")}
        </Button>
      </div>
    </form>
  );
}

/** The assign menu's entries for conversations of one mailbox. */
export function useAssignMenu(threadIds: string[], accountId: string, current: string | null): MenuEntry[] {
  const { t } = useT();
  const { assign } = useAssignActions();
  const { me, known } = usePicks(accountId, current);
  return [
    ...(me && me !== current
      ? [{ label: t("assign.me", { name: me }), onSelect: () => void assign(threadIds, me) }]
      : []),
    ...known.map((who) => ({ label: who, onSelect: () => void assign(threadIds, who) })),
    { label: t("assign.other"), onSelect: () => useAssignDialog.getState().open(threadIds, accountId) },
    ...(current
      ? ["separator" as const, { label: t("assign.remove"), onSelect: () => void assign(threadIds, null) }]
      : []),
  ];
}

/** In the reader of a shared mailbox: who has the conversation, and whether it is done. */
export function AssignBar({ thread, account }: { thread: ThreadSummary; account: Account | undefined }) {
  if (!account || !marksShown(account)) return null;
  return <Bar thread={thread} account={account} />;
}

function Bar({ thread, account }: { thread: ThreadSummary; account: Account }) {
  const { t } = useT();
  const { setDone } = useAssignActions();
  const assignee = assigneeOf(thread.keywords);
  const done = isDone(thread.keywords);
  const items = useAssignMenu([thread.id], account.id, assignee);
  const kept = keepsMarks(account);
  const chip =
    "inline-flex h-7 items-center gap-1.5 rounded-full border px-2.5 text-[12.5px] font-semibold focus-visible:shadow-focus focus-visible:outline-none disabled:cursor-not-allowed disabled:opacity-50";
  return (
    <div className="flex flex-wrap items-center gap-1.5 px-1" role="group" aria-label={t("assign.bar")}>
      <Menu
        items={items}
        trigger={(menu) => (
          <button
            type="button"
            disabled={!kept}
            onClick={menu.toggle}
            aria-haspopup={menu["aria-haspopup"]}
            aria-expanded={menu["aria-expanded"]}
            aria-controls={menu["aria-controls"]}
            className={clsx(
              chip,
              assignee
                ? "border-accent/40 bg-accent-tint text-accent-ink"
                : "border-dashed border-line text-muted hover:border-accent hover:text-accent-ink",
            )}
          >
            <Icon icon={ICONS.account} size="xs" />
            {assignee ? t("assign.to", { name: assignee }) : t("assign.action")}
          </button>
        )}
      />
      <button
        type="button"
        disabled={!kept}
        aria-pressed={done}
        onClick={() => void setDone([thread.id], !done)}
        className={clsx(
          chip,
          done
            ? "border-success-ink/30 bg-success-tint text-success-ink"
            : "border-dashed border-line text-muted hover:border-accent hover:text-accent-ink",
        )}
      >
        <Icon icon={ICONS.done} size="xs" />
        {t("assign.done")}
      </button>
      {!kept && <span className="text-[12px] text-muted">{t("assign.unsupported")}</span>}
    </div>
  );
}

/** In a list row: "→ Name" and a check for done mail. */
export function RowMarks({ keywords }: { keywords: string[] | undefined }) {
  const { t } = useT();
  const assignee = assigneeOf(keywords);
  const done = isDone(keywords);
  if (!assignee && !done) return null;
  return (
    <span className="inline-flex shrink-0 items-center gap-1 text-[11px] font-semibold">
      {done && (
        <span className="inline-flex items-center gap-0.5 text-success-ink">
          <Icon icon={ICONS.done} size="xs" label={t("assign.done")} />
        </span>
      )}
      {assignee && (
        <span className="max-w-[8rem] truncate rounded-full bg-accent-tint px-1.5 text-accent-ink">
          {t("assign.to", { name: assignee })}
        </span>
      )}
    </span>
  );
}
