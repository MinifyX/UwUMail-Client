import { useQuery, useQueryClient } from "@tanstack/react-query";
import { create } from "zustand";
import { backend } from "@/backend/backend";
import type { SpamFinding, SpamRule, SpamSettings, SpamSettingValue } from "@/backend/types";
import { checkSet, ruleObject, spamCall, spamOne, type SpamScope } from "./spam";

// shortcut: one page of 1000 server rules (the server's query limit); page with `position` once a server keeps more.
const PAGE = 1000;

export type SpamTab = SpamScope | "settings";

const keys = {
  accounts: ["spam", "accounts"] as const,
  rules: (accountId: string, scope: SpamScope) => ["spam", accountId, scope, "rules"] as const,
  findings: (accountId: string, scope: SpamScope) => ["spam", accountId, scope, "findings"] as const,
  settings: (accountId: string) => ["spam", accountId, "settings"] as const,
};

/** Which mailbox and which part the spam filter shows. */
export const useSpamUi = create<{
  accountId: string | null;
  tab: SpamTab;
  setAccount: (accountId: string) => void;
  setTab: (tab: SpamTab) => void;
}>()((set) => ({
  accountId: null,
  tab: "own",
  setAccount: (accountId) => set({ accountId, tab: "own" }),
  setTab: (tab) => set({ tab }),
}));

export function useSpamAccounts() {
  return useQuery({ queryKey: keys.accounts, queryFn: () => backend().spamAccounts() });
}

/** Whether a mailbox has a spam filter to look after; undefined until known. */
export function useSpamAvailable(): boolean | undefined {
  const { data } = useSpamAccounts();
  return data && data.length > 0;
}

/** The mailbox the spam filter shows: the chosen one while it has one, else the first. */
export function useSpamAccount() {
  const { data = [] } = useSpamAccounts();
  const chosen = useSpamUi((s) => s.accountId);
  return data.find((a) => a.accountId === chosen) ?? data[0] ?? null;
}

async function fetchRules(accountId: string, scope: SpamScope): Promise<SpamRule[]> {
  if (scope === "own") {
    const { list } = await spamOne(accountId, "SenderList/get", { ids: null });
    return (list as Omit<SpamRule, "type" | "scope">[]).map((entry) => ({ ...entry, type: "sender", scope: "own" }));
  }
  const [, got] = await spamCall(accountId, [
    ["SpamRule/query", { limit: PAGE }],
    ["SpamRule/get", { "#ids": { resultOf: "0", name: "SpamRule/query", path: "/ids" } }],
  ]);
  return got!.list as SpamRule[];
}

export function useSpamRules(accountId: string, scope: SpamScope) {
  return useQuery({ queryKey: keys.rules(accountId, scope), queryFn: () => fetchRules(accountId, scope) });
}

export function useSpamFindings(accountId: string, scope: SpamScope) {
  return useQuery({
    queryKey: keys.findings(accountId, scope),
    queryFn: async () =>
      (await spamOne(accountId, scope === "own" ? "SenderList/findings" : "SpamRule/findings"))
        .findings as SpamFinding[],
  });
}

export function useSpamSettings(accountId: string, enabled: boolean) {
  return useQuery({
    queryKey: keys.settings(accountId),
    enabled,
    retry: false,
    queryFn: async (): Promise<SpamSettings> => {
      const answer = await spamOne(accountId, "SpamSettings/get");
      const values = { ...(answer.list as Record<string, SpamSettingValue>[])[0] };
      delete values.id;
      return {
        values,
        locked: (answer.locked ?? []) as string[],
        specs: (answer.specs ?? {}) as SpamSettings["specs"],
      };
    },
  });
}

/** Saving, checking and removing rules and settings; lists and findings reload after each change. */
export function useSpamActions(accountId: string, scope: SpamScope) {
  const client = useQueryClient();
  const own = scope === "own";
  const reload = () => {
    void client.invalidateQueries({ queryKey: ["spam", accountId] });
    // The app's list of blocked senders (settings) shows the own list too.
    if (own) void client.invalidateQueries({ queryKey: ["blockedSenders"] });
  };
  const set = async (args: Record<string, unknown>) => {
    try {
      const answer = await spamOne(accountId, own ? "SenderList/set" : "SpamRule/set", args);
      checkSet(answer);
      return answer;
    } finally {
      reload();
    }
  };
  return {
    /** What the rule check says about `rule` before it is saved (`except`: the rule it replaces). */
    check: async (rule: SpamRule, except?: string): Promise<SpamFinding[]> => {
      const object = ruleObject(rule);
      const answer = own
        ? await spamOne(accountId, "SenderList/check", { ...object, except })
        : await spamOne(accountId, "SpamRule/check", { rule: object, except });
      return answer.findings as SpamFinding[];
    },
    /** Adds `rule`, or saves it over `before`; own entries can't be changed, so they are replaced. */
    save: async (rule: SpamRule, before?: SpamRule) => {
      if (!before) return void (await set({ create: { k: ruleObject(rule) } }));
      if (!own) return void (await set({ update: { [before.id]: ruleObject(rule) } }));
      // Out first: the server refuses a value that is already listed, e.g. when only the note changed.
      await set({ destroy: [before.id] });
      try {
        await set({ create: { k: ruleObject(rule) } });
      } catch (error) {
        await set({ create: { k: ruleObject(before) } }).catch(() => undefined);
        throw error;
      }
    },
    remove: (rules: SpamRule[]) => set({ destroy: rules.map((rule) => rule.id) }),
    /** Adds removed rules again (the cleanup's undo): how many could not be. */
    restore: async (rules: SpamRule[]) => {
      const answer = await spamOne(accountId, own ? "SenderList/set" : "SpamRule/set", {
        create: Object.fromEntries(rules.map((rule, index) => [`k${index}`, ruleObject(rule)])),
      }).finally(reload);
      return Object.keys(answer.notCreated ?? {}).length;
    },
    saveSettings: async (patch: Record<string, SpamSettingValue>) => {
      try {
        checkSet(await spamOne(accountId, "SpamSettings/set", { update: { singleton: patch } }));
      } finally {
        reload();
      }
    },
  };
}
