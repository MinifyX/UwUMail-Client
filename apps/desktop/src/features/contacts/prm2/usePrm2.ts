import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useMemo } from "react";
import { backend } from "@/backend/backend";
import { prmEnabled, PrmApi, PrmError, type PrmChannel, type PrmHandle } from "@/backend/prmChannels";
import { translate } from "@/i18n";
import { toast } from "@/state/toasts";
import { useContactsAccounts } from "../useContactsData";

// Under the contacts' key: "contacts:changed" refreshes all of it.
export const prm2Keys = {
  all: ["contacts", "prm2"] as const,
  settings: (accountId: string) => ["contacts", "prm2", accountId, "settings"] as const,
  channels: (accountId: string) => ["contacts", "prm2", accountId, "channels"] as const,
  handles: (accountId: string, filter: string) => ["contacts", "prm2", accountId, "handles", filter] as const,
  suggestions: (accountId: string) => ["contacts", "prm2", accountId, "suggestions"] as const,
  signals: (accountId: string, contactId: string) => ["contacts", "prm2", accountId, "signals", contactId] as const,
  messages: (accountId: string, filter: string) => ["contacts", "prm2", accountId, "messages", filter] as const,
  photos: (accountId: string) => ["contacts", "prm2", accountId, "photos"] as const,
};

/** The mailbox whose server keeps PRM 2 (the first one); null without any. */
export function usePrm2Account(): string | null {
  const { data: accounts = [] } = useContactsAccounts();
  return accounts.find((account) => account.prmChannels)?.accountId ?? null;
}

export function usePrm2Api(): PrmApi | null {
  const accountId = usePrm2Account();
  return useMemo(() => (accountId ? new PrmApi(accountId) : null), [accountId]);
}

/** The account's `prm.*` settings. */
export function usePrmValues(accountId: string | null) {
  return useQuery({
    queryKey: prm2Keys.settings(accountId ?? ""),
    queryFn: async () => (await backend().loadUserSettings(accountId!)).values,
    enabled: accountId !== null,
  });
}

/**
 * Whether the contacts show PRM: the switch on servers with PRM 2 (off by default), always on
 * servers with only PRM 1, never without any. Undefined while the switch is being read.
 */
export function usePrmOn(): boolean | undefined {
  const { data: accounts } = useContactsAccounts();
  const accountId = accounts?.find((account) => account.prmChannels)?.accountId ?? null;
  const { data: values } = usePrmValues(accountId);
  if (!accounts) return undefined;
  if (!accountId) return accounts.some((account) => account.prm);
  return values ? prmEnabled(values, true) : undefined;
}

const reason = (error: unknown) =>
  error instanceof PrmError && error.type === "prmDisabled"
    ? translate("prm2.error.disabled")
    : error instanceof Error
      ? error.message
      : String(error);

/** Runs a change, shows what went wrong, and refreshes everything PRM afterwards. */
export function usePrm2Run() {
  const client = useQueryClient();
  return async <T>(work: () => Promise<T>, done?: string): Promise<T | undefined> => {
    try {
      const result = await work();
      if (done) toast(translate(done), "success");
      return result;
    } catch (error) {
      toast(translate("contacts.toast.failed", { reason: reason(error) }), "error");
      return undefined;
    } finally {
      await client.invalidateQueries({ queryKey: ["contacts"] });
    }
  };
}

/** Saves settings keys at once (a preset, a single option, the switch). */
export function useSavePrmValues(accountId: string | null) {
  const run = usePrm2Run();
  return (patch: Record<string, unknown>) =>
    run(async () => {
      const saved = await backend().saveUserSettings(accountId!, patch);
      if (!saved.ok) throw new Error(saved.type);
    });
}

export function useChannels(api: PrmApi | null) {
  return useQuery({
    queryKey: prm2Keys.channels(api?.accountId ?? ""),
    queryFn: () => api!.channels(),
    enabled: api !== null,
  });
}

/** Only the channels the person made, in the order they were made. */
export const customChannels = (channels: PrmChannel[]) => channels.filter((channel) => channel.kind === "custom");

export function useHandles(api: PrmApi | null, filter: { contactId?: string; unassigned?: boolean }) {
  return useQuery({
    queryKey: prm2Keys.handles(api?.accountId ?? "", JSON.stringify(filter)),
    queryFn: () => api!.handles(filter),
    enabled: api !== null,
  });
}

export function useSuggestions(api: PrmApi | null) {
  return useQuery({
    queryKey: prm2Keys.suggestions(api?.accountId ?? ""),
    queryFn: () => api!.suggestions(),
    enabled: api !== null,
    // A server without the suggestions yet answers `unknownMethod`: then there are none.
    retry: false,
  });
}

export function useSignals(api: PrmApi | null, contactId: string) {
  return useQuery({
    queryKey: prm2Keys.signals(api?.accountId ?? "", contactId),
    queryFn: () => api!.signals(contactId),
    enabled: api !== null,
  });
}

/**
 * The channel to reach someone on: the one they write on most (by the days with chats), else the
 * most recently seen handle. Null without a handle in a channel with a link.
 */
export function mainChannel(
  handles: PrmHandle[],
  channels: PrmChannel[],
  dayCounts: Map<string, number> = new Map(),
): { channel: PrmChannel; handle: PrmHandle } | null {
  const candidates = handles
    .map((handle) => ({ handle, channel: channels.find((channel) => channel.id === handle.channelId) }))
    .filter((pair): pair is { handle: PrmHandle; channel: PrmChannel } => pair.channel !== undefined);
  candidates.sort(
    (a, b) =>
      (dayCounts.get(b.channel.id) ?? 0) - (dayCounts.get(a.channel.id) ?? 0) ||
      b.handle.lastSeen.localeCompare(a.handle.lastSeen),
  );
  return candidates[0] ?? null;
}
