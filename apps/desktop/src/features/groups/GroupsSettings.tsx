import { Button, Icon, IconButton, ICONS } from "@uwusuite/design";
import { useState } from "react";
import { backend } from "@/backend/backend";
import type { SenderGroup } from "@/backend/types";
import { useT } from "@/i18n";
import { groupIcon } from "@/lib/senderGroups";
import { toast } from "@/state/toasts";
import { useUi } from "@/state/ui";
import { groupErrorText, openGroup, useGroupDialog, useSenderGroups } from "./useSenderGroups";

/**
 * Settings → Groups: the sender groups with their senders; rename, icon, add or take out senders,
 * delete. Groups are made from a mail ("Add to group…"); they're kept on this device.
 */
export function GroupsSettings() {
  const { t } = useT();
  const { data: groups = [], isPending } = useSenderGroups();
  return (
    <div className="flex flex-col gap-5 py-4">
      <div className="flex gap-3">
        <span className="grid size-10 shrink-0 place-items-center rounded-2xl bg-accent-tint text-accent">
          <Icon icon={ICONS.collection} size="lg" />
        </span>
        <div>
          <p className="text-sm font-semibold">{t("groups.settings.title")}</p>
          <p className="text-[13px] text-muted">{t("groups.settings.intro")}</p>
        </div>
      </div>
      {!isPending && groups.length === 0 && (
        <p className="rounded-2xl bg-canvas px-4 py-3 text-[13px] text-muted">{t("groups.settings.empty")}</p>
      )}
      {groups.map((group) => (
        <GroupCard key={group.id} group={group} />
      ))}
    </div>
  );
}

function GroupCard({ group }: { group: SenderGroup }) {
  const { t } = useT();
  const closeSettings = useUi((s) => s.closeSettings);
  const [rule, setRule] = useState("");
  const [busy, setBusy] = useState(false);
  const run = async (action: () => Promise<unknown>) => {
    setBusy(true);
    try {
      await action();
      return true;
    } catch (error) {
      toast(groupErrorText(error), "error");
      return false;
    } finally {
      setBusy(false);
    }
  };
  const remove = () =>
    void run(async () => {
      await backend().deleteSenderGroup(group.id);
      // The mail is back in the inboxes; the group comes back the way it was.
      const undo = () =>
        void backend()
          .saveSenderGroup({ ...group, id: "" })
          .catch((error: unknown) => toast(groupErrorText(error), "error"));
      toast(t("groups.deleted", { name: group.name }), "success", undefined, {
        duration: 8000,
        action: { label: t("toast.undo"), run: undo },
      });
    });

  return (
    <section className="flex flex-col gap-3 rounded-2xl border border-line p-3.5" aria-label={group.name}>
      <div className="flex items-center gap-3">
        <span className="grid size-9 shrink-0 place-items-center rounded-xl bg-accent-tint text-accent-ink">
          <Icon icon={groupIcon(group.icon)} />
        </span>
        <div className="min-w-0 flex-1">
          <p className="truncate text-sm font-semibold" title={group.name}>
            {group.name}
          </p>
          <p className="text-[12.5px] text-muted">
            {t("groups.senders", { count: group.rules.length })}
            {group.unread > 0 && ` · ${t("groups.unread", { count: group.unread })}`}
          </p>
        </div>
        <Button
          size="sm"
          variant="ghost"
          onClick={() => {
            closeSettings();
            openGroup(group.id);
          }}
        >
          {t("groups.open")}
        </Button>
        <IconButton
          icon={ICONS.edit}
          size="sm"
          label={t("groups.edit.title")}
          onClick={() => useGroupDialog.getState().open({ kind: "edit", group })}
        />
        <IconButton icon={ICONS.delete} size="sm" label={t("groups.delete")} disabled={busy} onClick={remove} />
      </div>
      {group.rules.length > 0 && (
        <ul className="flex flex-wrap gap-1.5" aria-label={t("groups.sendersTitle")}>
          {group.rules.map((each) => (
            <li
              key={each}
              className="inline-flex h-8 max-w-full items-center gap-1 rounded-full bg-canvas pr-1 pl-3 text-[12.5px]"
            >
              <span className="min-w-0 truncate" title={each}>
                {each.startsWith("@") ? t("groups.domainRule", { domain: each.slice(1) }) : each}
              </span>
              <IconButton
                icon={ICONS.close}
                size="sm"
                label={t("groups.removeSender", { sender: each })}
                disabled={busy}
                onClick={() => void run(() => backend().removeGroupRule(group.id, each))}
              />
            </li>
          ))}
        </ul>
      )}
      <form
        className="flex gap-2"
        onSubmit={async (event) => {
          event.preventDefault();
          if (rule.trim() && (await run(() => backend().addGroupRule(group.id, rule)))) setRule("");
        }}
      >
        <input
          value={rule}
          onChange={(event) => setRule(event.target.value)}
          placeholder={t("groups.addPlaceholder")}
          aria-label={t("groups.addSender")}
          className="h-9 min-w-0 flex-1 rounded-full border border-line bg-surface px-3.5 text-[13px] placeholder:text-muted focus:border-accent focus:shadow-focus focus:outline-none"
        />
        <Button size="sm" type="submit" icon={ICONS.add} disabled={!rule.trim()} busy={busy}>
          {t("groups.addSender")}
        </Button>
      </form>
    </section>
  );
}
