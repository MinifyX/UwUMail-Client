import clsx from "clsx";
import { Button, Field, Icon, ICONS, Segmented, TextInput } from "@uwusuite/design";
import { useId, useState } from "react";
import { backend } from "@/backend/backend";
import type { Address, SenderGroup } from "@/backend/types";
import { Dialog } from "@/components/ui/Dialog";
import { useT } from "@/i18n";
import { useCompanyDomain } from "@/lib/queries";
import { GROUP_ICONS, type GroupIconKey, groupIcon, ruleFor } from "@/lib/senderGroups";
import { toast } from "@/state/toasts";
import { groupErrorText, openGroup, useGroupDialog, useSenderGroups } from "./useSenderGroups";

const NAME_MAX = 60;
const NEW = "";

/** Puts senders in a group (one there is, or a new one), or renames a group and picks its icon. */
export function GroupDialog() {
  const { t } = useT();
  const request = useGroupDialog((s) => s.request);
  const close = useGroupDialog((s) => s.close);
  const title = request?.kind === "edit" ? t("groups.edit.title") : t("groups.assign.title");
  return (
    <Dialog open={request !== null} onClose={close} title={title} width="sm">
      {request?.kind === "assign" && (
        <AssignForm key={request.senders.map((s) => s.email).join("|")} senders={request.senders} onDone={close} />
      )}
      {request?.kind === "edit" && <EditForm key={request.group.id} group={request.group} onDone={close} />}
    </Dialog>
  );
}

function AssignForm({ senders, onDone }: { senders: Address[]; onDone: () => void }) {
  const { t } = useT();
  const formId = useId();
  const { data: groups = [] } = useSenderGroups();
  const single = senders.length === 1 ? senders[0]! : null;
  // A whole domain only for one company sender: grouping everyone at a mail provider would hide people.
  const domain = useCompanyDomain(single?.email ?? "");
  const [whole, setWhole] = useState<"address" | "domain">("address");
  const [groupId, setGroupId] = useState<string>(groups[0]?.id ?? NEW);
  const [name, setName] = useState(single?.name?.trim().slice(0, NAME_MAX) ?? "");
  const [icon, setIcon] = useState<GroupIconKey>("server");
  const [busy, setBusy] = useState(false);
  const creating = groupId === NEW || !groups.some((g) => g.id === groupId);
  const rules = [
    ...new Set(
      senders.map((sender) =>
        whole === "domain" && domain ? `@${domain.toLowerCase()}` : ruleFor(sender.email, "address"),
      ),
    ),
  ];
  const who = single
    ? whole === "domain" && domain
      ? `@${domain}`
      : single.email
    : t("groups.assign.senders", { count: senders.length });

  const submit = async () => {
    if (creating && !name.trim()) return;
    setBusy(true);
    try {
      let target: SenderGroup;
      if (creating) {
        target = await backend().saveSenderGroup({ id: "", name: name.trim(), icon, rules, unread: 0 });
      } else {
        for (const rule of rules) await backend().addGroupRule(groupId, rule);
        target = groups.find((g) => g.id === groupId)!;
      }
      onDone();
      toast(t("groups.added", { who, name: target.name }), "success", undefined, {
        action: { label: t("groups.show"), run: () => openGroup(target.id) },
      });
    } catch (error) {
      toast(groupErrorText(error), "error");
    } finally {
      setBusy(false);
    }
  };

  return (
    <form
      id={formId}
      className="flex flex-col gap-4 px-6 pb-6"
      onSubmit={(event) => {
        event.preventDefault();
        void submit();
      }}
    >
      <p className="text-[13.5px] text-muted">{t("groups.assign.intro", { who })}</p>
      {single && domain && (
        <Segmented
          label={t("groups.assign.which")}
          value={whole}
          onChange={setWhole}
          options={[
            { value: "address", label: t("groups.assign.address") },
            { value: "domain", label: t("groups.assign.domain", { domain }) },
          ]}
        />
      )}
      {groups.length > 0 && (
        <fieldset className="flex flex-col gap-1">
          <legend className="mb-1.5 text-[13px] font-semibold">{t("groups.assign.group")}</legend>
          {[...groups, null].map((group) => {
            const value = group?.id ?? NEW;
            return (
              <label
                key={value}
                className={clsx(
                  "flex min-h-11 cursor-pointer items-center gap-3 rounded-xl px-3 transition-colors has-focus-visible:shadow-focus",
                  groupId === value ? "bg-accent-tint text-accent-ink" : "hover:bg-hairline",
                )}
              >
                <input
                  type="radio"
                  name={`${formId}-group`}
                  value={value}
                  checked={groupId === value}
                  onChange={() => setGroupId(value)}
                  className="sr-only"
                />
                <Icon icon={group ? groupIcon(group.icon) : ICONS.add} className="shrink-0" />
                <span className="min-w-0 flex-1 truncate text-[13.5px] font-semibold" title={group?.name}>
                  {group ? group.name : t("groups.assign.new")}
                </span>
                {group && (
                  <span className="shrink-0 text-[12px] text-muted">
                    {t("groups.senders", { count: group.rules.length })}
                  </span>
                )}
              </label>
            );
          })}
        </fieldset>
      )}
      {creating && <NameAndIcon name={name} icon={icon} onName={setName} onIcon={setIcon} />}
      <div className="flex justify-end gap-2 pt-1">
        <Button variant="ghost" onClick={onDone}>
          {t("common.cancel")}
        </Button>
        <Button variant="primary" type="submit" busy={busy} disabled={creating && !name.trim()}>
          {t("groups.assign.submit")}
        </Button>
      </div>
    </form>
  );
}

function EditForm({ group, onDone }: { group: SenderGroup; onDone: () => void }) {
  const { t } = useT();
  const [name, setName] = useState(group.name);
  const [icon, setIcon] = useState<GroupIconKey>(group.icon in GROUP_ICONS ? (group.icon as GroupIconKey) : "server");
  const [busy, setBusy] = useState(false);
  return (
    <form
      className="flex flex-col gap-4 px-6 pb-6"
      onSubmit={async (event) => {
        event.preventDefault();
        if (!name.trim()) return;
        setBusy(true);
        try {
          await backend().saveSenderGroup({ ...group, name: name.trim(), icon });
          onDone();
        } catch (error) {
          toast(groupErrorText(error), "error");
        } finally {
          setBusy(false);
        }
      }}
    >
      <NameAndIcon name={name} icon={icon} onName={setName} onIcon={setIcon} />
      <div className="flex justify-end gap-2 pt-1">
        <Button variant="ghost" onClick={onDone}>
          {t("common.cancel")}
        </Button>
        <Button variant="primary" type="submit" busy={busy} disabled={!name.trim()}>
          {t("common.save")}
        </Button>
      </div>
    </form>
  );
}

function NameAndIcon({
  name,
  icon,
  onName,
  onIcon,
}: {
  name: string;
  icon: GroupIconKey;
  onName: (name: string) => void;
  onIcon: (icon: GroupIconKey) => void;
}) {
  const { t } = useT();
  const radios = useId();
  return (
    <>
      <Field label={t("groups.name")} hint={t("groups.nameHint")}>
        {(id, describedBy) => (
          <TextInput
            id={id}
            aria-describedby={describedBy}
            value={name}
            maxLength={NAME_MAX}
            required
            autoFocus
            onChange={(event) => onName(event.target.value)}
          />
        )}
      </Field>
      <fieldset>
        <legend className="mb-1.5 text-[13px] font-semibold">{t("groups.icon")}</legend>
        <div className="grid grid-cols-6 gap-1.5">
          {(Object.keys(GROUP_ICONS) as GroupIconKey[]).map((key) => (
            <label
              key={key}
              title={t(`groups.icons.${key}`)}
              className={clsx(
                "grid size-11 cursor-pointer place-items-center rounded-xl transition-colors has-focus-visible:shadow-focus",
                icon === key
                  ? "bg-accent-tint text-accent-ink ring-2 ring-accent"
                  : "text-muted hover:bg-hairline hover:text-ink",
              )}
            >
              <input
                type="radio"
                name={radios}
                value={key}
                checked={icon === key}
                onChange={() => onIcon(key)}
                aria-label={t(`groups.icons.${key}`)}
                className="sr-only"
              />
              <Icon icon={GROUP_ICONS[key]} size="lg" />
            </label>
          ))}
        </div>
      </fieldset>
    </>
  );
}
