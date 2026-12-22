import { isAndroid, isIos } from "@/lib/device";
import { isTauri } from "./backend";
import type { NativeCall, NativeSnapshot } from "@/features/contacts/prm2/native";
import type { Address, OutgoingAttachment, ThreadPage, ThreadQuery } from "./types";

/** Something UwUMail was opened for on Android. */
export type LaunchAction =
  | {
      kind: "compose";
      draft: { to: Address[]; cc: Address[]; bcc: Address[]; subject: string; body: string };
      attachments: OutgoingAttachment[];
      /** Shared files left out because they are too big for a mail. */
      tooBig: string[];
    }
  | { kind: "open"; threadId: string; messageId: string }
  /** "Look" or a tap on an AI assistant's approval request. */
  | { kind: "approval"; accountId: string; approvalId: string }
  /** A News notification: one item opens it, more open the list of the source or collection. */
  | { kind: "news"; accountId: string; itemId?: string; sourceId?: string; collectionId?: string }
  /** A tap on a Space task's reminder: the task. */
  | { kind: "space"; accountId: string; taskId: string }
  /** A tap on Space's evening review. */
  | { kind: "spaceReview"; accountId: string }
  /** A tap on December's year review offer: the review with that year chosen. */
  | { kind: "spaceYearReview"; accountId: string; year: number }
  /** The Space widget or Quick Settings tile: the capture field, with text shared to "In Space" (Android). */
  | { kind: "spaceCapture"; text?: string }
  /** "Sprachnotiz" on a "Wie war …?" notification: the capture sheet for the contact. */
  | { kind: "prmCapture"; contactId: string }
  /** A chat export shared to UwUMail (Android's "Chat importieren" target). */
  | { kind: "prmImport"; filename: string; data: string };

/** UnifiedPush on Android: new mail for JMAP accounts through a distributor app. */
export interface PushStatus {
  /** Distributor apps on the phone. */
  distributors: { id: string; name: string }[];
  /** The one in use: picked in the settings, or the only one there is. */
  distributor: string | null;
  /** Switched on in the settings. */
  enabled: boolean;
  /** Switched on, instant mail wanted and a distributor there. */
  active: boolean;
  /** Accounts with a confirmed subscription, ones still setting up, and ones without push. */
  accounts: { active: number; waiting: number; other: number } | null;
  /** Accounts the distributor or the mail server refused. */
  failed: number;
  /** UwUMail is still registering. */
  working: boolean;
  /** UwUMail still keeps its own lasting connection (and its notification). */
  watchNeeded: boolean;
}

/** True inside the Android app. */
export const nativeAndroid = isTauri() && isAndroid;
/** True inside the iOS app. */
export const nativeIos = isTauri() && isIos;
/** True inside either phone app; everything below does nothing elsewhere. */
export const nativeMobile = nativeAndroid || nativeIos;

async function call<T>(command: string, args?: Record<string, unknown>): Promise<T | null> {
  if (!nativeMobile) return null;
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<T>(command, args);
}

/** Searches on the servers as well, including mail that was never downloaded. Null in the browser demo. */
export async function searchServer(query: ThreadQuery): Promise<ThreadPage | null> {
  if (!isTauri()) return null;
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<ThreadPage>("search_server", { query });
}

/** Phone-only pieces of the app shell. Safe to call anywhere. */
export const mobile = {
  /**
   * Language and tone for notifications shown while no window is open. With the app lock on,
   * notifications leave out what the mail says and Recents shows no preview. Android only:
   * on iOS nothing of UwUMail runs without the app.
   */
  setPrefs: (language: string, tone: string, appLock: boolean) =>
    call<void>("set_mobile_prefs", { language, tone, appLock }),
  /** Colors behind the status and navigation bars. */
  setSystemBars: (dark: boolean, background: string) => call<void>("set_system_bars", { dark, background }),
  requestNotifications: () => call<void>("mobile_action", { action: "requestNotifications" }),
  /** The first screen is drawn: the splash with Nyu may go. */
  uiReady: () => call<void>("mobile_action", { action: "uiReady" }),
  /** Android's settings for the lasting "waiting for mail" notification. */
  openWatchSettings: () => call<void>("mobile_action", { action: "watchSettings" }),

  /** UnifiedPush: what's installed and how far the accounts are. Null outside Android. */
  pushStatus: () => call<PushStatus>("push_status"),
  /** Switches UnifiedPush on or off with a distributor; answers with the status right after. */
  setUnifiedPush: (enabled: boolean, distributor: string | null) =>
    call<PushStatus>("set_unified_push", { enabled, distributor }),

  /** Days of mail kept complete on the phone (0 keeps everything). */
  setOfflineDays: (days: number) => call<void>("set_offline_days", { days: days > 0 ? days : null }),

  takeLaunchAction: () => call<LaunchAction>("take_launch_action"),
  onLaunchAction(listener: () => void) {
    if (!nativeMobile) return () => {};
    const pending = import("@tauri-apps/api/event").then(({ listen }) => listen("launch:action", listener));
    return () => void pending.then((unlisten) => unlisten());
  },

  /** PRM 2 on the phone (§7): what the widget, shortcuts and notifications need, and what they collected. */
  prm: {
    /** Hands over contacts, channels and the meetings to ask about; null switches all of it off. */
    sync: (snapshot: NativeSnapshot | null) => call<void>("prm_native_sync", { snapshot }),
    /** What the phone collected since the last call, handed out once. */
    take: async () => (await call<unknown[]>("prm_native_take")) ?? [],
    /** Android: whether the call log may be read; `request` asks the person. Null where there is none. */
    callLogAllowed: (request: boolean) => call<boolean | null>("prm_call_log_allowed", { request }),
    /** Android: calls since `since` (ms), newest last. */
    callLog: async (since: number) => (await call<NativeCall[]>("prm_call_log", { since })) ?? [],
  },

  /** Space on the phone (phase 4): the share sheet, widget and shortcut, and dictation. */
  space: {
    /** What the iPhone's share sheet or shortcut saved; it stays there until `ack`. */
    take: async () => (await call<{ id: string; text: string }[]>("space_native_take")) ?? [],
    /** The phone forgets these captures, which the page has kept. */
    ack: (ids: string[]) => call<void>("space_native_ack", { ids }),
    /** Today's tasks for the widget; null clears them. */
    sync: (today: { date: string; tasks: string[] } | null) => call<void>("space_native_sync", { today }),
    /** Whether the phone's own speech recognition writes `language` (e.g. "de-DE") without a server. */
    dictationAvailable: async (language: string) => (await call<boolean>("dictation_available", { language })) ?? false,
    /** Listens until `dictateStop` (Android also stops at a pause); the text, or null when nothing was understood. */
    dictate: (language: string) => call<string | null>("dictate", { language }),
    dictateStop: () => call<void>("dictate_stop"),
  },

  /** A short tick, e.g. when a swipe crosses its threshold. */
  async haptic(style: "light" | "medium" = "light") {
    if (nativeMobile) {
      const { impactFeedback } = await import("@tauri-apps/plugin-haptics");
      await impactFeedback(style).catch(() => undefined);
    } else if (typeof navigator !== "undefined" && "vibrate" in navigator) {
      navigator.vibrate(style === "light" ? 8 : 16);
    }
  },

  /** Whether the phone can check a fingerprint, face or screen lock. */
  async canLock() {
    if (!nativeMobile) return false;
    const { checkStatus } = await import("@tauri-apps/plugin-biometric");
    const status = await checkStatus().catch(() => null);
    // A PIN or pattern works too, even without enrolled biometrics.
    return status !== null && (status.isAvailable || status.errorCode === "biometryNotEnrolled");
  },

  /** Whether the phone says for sure it has no screen lock any more (then the app lock can't be opened).
   * Any other answer, a Face ID lockout or a failed check included, is no: that must never open it. */
  async noPasscode() {
    if (!nativeMobile) return false;
    const { checkStatus } = await import("@tauri-apps/plugin-biometric");
    const status = await checkStatus().catch(() => null);
    return status?.errorCode === "passcodeNotSet";
  },

  /** Asks for fingerprint, face or the phone's PIN. Resolves to false when cancelled. */
  async unlock(reason: string, title: string) {
    if (!nativeMobile) return true;
    const { authenticate } = await import("@tauri-apps/plugin-biometric");
    try {
      await authenticate(reason, { allowDeviceCredential: true, title });
      return true;
    } catch {
      return false;
    }
  },
};
