import { ACCENTS, type Accent } from "@uwusuite/design";
import { create } from "zustand";
import { persist } from "zustand/middleware";
import pkg from "../../package.json";
import type { ContrastSetting, MotionSetting, ThemeSetting } from "@uwusuite/design";
import { isPhoneDevice } from "@/lib/device";
import { isFontChoice, isSenderFonts, type FontChoice, type SenderFonts } from "@/lib/fonts";

export type { ContrastSetting, MotionSetting, ThemeSetting };

export type LayoutMode = "simple" | "pro";
export type ReportDigest = "off" | "daily" | "weekly";
/**
 * Simple or Pro only means something with room for columns: a phone always has its own one-column
 * layout, so it offers no choice and ignores the stored one (which still travels to the desktop
 * with the account's settings).
 */
export const layoutChoice = !isPhoneDevice;
/** Mail list rows: roomy cards with three lines, or two lines with a small picture. */
export type ListDensity = "relaxed" | "compact";
export type Tone = "playful" | "neutral";
/** Nyu's little scenes (sending, archiving, occasions, the AI thinking): see components/nyu/level. */
export const NYU_ANIMATIONS = ["on", "reduced", "off"] as const;
export type NyuAnimations = (typeof NYU_ANIMATIONS)[number];
export type LanguageSetting = "system" | "de" | "en";
export type RemoteImages = "ask" | "always";
/** Whether tracking pixels stay unloaded; "server" follows the account's server (on without one). */
export type BlockTrackers = "server" | "on" | "off";
/** Beta gets pre-releases (tags like v0.2.0-beta.1) before everyone else. */
export type UpdateChannel = "stable" | "beta";
/** How HTML mail looks while the app is dark. */
export type MailAppearance = "auto" | "light" | "dark";
/** Seconds a sent mail waits so it can still be taken back; 0 sends right away. */
export const UNDO_SEND_CHOICES = [0, 5, 10, 20, 30] as const;
export type UndoSendSeconds = (typeof UNDO_SEND_CHOICES)[number];
/** What swiping a mail in the phone list does. */
export type SwipeAction = "read" | "archive" | "spam" | "trash" | "flag" | "snooze" | "none";

/**
 * Times of the week without new-mail notifications, local time: from `from` to `to` ("HH:MM") on
 * `days` (0 = Sunday). Past midnight belongs to the day it starts on; `from === to` is the whole
 * day. Follows the account as `notify.quietHours` while enabled.
 */
export interface QuietHours {
  enabled: boolean;
  from: string;
  to: string;
  days: number[];
}

/** A snoozed mail, as `snooze:<id>` keeps it on the server. */
export interface SnoozeEntry {
  /** The mailbox, by its lower-case address. */
  account: string;
  /** The Message-ID header without angle brackets. */
  messageId: string;
  /** Where it came from: the IMAP path, or the JMAP mailbox names joined by "/". */
  folder: string;
  /** When it comes back, RFC 3339 in UTC (`2026-10-21T07:00:00Z`). */
  until: string;
}
/** Minutes in the background before the app lock asks again; 0 locks right away. */
export type LockAfter = 0 | 1 | 5 | 15;
/** Android: days of mail kept complete on the phone; 0 keeps everything. */
export type OfflineDays = 30 | 90 | 365 | 0;
/** The money AI costs are shown in where the person may choose (English): euros or dollars. */
export const CURRENCY_CHOICES = ["EUR", "USD"] as const;
export type CurrencyChoice = (typeof CURRENCY_CHOICES)[number];
/** Mailboxes shown apart, see lib/workspaces. */
export type Workspace = "private" | "business";
/**
 * A folder as every device knows it: its mailbox's address (lower case) and its path, levels
 * joined by "/" (see lib/arrangement).
 */
export interface FolderRef {
  account: string;
  folder: string;
}

/** A text snippet the composer inserts, see lib/templates. Follows the account as `template:<id>`. */
export interface MailTemplate {
  name: string;
  /** Put in when the mail has no subject yet; may be empty. */
  subject: string;
  html: string;
}

export interface Settings {
  onboarded: boolean;
  layout: LayoutMode;
  listDensity: ListDensity;
  tone: Tone;
  theme: ThemeSetting;
  /** High contrast: follow the system's setting, or override it. This device only. */
  contrast: ContrastSetting;
  /** The accent colour of buttons, selection and focus; Nyu and the logo stay pink. This device only. */
  accent: Accent;
  /** Animations: follow the system's reduced-motion setting, or override it. */
  motion: MotionSetting;
  /**
   * Capped at "reduced" while motion is reduced (setting or operating system). App-wide, for every
   * mailbox; follows the account that keeps the settings as `nyu.animations`.
   */
  nyuAnimations: NyuAnimations;
  language: LanguageSetting;
  conversations: boolean;
  remoteImages: RemoteImages;
  blockTrackers: BlockTrackers;
  /** Addresses and `@domains` whose remote images are always allowed, see lib/trustedSenders. */
  trustedSenders: string[];
  /** Ask before a link from a mail opens. Disguised links ask anyway. */
  linkConfirm: boolean;
  /** Registrable domains (lower-case, punycode) whose links open without asking, see lib/links. */
  linkDomains: string[];
  /** The message header shows every address in full. Kept on this device only. */
  showAddressDetails: boolean;
  /**
   * Which UwUMail account's server keeps the settings that follow the account (see
   * state/accountSync): an account id, "" for the first one that can, or "off".
   */
  settingsSyncAccount: string;
  mailAppearance: MailAppearance;
  /** Light images in mails shown dark are recolored too, see features/mail/darkImages. */
  darkImages: boolean;
  /** Light/dark choices remembered per sender address (lowercase). */
  senderAppearance: Record<string, "light" | "dark">;
  /** Folder ids whose subfolders are hidden in the sidebar. */
  collapsedFolders: string[];
  /** Mailbox (account) ids opened in the sidebar; the others are folded, new ones too. */
  expandedAccounts: string[];
  /**
   * Sender pictures from elsewhere: people's pictures and company logos. Off, only contacts'
   * photos and people on a UwUMail server.
   */
  senderPictures: boolean;
  /**
   * The proxy remote pictures, sender pictures and one-click unsubscribes take (`socks5://…`,
   * `http://…`); empty for none. Stays on this device.
   */
  privacyProxy: string;
  /** Closing the window keeps UwUMail running in the tray. */
  runInBackground: boolean;
  /** Desktop: the global shortcut that opens quick capture into Space (Tauri's accelerator form); "" is none. */
  captureShortcut: string;
  /** New-mail notifications name sender and subject; off, they only say that new mail came. */
  notifyShowContent: boolean;
  /** Notifications of mails with a sign-in code show the code on the lock screen too. */
  notifyCodeOnLockScreen: boolean;
  /** Parcels ring when they come today, are delivered or wait to be picked up. */
  notifyShipments: boolean;
  /** New News items of sources and collections that notify. */
  notifyNews: boolean;
  /** Mailboxes (lower-case addresses) whose new mail doesn't notify. Follows the account as `notify.muted:<addr>`. */
  notifyMuted: string[];
  quietHours: QuietHours;
  /** Snoozed mail by its random id. Follows the account as `snooze:<id>`. */
  snoozes: Record<string, SnoozeEntry>;
  updateChannel: UpdateChannel;
  /** UwUMail looks for new versions by itself. */
  updateChecks: boolean;
  undoSendSeconds: UndoSendSeconds;
  /** Phone list: swiping right and left. */
  swipeRight: SwipeAction;
  swipeLeft: SwipeAction;
  /** Android: ask for fingerprint, face or PIN when UwUMail opens. */
  appLock: boolean;
  appLockAfter: LockAfter;
  offlineDays: OfflineDays;
  /** Private and business mailboxes shown apart, one workspace at a time. */
  workspaces: boolean;
  activeWorkspace: Workspace;
  /** Own names for the workspaces; empty keeps "Private" and "Business". */
  workspaceNames: Record<Workspace, string>;
  /** Mailboxes in the business workspace; all others are private. Kept while the feature is off. */
  businessAccounts: string[];
  /**
   * The AI assistant reads appointments out of every opened mail by itself (costs tokens per
   * mail). Follows the account as `assist.refineEvents`.
   */
  assistRefineEvents: boolean;
  /** Dates in mails are offered for the calendar, see lib/dates. Follows the account as `mail.detectEvents`. */
  detectEvents: boolean;
  /** AI costs in English: euros or dollars (other languages have their own currency). This device only. */
  assistCurrency: CurrencyChoice;
  /** The mail list in sections per label. This device only. */
  groupByLabel: boolean;
  /** How often the report overview's summary notifies, see lib/reportDigest. This device only. */
  reportDigest: ReportDigest;
  /** When it last did (ms); 0 until the first look, which only starts the count. */
  reportDigestAt: number;
  /** The sidebar's labels are folded away. */
  labelsCollapsed: boolean;
  /** The font of the interface and of mails, see lib/fonts. This device only. */
  font: FontChoice;
  /** Serif fonts in HTML mails become `font`, or stay as the sender wrote them. This device only. */
  senderFonts: SenderFonts;
  /**
   * Mailboxes (addresses, lower case) left out of the unified views and their counts; they stay
   * in the sidebar. Follows the account as `unified.hidden:<address>`.
   */
  unifiedHidden: string[];
  /** Folders the unified inbox shows besides the inboxes. Follows the account as `unified.folders:<id>`. */
  unifiedFolders: FolderRef[];
  /** Mailbox addresses in the sidebar's order; empty keeps the usual order. Follows the account as `accounts.order`. */
  accountsOrder: string[];
  /** Folders pinned to "Favorites" atop the sidebar. Follows the account as `folders.favorite:<id>`. */
  favoriteFolders: FolderRef[];
  /** Folders the sidebar leaves out. Follows the account as `folders.hidden:<id>`. */
  hiddenFolders: FolderRef[];
  /** The sidebar shows hidden folders anyway (dimmed). This device only. */
  showHiddenFolders: boolean;
  /**
   * Sending asks first when the text mentions an attachment and none is there. Follows the account
   * as `compose.attachmentReminder`.
   */
  attachmentReminder: boolean;
  /** Text snippets by id (16 random characters), see lib/templates. */
  templates: Record<string, MailTemplate>;
}

interface SettingsActions {
  update: (patch: Partial<Settings>) => void;
  /** An address or an `@domain`. */
  trustSender: (entry: string) => void;
  untrustSenders: (entries: string[]) => void;
  rememberLinkDomain: (domain: string) => void;
  forgetLinkDomains: (domains: string[]) => void;
  rememberAppearance: (email: string, appearance: "light" | "dark") => void;
  forgetAppearances: () => void;
  toggleFolder: (folderId: string) => void;
  toggleAccount: (accountId: string) => void;
  setAccountWorkspace: (accountId: string, workspace: Workspace) => void;
  saveTemplate: (id: string, template: MailTemplate) => void;
  deleteTemplate: (id: string) => void;
}

export const DEFAULT_SETTINGS: Settings = {
  onboarded: false,
  layout: "simple",
  listDensity: "relaxed",
  tone: "playful",
  theme: "system",
  contrast: "system",
  accent: "pink",
  motion: "system",
  nyuAnimations: "on",
  language: "system",
  conversations: true,
  remoteImages: "ask",
  blockTrackers: "server",
  trustedSenders: [],
  linkConfirm: true,
  linkDomains: [],
  showAddressDetails: false,
  settingsSyncAccount: "",
  mailAppearance: "auto",
  darkImages: true,
  senderAppearance: {},
  collapsedFolders: [],
  expandedAccounts: [],
  senderPictures: true,
  privacyProxy: "",
  runInBackground: true,
  captureShortcut: "CommandOrControl+Shift+Space",
  notifyShowContent: true,
  notifyCodeOnLockScreen: false,
  notifyShipments: true,
  notifyNews: true,
  notifyMuted: [],
  quietHours: { enabled: false, from: "22:00", to: "07:00", days: [0, 1, 2, 3, 4, 5, 6] },
  snoozes: {},
  // Someone who installed a beta wants the next beta too.
  updateChannel: pkg.version.includes("-") ? "beta" : "stable",
  updateChecks: true,
  undoSendSeconds: 10,
  swipeRight: "read",
  swipeLeft: "archive",
  appLock: false,
  appLockAfter: 5,
  offlineDays: 90,
  workspaces: false,
  activeWorkspace: "private",
  workspaceNames: { private: "", business: "" },
  businessAccounts: [],
  assistRefineEvents: false,
  detectEvents: true,
  assistCurrency: "EUR",
  groupByLabel: false,
  reportDigest: "weekly",
  reportDigestAt: 0,
  labelsCollapsed: false,
  font: "uwu",
  senderFonts: "replace",
  unifiedHidden: [],
  unifiedFolders: [],
  accountsOrder: [],
  favoriteFolders: [],
  hiddenFolders: [],
  showHiddenFolders: false,
  attachmentReminder: true,
  templates: {},
};

export const useSettings = create<Settings & SettingsActions>()(
  persist(
    (set) => ({
      ...DEFAULT_SETTINGS,
      update: (patch) => set(patch),
      trustSender: (entry) =>
        set((state) => ({
          trustedSenders: [...new Set([...state.trustedSenders, entry.toLowerCase()])],
        })),
      untrustSenders: (entries) =>
        set((state) => ({ trustedSenders: state.trustedSenders.filter((entry) => !entries.includes(entry)) })),
      rememberLinkDomain: (domain) =>
        set((state) => ({ linkDomains: [...new Set([...state.linkDomains, domain.toLowerCase()])] })),
      forgetLinkDomains: (domains) =>
        set((state) => ({ linkDomains: state.linkDomains.filter((domain) => !domains.includes(domain)) })),
      rememberAppearance: (email, appearance) =>
        set((state) => ({ senderAppearance: { ...state.senderAppearance, [email.toLowerCase()]: appearance } })),
      forgetAppearances: () => set({ senderAppearance: {} }),
      toggleFolder: (folderId) =>
        set((state) => ({
          collapsedFolders: state.collapsedFolders.includes(folderId)
            ? state.collapsedFolders.filter((id) => id !== folderId)
            : [...state.collapsedFolders, folderId],
        })),
      toggleAccount: (accountId) =>
        set((state) => ({
          expandedAccounts: state.expandedAccounts.includes(accountId)
            ? state.expandedAccounts.filter((id) => id !== accountId)
            : [...state.expandedAccounts, accountId],
        })),
      setAccountWorkspace: (accountId, workspace) =>
        set((state) => {
          const others = state.businessAccounts.filter((id) => id !== accountId);
          return { businessAccounts: workspace === "business" ? [...others, accountId] : others };
        }),
      saveTemplate: (id, template) => set((state) => ({ templates: { ...state.templates, [id]: template } })),
      deleteTemplate: (id) =>
        set((state) => {
          const rest = { ...state.templates };
          delete rest[id];
          return { templates: rest };
        }),
    }),
    {
      name: "uwumail.settings",
      version: 1,
      // A value this version doesn't know (left by a newer one) falls back to the default.
      // Only the settings this version knows, each of the type it has here: a stored key can't
      // shadow an action (`update`) or bring a value the app can't read (as in the webmail).
      merge: (persisted, current) => {
        const state = { ...current };
        const stored = persisted && typeof persisted === "object" ? (persisted as Record<string, unknown>) : {};
        const target = state as unknown as Record<string, unknown>;
        for (const [key, fallback] of Object.entries(DEFAULT_SETTINGS)) {
          if (!Object.hasOwn(stored, key)) continue;
          const value = stored[key];
          const fits =
            fallback === null
              ? true
              : Array.isArray(fallback)
                ? Array.isArray(value)
                : typeof fallback === "object"
                  ? typeof value === "object" && value !== null && !Array.isArray(value)
                  : typeof value === typeof fallback;
          if (fits) target[key] = value;
        }
        if (!(NYU_ANIMATIONS as readonly unknown[]).includes(state.nyuAnimations)) {
          state.nyuAnimations = DEFAULT_SETTINGS.nyuAnimations;
        }
        if (!["system", "normal", "high"].includes(state.contrast)) state.contrast = DEFAULT_SETTINGS.contrast;
        if (!(ACCENTS as readonly unknown[]).includes(state.accent)) state.accent = DEFAULT_SETTINGS.accent;
        if (!isFontChoice(state.font)) state.font = DEFAULT_SETTINGS.font;
        if (!isSenderFonts(state.senderFonts)) state.senderFonts = DEFAULT_SETTINGS.senderFonts;
        const isText = (value: unknown) => typeof value === "string";
        state.unifiedHidden = state.unifiedHidden.filter(isText);
        state.accountsOrder = state.accountsOrder.filter(isText);
        state.notifyMuted = state.notifyMuted.filter(isText);
        for (const field of ["unifiedFolders", "favoriteFolders", "hiddenFolders"] as const) {
          state[field] = state[field].filter((ref) => isText(ref?.account) && isText(ref?.folder));
        }
        state.templates = Object.fromEntries(
          Object.entries(state.templates).filter(([, template]) => isTemplateShape(template)),
        );
        state.snoozes = Object.fromEntries(Object.entries(state.snoozes).filter(([, entry]) => isSnoozeShape(entry)));
        const quiet = state.quietHours as Partial<QuietHours>;
        if (
          typeof quiet.enabled !== "boolean" ||
          typeof quiet.from !== "string" ||
          typeof quiet.to !== "string" ||
          !Array.isArray(quiet.days)
        ) {
          state.quietHours = DEFAULT_SETTINGS.quietHours;
        }
        return state;
      },
    },
  ),
);

function isTemplateShape(value: unknown): value is MailTemplate {
  if (typeof value !== "object" || value === null) return false;
  const entry = value as Record<string, unknown>;
  return typeof entry.name === "string" && typeof entry.subject === "string" && typeof entry.html === "string";
}

function isSnoozeShape(value: unknown): value is SnoozeEntry {
  if (typeof value !== "object" || value === null) return false;
  const entry = value as Record<string, unknown>;
  return (
    typeof entry.account === "string" &&
    typeof entry.messageId === "string" &&
    typeof entry.folder === "string" &&
    typeof entry.until === "string"
  );
}

/** The layout in use: the stored one, except on a phone, which has no choice (see `layoutChoice`). */
export function useLayout(): LayoutMode {
  const layout = useSettings((s) => s.layout);
  return layoutChoice ? layout : "simple";
}
