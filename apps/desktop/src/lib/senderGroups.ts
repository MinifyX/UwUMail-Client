import { type IconProps, ICONS } from "@uwusuite/design";
import type { SenderGroup } from "@/backend/types";

/** The icons a group can have, by the key the engine keeps. */
export const GROUP_ICONS = {
  server: ICONS.server,
  notifications: ICONS.notifications,
  help: ICONS.help,
  stats: ICONS.stats,
  securityCheck: ICONS.securityCheck,
  parcel: ICONS.parcel,
  organization: ICONS.organization,
  card: ICONS.card,
  feed: ICONS.feed,
  people: ICONS.people,
  bot: ICONS.bot,
  cloud: ICONS.cloud,
} as const satisfies Record<string, IconProps["icon"]>;

export type GroupIconKey = keyof typeof GROUP_ICONS;

export function groupIcon(key: string): IconProps["icon"] {
  return GROUP_ICONS[key as GroupIconKey] ?? ICONS.collection;
}

/** The rule for a sender: the whole address, or `@domain` for the domain and its subdomains. */
export function ruleFor(email: string, whole: "address" | "domain"): string {
  const address = email.trim().toLowerCase();
  return whole === "domain" ? `@${address.slice(address.lastIndexOf("@") + 1)}` : address;
}

/** Whether a rule takes in a sender; the same matching as the engine's (and blocked senders'). */
export function matchesRule(rule: string, email: string): boolean {
  const address = email.trim().toLowerCase();
  if (!rule.startsWith("@")) return rule === address;
  const domain = address.slice(address.lastIndexOf("@") + 1);
  const wanted = rule.slice(1);
  return domain === wanted || domain.endsWith(`.${wanted}`);
}

/** The group a sender's mail goes to, and the rule that sends it there. */
export function groupOf(groups: SenderGroup[], email: string): { group: SenderGroup; rule: string } | null {
  for (const group of groups) {
    const rule = group.rules.find((each) => matchesRule(each, email));
    if (rule) return { group, rule };
  }
  return null;
}
