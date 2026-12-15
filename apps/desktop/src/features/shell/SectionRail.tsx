import clsx from "clsx";
import { Badge, Icon, IconButton, ICONS, Menu, NavIndicator, Tooltip } from "@uwusuite/design";
import { Avatar } from "@/components/ui/Avatar";
import { useT } from "@/i18n";
import { accountLabel } from "@/lib/accountLabel";
import { useFolders, useVisibleAccounts } from "@/lib/queries";
import { groupIcon } from "@/lib/senderGroups";
import { useUi } from "@/state/ui";
import { openGroup, useSenderGroups } from "../groups/useSenderGroups";
import { SECTIONS, useAvailableSections } from "./AppSwitch";

/** At most this many mailboxes get their own avatar; the rest are in the sidebar. */
const MAX_AVATARS = 4;
/** At most this many sender groups get their own icon; the rest are in a menu. */
const MAX_GROUPS = 5;

/**
 * The column at the window's left edge, 64 px on the canvas: mail, calendar and contacts at the
 * top, the settings and one avatar per mailbox at the bottom. A click on an avatar opens that
 * mailbox's inbox. Desktop and tablet only; the phones have their tab bar.
 */
export function SectionRail({ className }: { className?: string }) {
  const { t } = useT();
  const available = useAvailableSections();
  const section = useUi((s) => s.section);
  const setSection = useUi((s) => s.setSection);
  const setView = useUi((s) => s.setView);
  const openSettings = useUi((s) => s.openSettings);
  const setAddAccountOpen = useUi((s) => s.setAddAccountOpen);
  const view = useUi((s) => s.view);
  const { accounts } = useVisibleAccounts();
  const { data: folders = [] } = useFolders();
  const { data: groups = [] } = useSenderGroups();
  // With one more than fits, the menu would hold a single group: that one gets its icon instead.
  const railGroups = groups.length > MAX_GROUPS + 1 ? groups.slice(0, MAX_GROUPS) : groups;
  const moreGroups = groups.slice(railGroups.length);
  const activeGroup = section === "mail" && view.kind === "group" ? view.groupId : null;

  const openInbox = (accountId: string) => {
    const inbox = folders.find((f) => f.accountId === accountId && f.role === "inbox");
    setSection("mail");
    if (inbox) setView({ kind: "folder", accountId, folderId: inbox.id });
  };
  const topLevel = accounts.filter((a) => !a.parentId);

  return (
    <nav
      aria-label={t("nav.apps")}
      className={clsx("flex w-16 shrink-0 flex-col items-center gap-1.5 py-3", className)}
    >
      <NavIndicator />
      {SECTIONS.filter(({ id }) => available.includes(id)).map(({ id, icon }) => {
        const label = t(`nav.section.${id}`);
        // A group is a view of the mail, but its own icon is the one that lights up.
        const active = section === id && !(id === "mail" && activeGroup);
        return (
          <Tooltip key={id} content={label} side="right" wrapsControl>
            <button
              type="button"
              aria-label={label}
              aria-current={active ? "page" : undefined}
              data-uwu-reveal-origin={id === "mail" ? "" : undefined}
              onClick={() =>
                id === "mail" && activeGroup ? setView({ kind: "unified", role: "inbox" }) : setSection(id)
              }
              className={clsx(
                "grid size-11 place-items-center rounded-[14px] transition-colors",
                active ? "bg-accent-tint text-accent-ink" : "text-muted hover:bg-hairline hover:text-ink",
              )}
            >
              <Icon icon={icon} size="lg" />
            </button>
          </Tooltip>
        );
      })}

      {groups.length > 0 && <span className="my-1 h-px w-8 bg-line" aria-hidden />}
      {railGroups.map((group) => {
        const active = activeGroup === group.id;
        const label = group.unread > 0 ? `${group.name} (${group.unread})` : group.name;
        return (
          <Tooltip key={group.id} content={label} side="right" wrapsControl>
            <button
              type="button"
              aria-label={label}
              aria-current={active ? "page" : undefined}
              onClick={() => openGroup(group.id)}
              className={clsx(
                "relative grid size-11 place-items-center rounded-[14px] transition-colors",
                active ? "bg-accent-tint text-accent-ink" : "text-muted hover:bg-hairline hover:text-ink",
              )}
            >
              <Icon icon={groupIcon(group.icon)} size="lg" />
              <Badge count={group.unread} className="absolute -top-0.5 -right-0.5" />
            </button>
          </Tooltip>
        );
      })}
      {moreGroups.length > 0 && (
        <Menu
          side="below"
          items={moreGroups.map((group) => ({
            icon: groupIcon(group.icon),
            label: group.unread > 0 ? `${group.name} (${group.unread})` : group.name,
            onSelect: () => openGroup(group.id),
          }))}
          trigger={(menu) => (
            <IconButton
              icon={ICONS.more}
              label={t("groups.more", { count: moreGroups.length })}
              active={moreGroups.some((group) => group.id === activeGroup)}
              onClick={menu.toggle}
              aria-haspopup={menu["aria-haspopup"]}
              aria-expanded={menu["aria-expanded"]}
              aria-controls={menu["aria-controls"]}
            />
          )}
        />
      )}

      <span className="flex-1" />

      <IconButton icon={ICONS.settings} label={t("nav.settings")} onClick={() => openSettings()} />
      {topLevel.slice(0, MAX_AVATARS).map((account) => {
        const active = section === "mail" && view.kind === "folder" && view.accountId === account.id;
        const label = accountLabel(account);
        return (
          <Tooltip key={account.id} content={label} side="right" wrapsControl>
            <button
              type="button"
              aria-label={label}
              aria-current={active ? "true" : undefined}
              onClick={() => openInbox(account.id)}
              className={clsx(
                "grid size-11 place-items-center rounded-full transition-shadow",
                active && "ring-2 ring-accent",
              )}
            >
              <Avatar address={{ name: account.displayName || account.name, email: account.email }} size="sm" />
            </button>
          </Tooltip>
        );
      })}
      <IconButton icon={ICONS.add} label={t("nav.addAccount")} size="sm" onClick={() => setAddAccountOpen(true)} />
    </nav>
  );
}
