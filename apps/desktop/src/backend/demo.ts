import { AssistError, BackendError, type Backend, type Distribution, type MacIntegration } from "./backend";
import { DemoApprovals } from "./demo-approvals";
import { DemoAssist } from "./demo-assist";
import { DEVICE_ASSIST_SCOPE } from "./types";
import { isDangerous } from "@/lib/attachments";
import { confirmDangerousFile } from "@/state/dangerousFile";
import { hasLabel, matchesLabels } from "@/lib/labelFilter";
import { movesTo } from "@/lib/shipments";
import { groupOf, matchesRule } from "@/lib/senderGroups";
import { unsubscribeFallback, unsubscribeMail } from "@/lib/unsubscribe";
import type { SaveOutcome } from "@/lib/settingsSyncQueue";
import type { TrackerPolicy } from "@/features/mail/trackers";
import { demoAttachmentBlob } from "./demo-attachments";
import { DemoCalendar } from "./demo-calendar";
import { DemoContacts } from "./demo-contacts";
import { DemoEntries, demoDay } from "./demo-prm";
import { DemoPrmChannels } from "./demo-prm-channels";
import { DemoMasked } from "./demo-masked";
import { blobToDataUrl, companyLogoFrom } from "./pictureBlobs";
import { DemoInvites } from "./demo-invites";
import { DemoSignatures } from "./demo-signatures";
import type { DomainSignatureChange } from "@/lib/domainSignatures";
import { buildFolders, buildMessages, DEMO_ACCOUNTS, DEMO_IMAGE_TEXT, welcomeMessage } from "./demo-data";
import { DEMO_PROFILE_PICTURES, DEMO_REMOTE_PICTURES, demoSenderPicture } from "./demo-pictures";
import { demoRulesScript, demoValidateSieve } from "./demo-rules";
import { DemoNews, demoNewsPicture } from "./demo-news";
import { DemoSpace } from "./demo-space";
import { DemoSpam } from "./demo-spam";
import { DEMO_GRACE_DAYS, DemoReceipts } from "./demo-receipts";
import { DemoUwudocs } from "./demo-uwudocs";
import { demoShipments } from "./demo-shipments";
import { demoReportOverview, isReportMail } from "./demo-reports";
import type {
  VerificationCode,
  AiDraft,
  McpApproval,
  AiConsent,
  AiDestination,
  AiDestinationState,
  AssistFeature,
  MaskedAddressInput,
  MaskedAddressPatch,
  ProfilePicture,
  ProfilePicturePatch,
  UwuDocsDocument,
  UwuDocsPatch,
  UwuDocsStatus,
  ServerAccountFeatures,
  IgnoredSender,
  Shipment,
  ReportAccount,
  ReportOverview,
  SenderGroup,
  ShipmentAccount,
  ShipmentRecognition,
  ShipmentInput,
  ShipmentPatch,
  ShipmentRefusal,
  ShipmentEvent,
  ShipmentStatus,
  ReceiptDocument,
  ReceiptExportInput,
  ReceiptFilter,
  ReceiptPatch,
  NewsInvocation,
  BackupEmail,
  BackupFilter,
  ShareLevel,
  LabelCount,
  LabelRef,
  BlockedSender,
  Account,
  AccountVacation,
  Vacation,
  AssistComposeRequest,
  AssistEstimateMethod,
  AssistEventsResult,
  AssistFeatures,
  AssistLabelInput,
  AssistLabelPatch,
  LabelBase,
  AssistProbeInput,
  AssistProviderInput,
  AssistScope,
  AssistSettingsPatch,
  AssistStreamHandlers,
  AssistSummarizeRequest,
  AttachmentContent,
  Address,
  BackendEvent,
  BirthdayFeatures,
  BirthdayImportEntry,
  BirthdayImportResult,
  BirthdayScan,
  Contact,
  ContactEntry,
  ContactEntryInput,
  Money,
  ContactInput,
  ContactsAccount,
  PrmSettings,
  DiscoveredSettings,
  DraftContent,
  OutgoingAttachment,
  DraftSaveResult,
  EventDeleteScope,
  EventInput,
  FlagChange,
  MarkReadScope,
  Folder,
  Identity,
  ImageSizeProbe,
  ImageTextResult,
  LocalModelServer,
  MailtoDraft,
  MovedMessage,
  SnoozedMessage,
  UnsnoozeOutcome,
  Message,
  ParticipationStatus,
  NewAccount,
  OutgoingMessage,
  Protocol,
  QueuedSend,
  ScheduledKind,
  ScheduledReceipt,
  ScheduledRef,
  ScheduledSend,
  SendLaterInfo,
  SenderPicture,
  SenderPictureLookup,
  Signature,
  ThreadDetail,
  ThreadPage,
  ThreadQuery,
  ThreadSummary,
  UnsubscribeOutcome,
  UpdateInfo,
} from "./types";
import { matchesSearch, parseSearch } from "@/lib/searchQuery";
import { ASSIGNED_PREFIX, DONE_KEYWORD } from "@/lib/assignment";

const OAUTH_DOMAINS: Record<string, "microsoft" | "google"> = {
  "gmail.com": "google",
  "googlemail.com": "google",
  "outlook.com": "microsoft",
  "hotmail.com": "microsoft",
  "live.com": "microsoft",
  "outlook.de": "microsoft",
};

/** Demo domains that pretend to offer JMAP. */
const JMAP_DOMAINS = ["fastmail.com", "fastmail.fm", "uwumail.example", "stalwart.example"];
/** Domains whose UwUMail server makes app passwords through a browser sign-in. */
const UWUMAIL_LOGIN_DOMAINS = ["uwumail.example"];
/**
 * Domains found only through their MX host, which then shows (like a split-horizon DNS without SRV
 * records and an autoconfig proxy answering 502): domain → MX host, a UwUMail server.
 */
const MX_ONLY_DOMAINS: Record<string, string> = { "minifyx.example": "mail.bitlynx.example" };

const DEMO_FREEMAIL = new Set(["gmail.com", "gmx.de", "web.de", "outlook.com", "icloud.com", "posteo.de", "proton.me"]);

const wait = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

/** Like the engine: conversations the trash lists hold only their trashed messages. */
const TRASHED_THREAD = "trash:";

/** Stands in for the native save dialog: the browser downloads it. */
function downloadLink(url: string, name: string) {
  const link = document.createElement("a");
  link.href = url;
  link.download = name;
  link.click();
}

function lang(): "de" | "en" {
  return navigator.language.toLowerCase().startsWith("de") ? "de" : "en";
}

function uniqueAddresses(addresses: Address[]): Address[] {
  const seen = new Set<string>();
  return addresses.filter((a) => {
    const key = a.email.toLowerCase();
    if (seen.has(key)) return false;
    seen.add(key);
    return true;
  });
}

/** A mail sent later in the demo. */
interface DemoLater {
  kind: ScheduledKind;
  message: OutgoingMessage;
  sendAt: string;
  timer: ReturnType<typeof setTimeout> | undefined;
}

/** In-memory engine with sample data. Used by `pnpm dev` in a normal browser. */
export class DemoBackend implements Backend {
  readonly kind = "demo";

  private accounts: Account[] = structuredClone(DEMO_ACCOUNTS);
  private folders: Folder[] = DEMO_ACCOUNTS.flatMap((a) => buildFolders(a.id, lang(), !a.parentId));
  // Newsletters and offers carry a List-Unsubscribe like the real ones; the bakery's server
  // doesn't take the one click, so its mail address is the way back.
  private messages: Message[] = buildMessages(lang()).map((message) =>
    /newsletter|aktion|offer|deal/i.test(message.subject)
      ? {
          ...message,
          unsubscribe: message.from.email.endsWith("@kaffeekuchen.example")
            ? {
                oneClick: true,
                url: "https://kaffeekuchen.example/abmelden",
                mailto: "mailto:abmelden@kaffeekuchen.example",
              }
            : {
                oneClick: true,
                url: "https://pixelparts.example/unsubscribe",
                mailto: "mailto:leave@pixelparts.example?subject=unsubscribe",
              },
        }
      : message,
  );
  private listeners = new Set<(event: BackendEvent) => void>();
  private nextId = 1000;
  private attachmentUrls = new Map<string, string>();
  private mailtoTaken = false;
  /** Draft key → the demo message that holds the draft, and what the composer sent. */
  private drafts = new Map<string, { messageId: string; draft: OutgoingMessage }>();
  private blocked: BlockedSender[] = [];
  /** Signatures kept on this device; the JMAP mailbox's live on its "server" (serverSignatures). */
  private signatures: Signature[] = [];
  private serverSignatures = new DemoSignatures([
    {
      // Like the server's identity signatures: the address's own one, under the address's id.
      id: DEMO_ACCOUNTS[0]!.id,
      html:
        lang() === "de"
          ? "<p>Liebe Grüße<br><b>Mini</b> · UwUMail-Team</p>"
          : "<p>Kind regards<br><b>Mini</b> · UwUMail team</p>",
    },
  ]);
  private identities: Identity[] = [
    {
      id: "id-studio",
      accountId: DEMO_ACCOUNTS[0]!.id,
      email: "hallo@uwumail.example",
      name: "Mini vom Studio",
      primary: false,
      fromServer: true,
    },
  ];
  private queued = new Map<string, { timer: ReturnType<typeof setTimeout>; message: OutgoingMessage }>();
  /** Mail sent later: the JMAP mailbox's "server" holds it, the others this "device". */
  private later = new Map<string, DemoLater>();

  constructor() {
    setTimeout(() => {
      const message = welcomeMessage(lang(), `msg-${this.nextId++}`);
      this.messages.push(message);
      this.emit({ type: "mail:received", accountId: message.accountId, messageIds: [message.id] });
      this.emit({ type: "mail:changed", accountId: message.accountId });
    }, 20_000);
  }

  async listAccounts() {
    await wait(80);
    return structuredClone(this.accounts);
  }

  async listIdentities(): Promise<Identity[]> {
    await wait(60);
    const own = this.accounts.map((a) => ({
      id: a.id,
      accountId: a.id,
      email: a.email,
      name: a.displayName,
      primary: true,
      fromServer: false,
    }));
    return structuredClone(own.flatMap((o) => [o, ...this.identities.filter((i) => i.accountId === o.accountId)]));
  }

  async addIdentity(accountId: string, email: string, name: string): Promise<Identity> {
    await wait(120);
    const account = this.accounts.find((a) => a.id === accountId);
    if (!account) throw new BackendError("not_found", "Account not found");
    if (!/^[^@\s]+@[^@\s]+\.[^@\s]+$/.test(email.trim())) {
      throw new BackendError("invalid_input", `"${email}" isn't a valid email address.`);
    }
    const taken = [account.email, ...this.identities.filter((i) => i.accountId === accountId).map((i) => i.email)];
    if (taken.some((e) => e.toLowerCase() === email.trim().toLowerCase())) {
      throw new BackendError("invalid_input", "This address is already set up.");
    }
    const identity = {
      id: `id-${this.nextId++}`,
      accountId,
      email: email.trim(),
      name: name.trim(),
      primary: false,
      fromServer: false,
    };
    this.identities.push(identity);
    return structuredClone(identity);
  }

  async renameIdentity(identityId: string, name: string) {
    await wait(80);
    const account = this.accounts.find((a) => a.id === identityId);
    if (account) account.displayName = name.trim();
    const identity = this.identities.find((i) => i.id === identityId);
    if (identity) identity.name = name.trim();
  }

  async removeIdentity(identityId: string) {
    await wait(80);
    this.identities = this.identities.filter((i) => i.id !== identityId);
  }

  async listSignatures() {
    await wait(60);
    return structuredClone(this.signatures);
  }

  async saveSignature(signature: Signature) {
    await wait(120);
    const saved = { ...signature, id: signature.id || `sig-${this.nextId++}` };
    const email = saved.email.toLowerCase();
    this.signatures = this.signatures.map((s) =>
      s.email.toLowerCase() === email && s.id !== saved.id
        ? { ...s, forNew: saved.forNew ? false : s.forNew, forReplies: saved.forReplies ? false : s.forReplies }
        : s,
    );
    const index = this.signatures.findIndex((s) => s.id === saved.id);
    if (index >= 0) this.signatures[index] = saved;
    else this.signatures.push(saved);
    return structuredClone(saved);
  }

  async deleteSignature(signatureId: string) {
    await wait(80);
    this.signatures = this.signatures.filter((s) => s.id !== signatureId);
  }

  async putSyncedSignature(signature: Signature) {
    await wait(40);
    const index = this.signatures.findIndex((s) => s.id === signature.id);
    if (index >= 0) this.signatures[index] = structuredClone(signature);
    else this.signatures.push(structuredClone(signature));
    return structuredClone(signature);
  }

  /** The JMAP demo mailbox plays a UwUMail server with signatures per domain. */
  private async serverIdentities(): Promise<Identity[]> {
    const jmap = new Set(this.accounts.filter((a) => a.protocol === "jmap").map((a) => a.id));
    return (await this.listIdentities()).filter((identity) => jmap.has(identity.accountId));
  }

  async domainSignatures() {
    await wait(60);
    const identities = await this.serverIdentities();
    const accounts = [...new Set(identities.map((identity) => identity.accountId))];
    return accounts.map((accountId) => ({
      accountId,
      overview: this.serverSignatures.overview(identities.filter((identity) => identity.accountId === accountId)),
    }));
  }

  /** The demo's replies: the JMAP mailbox and Microsoft 365 with its shared mailbox. */
  private demoVacations = new Map<string, Vacation>();

  async vacations() {
    await wait(150);
    return this.accounts.map((account) => this.vacationOf(account));
  }

  async saveVacation(accountId: string, vacation: Vacation) {
    await wait(150);
    const account = this.accounts.find((a) => a.id === accountId);
    if (!account) throw new BackendError("not_found", "This mailbox no longer exists.");
    const kept = this.vacationOf(account);
    if (!kept.vacation)
      throw new BackendError("not_supported", "UwUMail can't set the out-of-office reply of this mailbox.");
    const exchange = kept.support === "exchange";
    this.demoVacations.set(accountId, {
      ...vacation,
      subject: exchange ? null : vacation.subject?.trim() || null,
      external: exchange ? (vacation.external ?? { audience: "all", text: "" }) : null,
    });
    return this.vacationOf(account);
  }

  private vacationOf(account: Account): AccountVacation {
    const support =
      account.protocol === "jmap"
        ? "jmap"
        : account.auth === "microsoft"
          ? "exchange"
          : account.auth === "google"
            ? "google"
            : "imap";
    if (support !== "jmap" && support !== "exchange")
      return { accountId: account.id, support, vacation: null, error: null };
    const empty: Vacation = {
      enabled: false,
      from: null,
      to: null,
      subject: null,
      text: "",
      external: support === "exchange" ? { audience: "all", text: "" } : null,
    };
    return { accountId: account.id, support, vacation: this.demoVacations.get(account.id) ?? empty, error: null };
  }

  async saveDomainSignatures(accountId: string, change: DomainSignatureChange) {
    await wait(100);
    const identities = (await this.serverIdentities()).filter((identity) => identity.accountId === accountId);
    if (identities.length === 0) throw new BackendError("not_supported", "This mailbox has no signatures per domain.");
    return { accountId, overview: this.serverSignatures.change(identities, change) };
  }

  /** The JMAP demo mailbox plays a UwUMail server with the settings extension, in memory. */
  // The demo shows the contacts with PRM on (`prm.enabled`, off by default on a real server).
  private userSettings = new Map<string, { state: number; values: Record<string, unknown> }>([
    [DEMO_ACCOUNTS[0]!.id, { state: 0, values: { "prm.enabled": true } }],
  ]);

  async settingsSyncAccounts() {
    await wait(120);
    return this.accounts.filter((account) => account.protocol === "jmap").map((account) => account.id);
  }

  async loadUserSettings(accountId: string) {
    await wait(60);
    const settings = this.userSettings.get(accountId) ?? { state: 0, values: {} };
    return { state: String(settings.state), values: structuredClone(settings.values) };
  }

  async saveUserSettings(accountId: string, patch: Record<string, unknown>, ifInState?: string): Promise<SaveOutcome> {
    await wait(80);
    const current = this.userSettings.get(accountId) ?? { state: 0, values: {} };
    if (ifInState !== undefined && ifInState !== String(current.state)) return { ok: false, type: "stateMismatch" };
    const values = { ...current.values };
    for (const [key, value] of Object.entries(patch)) {
      if (value === null) delete values[key];
      else values[key] = structuredClone(value);
    }
    const state = current.state + 1;
    this.userSettings.set(accountId, { state, values });
    this.emit({ type: "settings:changed", accountId, state: String(state) });
    if ("shipments" in patch) {
      // Like the server: switching parcels off deletes the mailbox's parcels.
      if (patch.shipments === "off") this.shipmentList = this.shipmentList.filter((s) => s.accountId !== accountId);
      this.emit({ type: "shipments:changed" });
    }
    return { ok: true, state: String(state) };
  }

  /** The JMAP demo mailbox plays a UwUMail server with Sieve: one rules script per account, in memory. */
  private rules = new Map<string, { script: string | null; active: boolean }>([
    ["acc-private", { script: demoRulesScript(lang()), active: true }],
  ]);

  async ruleAccounts() {
    await wait(100);
    // A shared mailbox's rules are its server's, not the login's.
    return this.accounts
      .filter((account) => account.protocol === "jmap" && !account.serverShared)
      .map((account) => account.id);
  }

  async mailRulesAvailable(accountId?: string) {
    const accounts = await this.ruleAccounts();
    return accountId ? accounts.includes(accountId) : accounts.length > 0;
  }

  private rulesAccount(accountId?: string) {
    const account = accountId
      ? this.accounts.find((a) => a.id === accountId)
      : this.accounts.find((a) => a.protocol === "jmap");
    if (!account) throw new BackendError("not_supported", "None of your mailboxes can keep mail rules.");
    if (account.protocol !== "jmap") {
      throw new BackendError("not_supported", "Mail rules need a mailbox on a UwUMail server.");
    }
    return account.id;
  }

  async mailRules(accountId?: string) {
    await wait(150);
    return structuredClone(this.rules.get(this.rulesAccount(accountId)) ?? { script: null, active: false });
  }

  async saveMailRules(script: string, accountId?: string) {
    await wait(250);
    const id = this.rulesAccount(accountId);
    const problem = demoValidateSieve(script);
    if (problem) throw new BackendError("invalid_input", problem);
    this.rules.set(id, { script, active: true });
  }

  async validateMailRules(script: string, accountId?: string) {
    await wait(200);
    this.rulesAccount(accountId);
    return demoValidateSieve(script);
  }

  async microsoftAdminConsentUrl(email: string): Promise<string> {
    const domain = email.split("@")[1]?.toLowerCase() ?? "common";
    return `https://login.microsoftonline.com/${domain}/adminconsent?client_id=demo`;
  }

  async discoverSettings(email: string): Promise<DiscoveredSettings> {
    await wait(700);
    const domain = email.split("@")[1]?.toLowerCase();
    if (!domain || !email.includes("@")) throw new BackendError("invalid_input", "Not an email address");
    const oauth = OAUTH_DOMAINS[domain];
    if (oauth === "google") {
      return {
        email,
        providerName: "Google Mail",
        oauth,
        imap: { host: "imap.gmail.com", port: 993, security: "tls" },
        smtp: { host: "smtp.gmail.com", port: 465, security: "tls" },
        username: email,
        source: "ispdb",
      };
    }
    if (oauth === "microsoft") {
      return {
        email,
        providerName: "Microsoft 365",
        oauth,
        imap: { host: "outlook.office365.com", port: 993, security: "tls" },
        smtp: { host: "smtp.office365.com", port: 587, security: "starttls" },
        username: email,
        source: "microsoft",
      };
    }
    const mx = MX_ONLY_DOMAINS[domain];
    if (mx) {
      return {
        email,
        imap: { host: mx, port: 993, security: "tls" },
        smtp: { host: mx, port: 465, security: "tls" },
        username: email,
        source: "mailserver",
        jmap: `https://${mx}/.well-known/jmap`,
        viaMx: mx,
        uwumailLogin: true,
      };
    }
    if (JMAP_DOMAINS.includes(domain)) {
      return {
        email,
        providerName: domain.startsWith("fastmail") ? "Fastmail" : undefined,
        imap: { host: `imap.${domain}`, port: 993, security: "tls" },
        smtp: { host: `smtp.${domain}`, port: 465, security: "tls" },
        username: email,
        source: "autoconfig",
        jmap: domain.startsWith("fastmail")
          ? "https://api.fastmail.com/jmap/session"
          : `https://${domain}/.well-known/jmap`,
        uwumailLogin: UWUMAIL_LOGIN_DOMAINS.includes(domain) || undefined,
      };
    }
    return {
      email,
      imap: { host: `imap.${domain}`, port: 993, security: "tls" },
      smtp: { host: `smtp.${domain}`, port: 465, security: "tls" },
      username: email,
      source: "guess",
    };
  }

  async addAccount(input: NewAccount) {
    await wait(1200);
    // The browser demo has no OAuth round trip: the desktop app opens the
    // provider's page and listens on loopback for the answer. Pretending it
    // worked would show a mailbox that no sign-in stands behind.
    if (input.auth !== "password") {
      throw new BackendError("not_supported", "Signing in with a provider needs the desktop app.");
    }
    if (input.password === "wrong") {
      throw new BackendError("auth_failed", "The server rejected the password.");
    }
    const account: Account = {
      id: `acc-${this.nextId++}`,
      name: input.accountName?.trim() || input.email,
      email: input.email,
      displayName: input.displayName,
      color: input.color,
      auth: input.auth,
      status: { state: "idle" },
      protocol: input.protocol,
      protocols: input.jmapUrl && input.auth === "password" ? ["imap", "jmap"] : ["imap"],
    };
    this.accounts.push(account);
    this.folders.push(...buildFolders(account.id, lang()));
    this.emit({ type: "mail:changed", accountId: account.id });
    return structuredClone(account);
  }

  async setAccountProtocol(accountId: string, protocol: Protocol) {
    await wait(900);
    const account = this.accounts.find((a) => a.id === accountId);
    if (!account) throw new BackendError("not_found", "This mailbox no longer exists.");
    if (!account.protocols.includes(protocol)) {
      throw new BackendError("invalid_input", "This mailbox can't use that protocol.");
    }
    account.protocol = protocol;
    this.emit({ type: "mail:changed", accountId });
    return structuredClone(account);
  }

  async removeAccount(accountId: string, options?: { keepShared?: boolean }) {
    const shared = this.accounts.filter((a) => a.parentId === accountId);
    const removed = new Set([accountId]);
    for (const account of shared) {
      // The ones the mail server shares with this login can't stay without it.
      if (options?.keepShared && !account.serverShared) delete account.parentId;
      else removed.add(account.id);
    }
    const parentId = this.accounts.find((a) => a.id === accountId)?.parentId;
    const email = this.accounts.find((a) => a.id === accountId)?.email;
    if (parentId && email) this.dismissedShared.add(`${parentId}:${email.toLowerCase()}`);
    this.accounts = this.accounts.filter((a) => !removed.has(a.id));
    this.folders = this.folders.filter((f) => !removed.has(f.accountId));
    this.messages = this.messages.filter((m) => !removed.has(m.accountId));
    this.emit({ type: "mail:changed", accountId });
    this.emit({ type: "accounts:changed" });
  }

  /** Found shared mailboxes the person removed: a search doesn't bring them back. */
  private dismissedShared = new Set<string>();

  private sharedParent(accountId: string) {
    const account = this.accounts.find((a) => a.id === accountId);
    if (!account) throw new BackendError("not_found", "This mailbox no longer exists.");
    if (account.auth !== "microsoft" || account.parentId) {
      throw new BackendError("not_supported", "Only Microsoft 365 work or school accounts have shared mailboxes.");
    }
    return account;
  }

  private addShared(parent: Account, email: string, displayName: string) {
    const account: Account = {
      id: `acc-${this.nextId++}`,
      name: email.split("@")[1] ?? email,
      email,
      displayName,
      color: parent.color,
      auth: "microsoft",
      status: { state: "idle" },
      protocol: "imap",
      protocols: ["imap"],
      parentId: parent.id,
    };
    // Right after the account and its other shared mailboxes.
    const last = this.accounts.reduce((at, a, i) => (a.id === parent.id || a.parentId === parent.id ? i : at), -1);
    this.accounts.splice(last + 1, 0, account);
    this.folders.push(...buildFolders(account.id, lang(), false));
    return account;
  }

  async findSharedMailboxes(accountId: string) {
    const parent = this.sharedParent(accountId);
    await wait(900);
    // The demo tenant shares one mailbox with Mini; it comes back unless it was removed by hand.
    const team = DEMO_ACCOUNTS.find((a) => a.parentId === parent.id);
    const added: Account[] = [];
    if (
      team &&
      !this.accounts.some((a) => a.email === team.email) &&
      !this.dismissedShared.has(`${parent.id}:${team.email}`)
    ) {
      added.push(this.addShared(parent, team.email, team.displayName));
    }
    parent.sharedSearch = "done";
    this.emit({ type: "accounts:changed" });
    return { state: "done" as const, added: structuredClone(added) };
  }

  async addSharedMailbox(accountId: string, email: string, displayName?: string) {
    const parent = this.sharedParent(accountId);
    await wait(900);
    const address = email.trim();
    if (!/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(address)) {
      throw new BackendError("invalid_input", "That isn't a mail address.");
    }
    if (this.accounts.some((a) => a.email.toLowerCase() === address.toLowerCase())) {
      throw new BackendError("invalid_input", "This mailbox is already in UwUMail.");
    }
    this.dismissedShared.delete(`${parent.id}:${address.toLowerCase()}`);
    const account = this.addShared(parent, address, displayName?.trim() || address.split("@")[0]!);
    this.emit({ type: "mail:changed", accountId: account.id });
    this.emit({ type: "accounts:changed" });
    return structuredClone(account);
  }

  async signInAgain(_accountId: string): Promise<Account> {
    throw new BackendError("not_supported", "Signing in with a provider needs the desktop app.");
  }

  async renameAccount(accountId: string, name: string) {
    const account = this.accounts.find((a) => a.id === accountId);
    if (!account) throw new BackendError("not_found", "This mailbox no longer exists.");
    if (name.trim().length > 100) throw new BackendError("invalid_input", "A mailbox name has at most 100 characters.");
    account.name = name.trim() || account.email;
    this.emit({ type: "accounts:changed" });
  }

  async deviceName() {
    return null;
  }

  async uwumailLoginAvailable(accountId: string) {
    const account = this.accounts.find((a) => a.id === accountId);
    const domain = account?.email.split("@")[1] ?? "";
    return account?.auth === "password" && UWUMAIL_LOGIN_DOMAINS.includes(domain);
  }

  async uwumailSignInAgain(accountId: string, _name: string): Promise<Account> {
    await wait(900);
    const account = this.accounts.find((a) => a.id === accountId);
    if (!account) throw new BackendError("not_found", "This mailbox no longer exists.");
    account.status = { state: "idle" };
    this.emit({ type: "account:status", accountId, status: account.status });
    return structuredClone(account);
  }

  async syncNow(accountId?: string) {
    const targets = this.accounts.filter((a) => !accountId || a.id === accountId);
    for (const account of targets) {
      account.status = { state: "syncing" };
      this.emit({ type: "account:status", accountId: account.id, status: account.status });
    }
    await wait(900);
    for (const account of targets) {
      account.status = { state: "idle" };
      this.emit({ type: "account:status", accountId: account.id, status: account.status });
    }
  }

  async listFolders(accountId?: string) {
    await wait(60);
    return this.folders
      .filter((f) => !accountId || f.accountId === accountId)
      .map((folder) => {
        const inFolder = this.messages.filter(
          (m) => m.folderId === folder.id && !this.hiddenReport(m) && !this.hiddenInInbox(m),
        );
        return { ...folder, total: inFolder.length, unread: inFolder.filter((m) => !m.flags.seen).length };
      });
  }

  private calendar = new DemoCalendar(
    lang(),
    () => this.emit({ type: "calendar:changed" }),
    () => this.addressBook.contacts(),
  );

  async calendars() {
    await wait(100);
    return this.calendar.calendars().filter((c) => this.accounts.some((a) => a.id === c.accountId));
  }

  async calendarsAvailable() {
    return (await this.calendarAccounts()).some((account) => account.source !== null);
  }

  async calendarAccounts() {
    await wait(80);
    return this.calendar.accounts(this.accounts.map((a) => a.id));
  }

  async setCalDavUrl(accountId: string) {
    await wait(80);
    if (!this.accounts.some((a) => a.id === accountId)) throw new BackendError("not_found", "Account not found");
    throw new BackendError("not_supported", "The demo has no CalDAV server.");
  }

  async createCalendar(input: { accountId?: string; name: string; color: string | null }) {
    await wait(150);
    return this.calendar.createCalendar(input);
  }

  async updateCalendar(id: string, patch: { name?: string; color?: string | null; isVisible?: boolean }) {
    await wait(100);
    this.calendar.updateCalendar(id, patch);
  }

  async deleteCalendar(id: string) {
    await wait(150);
    this.calendar.deleteCalendar(id);
  }

  async setDefaultCalendar(id: string) {
    await wait(80);
    this.calendar.setDefaultCalendar(id);
  }

  async calendarPeople(accountId: string) {
    await wait(80);
    return this.calendar.people(accountId);
  }

  async shareCalendar(calendarId: string, personId: string, level: ShareLevel | null) {
    await wait(150);
    this.calendar.shareCalendar(calendarId, personId, level);
  }

  /** Demo events are floating, so the viewer's zone changes nothing. */
  async calendarEvents(from: string, to: string, _timeZone?: string) {
    await wait(150);
    return this.calendar.occurrences(from, to);
  }

  async createEvent(input: EventInput) {
    await wait(150);
    return this.calendar.createEvent(input);
  }

  async updateEvent(eventId: string, input: EventInput, occurrenceStart?: string) {
    await wait(150);
    this.calendar.updateEvent(eventId, input, occurrenceStart);
  }

  async deleteEvent(occurrenceId: string, scope: EventDeleteScope) {
    await wait(120);
    this.calendar.deleteEvent(occurrenceId, scope);
  }

  private invites = new DemoInvites();

  private invitationMail(messageId: string): Message {
    const message = this.messages.find((m) => m.id === messageId);
    if (!message) throw new BackendError("not_found", "Message not found");
    return message;
  }

  async mailInvitation(messageId: string) {
    await wait(120);
    return this.invites.scheduling(this.invitationMail(messageId), lang() === "de");
  }

  async respondToInvitation(messageId: string, status: Exclude<ParticipationStatus, "needs-action">, comment?: string) {
    await wait(300);
    this.invites.respond(this.invitationMail(messageId), status, comment);
  }

  async removeCancelledEvent(messageId: string) {
    await wait(200);
    this.invites.remove(this.invitationMail(messageId));
  }

  async birthdayFeatures(): Promise<BirthdayFeatures[]> {
    await wait(40);
    // The first mailbox plays a UwUMail server with the birthdays calendar and the import.
    const first = DEMO_ACCOUNTS[0]!.id;
    return this.accounts.map((account) => ({
      accountId: account.id,
      server: account.id === first,
      import: account.id === first,
    }));
  }

  async scanBirthdays(accountId: string): Promise<BirthdayScan> {
    await wait(250);
    if (accountId !== DEMO_ACCOUNTS[0]!.id) throw new BackendError("not_supported", "The demo has no calendar here.");
    return { candidates: this.calendar.scanBirthdays(), truncated: false };
  }

  async importBirthdays(accountId: string, entries: BirthdayImportEntry[]): Promise<BirthdayImportResult> {
    await wait(300);
    if (accountId !== DEMO_ACCOUNTS[0]!.id) throw new BackendError("not_supported", "The demo has no calendar here.");
    const found = new Map(this.calendar.scanBirthdays().map((candidate) => [candidate.eventId, candidate]));
    const result: BirthdayImportResult = { imported: [], failed: [] };
    for (const entry of entries) {
      const candidate = found.get(entry.eventId);
      if (!candidate) {
        result.failed.push({ eventId: entry.eventId, reason: "notFound" });
        continue;
      }
      try {
        let contactId: string;
        let created = false;
        if ("contactId" in entry) {
          this.addressBook.setBirthday(entry.contactId, candidate.birthday, entry.overwrite === true);
          contactId = entry.contactId;
        } else {
          contactId = this.addressBook.createNamed(entry.newContactName, candidate.birthday);
          created = true;
        }
        // Like the server: an event of a calendar that is only read stays where it is.
        if (candidate.mayDeleteEvent) this.calendar.removeEvent(entry.eventId);
        result.imported.push({ eventId: entry.eventId, contactId, created, eventDeleted: candidate.mayDeleteEvent });
      } catch (error) {
        result.failed.push({ eventId: entry.eventId, reason: error instanceof Error ? error.message : String(error) });
      }
    }
    return result;
  }

  // Only the first demo mailbox plays a server with address books.
  private addressBook = new DemoContacts(lang(), DEMO_ACCOUNTS[0]!.id, () => this.emit({ type: "contacts:changed" }));

  async contactsAvailable() {
    return (await this.contactsAccounts()).some((account) => account.source !== null);
  }

  async contactsAccounts(): Promise<ContactsAccount[]> {
    await wait(80);
    const first = DEMO_ACCOUNTS[0]!.id;
    return this.accounts.map((account) =>
      account.id === first
        ? {
            accountId: account.id,
            source: "jmap",
            carddavUrl: null,
            problem: null,
            checked: true,
            prm: true,
            prmCalendars: true,
            prmChannels: true,
          }
        : {
            accountId: account.id,
            source: null,
            carddavUrl: null,
            problem: lang() === "de" ? "Die Demo hat hier kein Adressbuch." : "The demo has no address book here.",
            checked: true,
          },
    );
  }

  async setCardDavUrl(accountId: string) {
    await wait(80);
    if (!this.accounts.some((a) => a.id === accountId)) throw new BackendError("not_found", "Account not found");
    throw new BackendError("not_supported", "The demo has no CardDAV server.");
  }

  async addressBooks() {
    await wait(60);
    return this.accounts.some((a) => a.id === DEMO_ACCOUNTS[0]!.id) ? this.addressBook.addressBooks() : [];
  }

  async createAddressBook(name: string) {
    await wait(120);
    return this.addressBook.createAddressBook(name);
  }

  async renameAddressBook(id: string, name: string) {
    await wait(60);
    this.addressBook.renameAddressBook(id, name);
  }

  async deleteAddressBook(id: string) {
    await wait(120);
    this.addressBook.deleteAddressBook(id);
  }

  async setDefaultAddressBook(id: string) {
    await wait(60);
    this.addressBook.setDefaultAddressBook(id);
  }

  async contacts() {
    await wait(100);
    return this.accounts.some((a) => a.id === DEMO_ACCOUNTS[0]!.id) ? this.addressBook.contacts() : [];
  }

  /** The demo's address book is always known: the same contacts. */
  knownContacts() {
    return this.contacts();
  }

  async createContact(input: ContactInput) {
    await wait(150);
    return this.addressBook.createContact(input);
  }

  async updateContact(id: string, input: ContactInput) {
    await wait(150);
    this.addressBook.updateContact(id, input);
  }

  async deleteContact(id: string) {
    await wait(120);
    this.entries.contactGone(id);
    this.addressBook.deleteContact(id);
  }

  private entries = new DemoEntries(lang(), this.addressBook, () => this.emit({ type: "contacts:changed" }));
  private prm2 = new DemoPrmChannels(
    lang(),
    () => this.addressBook.contacts(),
    (id, day) => this.addressBook.touched(id, day, "channel"),
    () => this.emit({ type: "contacts:changed" }),
    (suggestion, accept) => this.applySuggestion(suggestion, accept),
  );

  /** What the server does when a suggestion is accepted (docs/jmap-prm-channels.md, PrmSuggestion/set). */
  private applySuggestion(
    { kind, contactId, payload }: { kind: string; contactId: string | null; payload: Record<string, unknown> },
    accept: Record<string, unknown>,
  ) {
    const paid = payload.amount as Money;
    const debtOf = (id: unknown) => {
      const found = contactId ? this.entries.of(contactId).find((e) => e.id === id) : undefined;
      if (!found || found.kind !== "debt") throw new BackendError("invalid_input", "That debt is gone.");
      return found;
    };
    if (kind === "payment") {
      if (accept.action === "settle") {
        const debt = debtOf(accept.debtId);
        this.entries.update(debt, { ...debt, settled: true });
      } else if (accept.action === "subtract") {
        const debt = debtOf(accept.debtId);
        const units = (a: string) => Math.round(Number(a) * 100);
        const rest = units(debt.amount.amount) - units(paid.amount);
        if (rest <= 0) this.entries.update(debt, { ...debt, settled: true });
        else {
          this.entries.update(debt, { ...debt, amount: { ...debt.amount, amount: (rest / 100).toFixed(2) } });
          this.entries.create({ ...debt, amount: paid, settled: true, date: demoDay() });
        }
      } else if (accept.action === "create") {
        const card = typeof accept.contactId === "string" ? accept.contactId : contactId;
        if (!card) throw new BackendError("invalid_input", "Pick a contact.");
        this.entries.create({
          kind: "debt",
          contactIds: [card],
          title:
            typeof accept.title === "string" ? accept.title : typeof payload.note === "string" ? payload.note : "–",
          text: null,
          date: demoDay(),
          direction: payload.direction === "out" ? "owesMe" : "iOwe",
          amount: paid,
          settled: false,
        });
      } else throw new BackendError("invalid_input", "accept: action must be settle, subtract or create");
    } else if (kind === "rhythm" && contactId && typeof payload.days === "number") {
      this.addressBook.updatePrivate(contactId, { stayInTouchDays: payload.days });
    } else if (typeof payload.entry === "object" && payload.entry !== null) {
      this.entries.create(payload.entry as ContactEntryInput);
    }
  }

  async prmCall(accountId: string, calls: NewsInvocation[]) {
    await wait(60);
    if (accountId !== DEMO_ACCOUNTS[0]!.id) throw new BackendError("not_found", "This mailbox keeps no channels.");
    return this.prm2.call(calls);
  }

  async prmUpload(accountId: string, base64: string) {
    await wait(100);
    if (accountId !== DEMO_ACCOUNTS[0]!.id) throw new BackendError("not_found", "This mailbox keeps no channels.");
    if (base64.length === 0) throw new BackendError("invalid_input", "That file is empty.");
    return "blob-chat-export";
  }

  // The demo's contacts carry the server's ids as they are.
  prmContactPrefix() {
    return "";
  }
  private prmChoices: PrmSettings = { activitiesCalendar: "auto", remindersCalendar: "auto" };

  async updateContactPrivate(id: string, patch: Parameters<Backend["updateContactPrivate"]>[1]) {
    await wait(80);
    this.addressBook.updatePrivate(id, patch);
  }

  async contactEntries(contactId: string) {
    await wait(80);
    return this.entries.of(contactId);
  }

  async createContactEntry(input: ContactEntryInput) {
    await wait(120);
    return this.entries.create(input);
  }

  async updateContactEntry(before: ContactEntry, input: ContactEntryInput) {
    await wait(120);
    this.entries.update(before, input);
  }

  async deleteContactEntry(id: string) {
    await wait(100);
    this.entries.delete(id);
  }

  /** Mail to or from the contact's addresses, newest first, without junk and trash. */
  async contactMails(contactId: string, position: number) {
    await wait(100);
    const contact = this.addressBook.contacts().find((c) => c.id === contactId);
    const addresses = new Set(contact?.emails.map((e) => e.address.toLowerCase()) ?? []);
    const skipped = new Set(this.folders.filter((f) => f.role === "junk" || f.role === "trash").map((f) => f.id));
    const mails = this.messages
      .filter((m) => !skipped.has(m.folderId))
      .filter((m) => [m.from, ...m.to, ...m.cc].some((a) => addresses.has(a.email.toLowerCase())))
      .sort((a, b) => b.date.localeCompare(a.date));
    const page = mails.slice(position, position + 50);
    return {
      mails: page.map((m) => ({
        id: m.id,
        localId: m.id,
        subject: m.subject,
        fromName: m.from.name || null,
        fromEmail: m.from.email,
        receivedAt: m.date,
        preview: m.snippet,
      })),
      next: position + 50 < mails.length ? position + 50 : null,
    };
  }

  async exportContactVcard() {
    // shortcut: the demo has no vCard to save, so it says the save was cancelled.
    return false;
  }

  async prmSettings() {
    await wait(60);
    return { ...this.prmChoices };
  }

  async setPrmSettings(_accountId: string, settings: PrmSettings) {
    await wait(80);
    this.prmChoices = { ...settings };
  }

  /** The demo's contacts all carry their pictures inside. */
  async contactPhoto(): Promise<string | null> {
    return null;
  }

  async companyLogo(email: string): Promise<Blob | null> {
    await wait(150);
    return companyLogoFrom(demoSenderPicture(email));
  }

  /** The private mailbox is the one on a UwUMail server (JMAP). */
  private readonly serverAccount = "acc-private";
  private masked = new DemoMasked(lang(), () => {});
  /** The demo's own profile picture, kept in memory; it starts without one. */
  private profile: ProfilePicture = { url: null, visibility: "server", sendFace: false, updated: null };
  /** The demo's link with UwUDocs, in memory; it starts linked, this device not logged in there. */
  private uwudocs: UwuDocsStatus = {
    connected: true,
    url: "https://docs.example.com",
    autoReceipts: true,
    lastError: null,
    lastSentAt: null,
  };
  private uwudocsDocs = new DemoUwudocs(lang());

  private docsOf(accountId: string) {
    this.serverOnly(accountId);
    if (!this.uwudocs.connected)
      throw new BackendError("not_supported", "Dieses Postfach ist nicht mit UwUDocs verbunden.");
    return this.uwudocsDocs;
  }

  private serverOnly(accountId: string) {
    if (accountId !== this.serverAccount || !this.accounts.some((account) => account.id === accountId)) {
      throw new BackendError("not_supported", "This needs a mailbox on a UwUMail server.");
    }
  }

  async serverAccountFeatures(): Promise<ServerAccountFeatures[]> {
    await wait(60);
    if (!this.accounts.some((account) => account.id === this.serverAccount)) return [];
    return [
      {
        accountId: this.serverAccount,
        masked: this.masked.options(),
        profile: { maxSize: 10 * 1024 * 1024, mayBePublic: true },
        backups: true,
        uwudocs: true,
      },
    ];
  }

  /** Two mails the demo's backups still have; the second one is back in the mailbox. */
  private backupMail(): BackupEmail[] {
    const snapshots = ["2026-11-03T01:30:00Z", "2026-11-04T01:30:00Z"];
    return [
      {
        id: "k17",
        subject: lang() === "de" ? "Deine eSIM ist bereit" : "Your eSIM is ready",
        from: [{ name: "Mobilfunk", email: "esim@example.com" }],
        to: [{ email: "mini@example.org" }],
        receivedAt: "2026-11-02T09:14:00Z",
        size: 48211,
        folder: "Inbox",
        snapshots,
        inMailbox: false,
      },
      {
        id: "k18",
        subject: lang() === "de" ? "Deine Rechnung" : "Your invoice",
        from: [{ name: "Shop", email: "billing@example.net" }],
        to: [{ email: "mini@example.org" }],
        receivedAt: "2026-10-28T16:02:00Z",
        size: 21000,
        folder: "Archive",
        snapshots: snapshots.slice(1),
        inMailbox: true,
      },
    ];
  }

  async searchBackups(accountId: string, filter: BackupFilter) {
    await wait(300);
    this.serverOnly(accountId);
    const text = filter.text?.trim().toLowerCase() ?? "";
    const list = this.backupMail().filter(
      (mail) =>
        (!text ||
          [mail.subject, ...[...mail.from, ...mail.to].flatMap((a) => [a.name ?? "", a.email])].some((field) =>
            field.toLowerCase().includes(text),
          )) &&
        (!filter.after || (mail.receivedAt ?? "") >= filter.after) &&
        (!filter.before || (mail.receivedAt ?? "") < filter.before),
    );
    return { list, indexing: { done: 2, total: 3 } };
  }

  async previewBackupMail(accountId: string, ids: string[]) {
    await wait(300);
    this.serverOnly(accountId);
    return this.backupMail()
      .filter((mail) => ids.includes(mail.id))
      .map((mail) => ({
        ...mail,
        textBody:
          lang() === "de"
            ? "Hallo,\n\nhier ist der QR-Code für deine eSIM."
            : "Hi,\n\nhere is the QR code for your eSIM.",
        attachments: [{ name: "esim.pdf", mediaType: "application/pdf", size: 31000 }],
      }));
  }

  async restoreBackupMail(accountId: string, ids: string[]) {
    await wait(400);
    this.serverOnly(accountId);
    const known = this.backupMail();
    const there = (id: string) => known.find((mail) => mail.id === id)?.inMailbox;
    return {
      restored: ids.filter((id) => there(id) === false),
      alreadyThere: ids.filter((id) => there(id) === true),
      notRestored: ids.filter((id) => there(id) === undefined).map((id) => ({ id, reason: "notFound" })),
    };
  }

  private shipmentList: Shipment[] = demoShipments(this.serverAccount);

  /** The UwUMail mailbox's receipts; one of them is the Pixel Parts mail's. */
  private receiptStore = new DemoReceipts(
    lang(),
    this.serverAccount,
    this.messages.find((m) => m.from.email === "orders@pixelparts.example")?.id ?? null,
    () => {
      this.emit({ type: "receipts:changed" });
      // The parcels list their receipts.
      this.emit({ type: "shipments:changed" });
    },
  );

  /** Like the server: receipts only while the mailbox's parcels are on (they stay when off). */
  private receiptsOn = () =>
    this.accounts.some((account) => account.id === this.serverAccount) && this.shipmentsOn(this.serverAccount);

  private receiptsOf(accountId: string) {
    this.serverOnly(accountId);
    if (!this.receiptsOn()) throw new BackendError("not_supported", "Receipts are off.");
    return this.receiptStore;
  }

  async receiptAccounts() {
    await wait(40);
    if (!this.receiptsOn()) return [];
    return [
      {
        accountId: this.serverAccount,
        graceDays: DEMO_GRACE_DAYS,
        retentionYears: 10,
        exportFormats: ["csv" as const, "zip" as const],
      },
    ];
  }

  async receipts(filter: ReceiptFilter, accountId?: string) {
    await wait(120);
    if (!this.receiptsOn() || (accountId && accountId !== this.serverAccount)) return { receipts: [], complete: true };
    return { receipts: this.receiptStore.list(filter), complete: true };
  }

  async updateReceipt(accountId: string, id: string, patch: ReceiptPatch) {
    await wait(100);
    this.receiptsOf(accountId).update(id, patch);
  }

  async deleteReceipt(accountId: string, id: string) {
    await wait(150);
    return this.receiptsOf(accountId).destroy(id);
  }

  async saveReceiptDocument(accountId: string, document: ReceiptDocument) {
    await wait(60);
    downloadLink(this.receiptsOf(accountId).documentUrl(document), document.name);
    return true;
  }

  async receiptDocument(accountId: string, document: ReceiptDocument) {
    const url = this.receiptsOf(accountId).documentUrl(document);
    return { url, filename: document.name, mimeType: document.type, size: document.size, dangerous: false };
  }

  async exportReceipts(accountId: string, input: ReceiptExportInput) {
    await wait(500);
    const file = this.receiptsOf(accountId).export(input);
    downloadLink(file.url, file.name);
    return true;
  }

  /** The demo's UwUMail server has News; its newsletter item is one of the demo's own newsletters. */
  private news = (() => {
    const letter =
      this.messages.find((m) => m.unsubscribe && m.accountId === this.serverAccount) ??
      this.messages.find((m) => m.unsubscribe);
    return new DemoNews(
      this.serverAccount,
      letter
        ? {
            id: letter.id,
            subject: letter.subject,
            from: letter.from.email,
            snippet: letter.snippet,
            date: letter.date,
          }
        : null,
    );
  })();

  private demoNews(accountId: string) {
    if (accountId !== this.news.accountId) throw new BackendError("not_found", "This mailbox has no News.");
    return this.news;
  }

  private spam = new DemoSpam();

  /** The demo's UwUMail server keeps Space for its own mailbox. */
  private space = new DemoSpace(this.serverAccount, new Date(), {
    on: () => this.userSettings.get(this.serverAccount)?.values["space.ai"] !== false,
    changed: () => this.emit({ type: "space:changed" }),
    delay: 1200,
  });

  async spaceAccounts() {
    await wait(30);
    return this.accounts.some((a) => a.id === this.space.accountId) ? [{ accountId: this.space.accountId }] : [];
  }

  async spaceCall(accountId: string, calls: NewsInvocation[]) {
    await wait(60);
    if (accountId !== this.space.accountId) throw new BackendError("not_found", "This mailbox has no Space.");
    if (calls.some(([name]) => !/^(SpaceNote|Journal|SpaceTask|Space)\/[a-zA-Z]+$/.test(name)))
      throw new BackendError("invalid_input", "Only Space methods.");
    const responses = this.space.call(calls);
    if (
      calls.some(
        ([name]) =>
          name.endsWith("/set") ||
          /^(Space\/(capture|review)|SpaceNote\/(process|undo)|SpaceTask\/moveToTomorrow)$/.test(name),
      )
    )
      this.emit({ type: "space:changed" });
    return responses;
  }

  async spaceUpload(accountId: string, base64: string, mimeType: string) {
    await wait(120);
    if (accountId !== this.space.accountId) throw new BackendError("not_found", "This mailbox has no Space.");
    return this.space.upload(`data:${mimeType};base64,${base64}`);
  }

  async spacePhoto(accountId: string, blobId: string) {
    await wait(40);
    if (accountId !== this.space.accountId) throw new BackendError("not_found", "This mailbox has no Space.");
    const photo = this.space.photo(blobId);
    if (!photo) throw new BackendError("not_found", "The photo isn't there.");
    return photo;
  }

  async spaceEmailId(accountId: string, messageId: string) {
    // The demo's mail ids are the server's.
    return accountId === this.space.accountId ? messageId : null;
  }

  async setCaptureShortcut() {}

  async spamAccounts() {
    await wait(30);
    return this.accounts.some((a) => a.id === this.serverAccount)
      ? [{ accountId: this.serverAccount, admin: true, portalUrl: "https://mail.example.com" }]
      : [];
  }

  async spamCall(accountId: string, calls: NewsInvocation[]) {
    await wait(60);
    if (accountId !== this.serverAccount) throw new BackendError("not_found", "This mailbox has no spam filter.");
    return this.spam.call(calls);
  }

  async newsAccounts() {
    await wait(30);
    return this.accounts.some((a) => a.id === this.news.accountId) ? [{ accountId: this.news.accountId }] : [];
  }

  async newsCall(accountId: string, calls: NewsInvocation[]) {
    await wait(60);
    const news = this.demoNews(accountId);
    if (calls.some(([name]) => !/^(NewsSource|NewsCollection|NewsItem)\//.test(name)))
      throw new BackendError("invalid_input", "Only News methods.");
    const responses = news.call(calls, (emailId) => {
      const message = this.messages.find((m) => m.id === emailId);
      return message ? { from: message.from.email, listId: null } : null;
    });
    if (calls.some(([name]) => /\/(set|markAllRead)$/.test(name))) this.emit({ type: "news:changed" });
    return responses;
  }

  async newsImage(accountId: string, url: string) {
    await wait(20);
    this.demoNews(accountId);
    if (!url.startsWith("/jmap/image/")) throw new BackendError("invalid_input", "Not a News picture.");
    return demoNewsPicture(url);
  }

  async newsOpmlImport(accountId: string) {
    await wait(200);
    const result = this.demoNews(accountId).importOpml();
    this.emit({ type: "news:changed" });
    return result;
  }

  async newsOpmlExport(accountId: string) {
    await wait(100);
    this.demoNews(accountId);
    return true;
  }

  async newsRetention(accountId: string) {
    await wait(30);
    return this.demoNews(accountId).retention;
  }

  async setNewsRetention(accountId: string, days: number) {
    await wait(60);
    this.demoNews(accountId).retention = days;
  }

  async newsEmail(_accountId: string, emailId: string) {
    await wait(30);
    const message = this.messages.find((m) => m.id === emailId);
    return message ? { threadId: message.threadId, messageId: message.id } : null;
  }

  private shipmentsOn = (accountId: string) => this.userSettings.get(accountId)?.values.shipments !== "off";

  async shipmentAccounts(): Promise<ShipmentAccount[]> {
    await wait(40);
    return this.accounts.map((account) => ({
      accountId: account.id,
      on: this.shipmentsOn(account.id),
      // Only the demo's UwUMail server lets the user switch them.
      switchable: account.id === this.serverAccount,
      recognize: account.id === this.serverAccount,
    }));
  }

  /** Per mailbox: whether its reports go to the overview; missing means not asked yet. */
  private reportsSeparate = new Map<string, boolean>();

  private hiddenReport = (message: Message) =>
    this.reportsSeparate.get(message.accountId) === true && isReportMail(message);

  async reportAccounts(): Promise<ReportAccount[]> {
    await wait(40);
    const since = Date.now() - 30 * 86_400_000;
    return this.accounts.map((account) => {
      const inbox = `${account.id}:inbox`;
      const recent = this.messages.filter(
        (m) => m.accountId === account.id && Date.parse(m.date) >= since && isReportMail(m),
      );
      const inInbox = this.messages.filter((m) => m.folderId === inbox && Date.parse(m.date) >= since).length;
      return {
        accountId: account.id,
        separate: this.reportsSeparate.get(account.id) ?? null,
        recent: recent.length,
        share: inInbox > 0 ? recent.filter((m) => m.folderId === inbox).length / inInbox : 0,
        inboxFolderId: this.folders.some((f) => f.id === inbox) ? inbox : null,
      };
    });
  }

  async showReportDigest() {
    // No system notifications in the demo.
    return true;
  }

  async setReportsSeparate(accountId: string, separate: boolean) {
    await wait(40);
    this.reportsSeparate.set(accountId, separate);
    this.emit({ type: "mail:changed", accountId });
  }

  async reportOverview(days: number): Promise<ReportOverview> {
    await wait(120);
    const clamped = Math.min(400, Math.max(1, Math.round(days)));
    const since = Date.now() - clamped * 86_400_000;
    const mails = this.messages.filter(
      (m) => this.reportsSeparate.get(m.accountId) === true && isReportMail(m) && Date.parse(m.date) >= since,
    );
    return demoReportOverview(clamped, mails);
  }

  /** One group to start with, for the system mail in the studio's inbox (see demo-data). */
  private senderGroupList: SenderGroup[] = [
    {
      id: "grp-systems",
      name: lang() === "de" ? "Systeme" : "Systems",
      icon: "server",
      rules: ["@storage.example", "alerts@monitoring.example"],
      unread: 0,
    },
  ];

  /** Grouped senders' inbox mail: it is in the group's view instead. */
  private hiddenInInbox = (message: Message) =>
    this.roleOf(message) === "inbox" && groupOf(this.senderGroupList, message.from.email) !== null;

  private groupsChanged() {
    for (const account of this.accounts) this.emit({ type: "mail:changed", accountId: account.id });
  }

  async senderGroups(): Promise<SenderGroup[]> {
    await wait(40);
    return this.senderGroupList.map((group) => ({
      ...group,
      rules: [...group.rules].sort(),
      unread: this.messages.filter(
        (m) =>
          !m.flags.seen &&
          this.inView(m, { view: { kind: "group", groupId: group.id }, filter: "all", conversations: false, limit: 0 }),
      ).length,
    }));
  }

  async saveSenderGroup(group: SenderGroup): Promise<SenderGroup> {
    await wait(60);
    const name = group.name.trim();
    if (!name || [...name].length > 60)
      throw new BackendError("invalid_input", "A group's name has 1 to 60 characters.");
    const rules = [...new Set(group.rules.map((rule) => rule.trim().toLowerCase()))];
    const id = group.id || `grp-${this.nextId++}`;
    if (group.id && !this.senderGroupList.some((each) => each.id === id)) {
      throw new BackendError("not_found", "The group is gone.");
    }
    for (const other of this.senderGroupList) other.rules = other.rules.filter((rule) => !rules.includes(rule));
    const saved = { id, name, icon: group.icon, rules, unread: 0 };
    const index = this.senderGroupList.findIndex((each) => each.id === id);
    if (index >= 0) this.senderGroupList[index] = saved;
    else this.senderGroupList.push(saved);
    this.groupsChanged();
    return (await this.senderGroups()).find((each) => each.id === id)!;
  }

  async deleteSenderGroup(id: string) {
    this.senderGroupList = this.senderGroupList.filter((group) => group.id !== id);
    this.groupsChanged();
  }

  async addGroupRule(groupId: string, rule: string) {
    const group = this.senderGroupList.find((each) => each.id === groupId);
    if (!group) throw new BackendError("not_found", "The group is gone.");
    const clean = rule.trim().toLowerCase();
    for (const other of this.senderGroupList) other.rules = other.rules.filter((each) => each !== clean);
    group.rules.push(clean);
    this.groupsChanged();
  }

  async removeGroupRule(groupId: string, rule: string) {
    const group = this.senderGroupList.find((each) => each.id === groupId);
    if (group) group.rules = group.rules.filter((each) => each !== rule.trim().toLowerCase());
    this.groupsChanged();
  }

  async shipments(hidden = false) {
    await wait(60);
    return this.shipmentList
      .filter((shipment) => shipment.hidden === hidden)
      .map((shipment) =>
        shipment.accountId === this.serverAccount && this.receiptsOn()
          ? { ...shipment, receipts: this.receiptStore.forShipment(shipment.id) }
          : shipment,
      )
      .sort((a, b) => Date.parse(b.updated) - Date.parse(a.updated));
  }

  async createShipment({ accountId, carrier, number, title, messageId }: ShipmentInput) {
    await wait(60);
    const now = new Date().toISOString();
    const id = `demo-${Date.now()}`;
    this.shipmentList.push({
      accountId,
      id,
      carrier,
      number: number.trim(),
      trackingUrl: null,
      title: title?.trim() || null,
      merchant: null,
      orderRef: null,
      status: "inTransit",
      statusAt: now,
      expected: null,
      deliveredAt: null,
      pickup: null,
      hidden: false,
      emailIds: messageId ? [messageId] : [],
      events: [],
      created: now,
      updated: now,
    });
    this.emit({ type: "shipments:changed" });
    return id;
  }

  private learnedSenders: IgnoredSender[] = [];
  /** Per mail the parcel recognizing it made, to take it back. */
  private recognized = new Map<string, string | null>();

  async recognizeShipment(accountId: string, messageId: string, learnSender: boolean): Promise<ShipmentRecognition> {
    await wait(120);
    this.serverOnly(accountId);
    const message = this.messages.find((m) => m.id === messageId);
    if (!message) throw new BackendError("not_found", "There is no such mail.");
    const sender = message.from.email;
    const learnedSender = learnSender ? sender : null;
    if (learnSender && !this.learnedSenders.some((s) => s.sender === sender))
      this.learnedSenders.push({ id: `demo-learned-${Date.now()}`, sender });
    // The demo's "carrier": a long run of digits in the mail.
    const number = /\b\d{12,20}\b/.exec(`${message.subject} ${message.bodyText ?? ""}`)?.[0];
    const shipmentId = number
      ? await this.createShipment({ accountId, carrier: "dhl", number, title: message.from.name, messageId })
      : null;
    this.recognized.set(messageId, shipmentId);
    const shipment = this.shipmentList.find((s) => s.id === shipmentId) ?? null;
    const suggestion = shipment ? null : { carrier: null, merchant: message.from.name || null };
    return { shipment, created: shipment !== null, suggestion, learnedSender };
  }

  async undoRecognizeShipment(accountId: string, messageId: string, forgetSender: boolean) {
    await wait(60);
    this.serverOnly(accountId);
    const shipmentId = this.recognized.get(messageId);
    this.recognized.delete(messageId);
    if (shipmentId) this.shipmentList = this.shipmentList.filter((s) => s.id !== shipmentId);
    const sender = this.messages.find((m) => m.id === messageId)?.from.email;
    if (forgetSender) this.learnedSenders = this.learnedSenders.filter((s) => s.sender !== sender);
    this.emit({ type: "shipments:changed" });
  }

  async shipmentLearned(accountId: string, remove: string[] = []) {
    await wait(60);
    this.serverOnly(accountId);
    this.learnedSenders = this.learnedSenders.filter((s) => !remove.includes(s.id));
    return [...this.learnedSenders];
  }

  private demoShipment(accountId: string, id: string) {
    const shipment = this.shipmentList.find((s) => s.accountId === accountId && s.id === id);
    if (!shipment) throw new BackendError("not_found", "There is no such parcel.");
    return shipment;
  }

  async updateShipment(accountId: string, id: string, patch: ShipmentPatch) {
    await wait(60);
    const shipment = this.demoShipment(accountId, id);
    if (patch.title !== undefined) shipment.title = patch.title?.trim() || null;
    if (patch.hidden !== undefined) shipment.hidden = patch.hidden;
    shipment.updated = new Date().toISOString();
    this.emit({ type: "shipments:changed" });
  }

  async markShipment(accountId: string, id: string, at: string, status: ShipmentStatus, undo: boolean) {
    await wait(60);
    const shipment = this.demoShipment(accountId, id);
    const same = (e: ShipmentEvent) => e.source === "client" && e.at === at && e.status === status;
    if (undo) shipment.events = shipment.events.filter((e) => !same(e));
    else if (!shipment.events.some(same))
      shipment.events.push({ at, status, text: "", location: null, source: "client", emailId: null, clientName: null });
    // The status from the events, by the server's rules.
    const [first, ...rest] = shipment.events;
    if (first) {
      const status = first.status || shipment.status;
      Object.assign(shipment, { status, statusAt: first.at, deliveredAt: status === "delivered" ? first.at : null });
      for (const e of rest) {
        if (e.status && Date.parse(e.at) >= Date.parse(shipment.statusAt ?? "") && movesTo(shipment.status, e.status)) {
          Object.assign(shipment, { status: e.status, statusAt: e.at });
          if (e.status === "delivered") shipment.deliveredAt = e.at;
        }
      }
    }
    shipment.updated = new Date().toISOString();
    this.emit({ type: "shipments:changed" });
  }

  async refreshShipment(accountId: string, id: string): Promise<ShipmentRefusal | null> {
    await wait(300);
    const shipment = this.demoShipment(accountId, id);
    if (!shipment.refreshable) return "notSupported";
    if (shipment.lookedUpAt && Date.now() - Date.parse(shipment.lookedUpAt) < 5 * 60_000) return "tooSoon";
    shipment.lookedUpAt = new Date().toISOString();
    shipment.lookupError = null;
    this.emit({ type: "shipments:changed" });
    return null;
  }

  /** Merged parcels as they were, to take them back out. */
  private mergedAway = new Map<string, Shipment>();
  private ignoredSenders: IgnoredSender[] = [{ id: "demo-ignored", sender: "newsletter@shop.example" }];

  async mergeShipment(accountId: string, id: string, other: string, undo: boolean) {
    await wait(60);
    const shipment = this.demoShipment(accountId, id);
    if (!shipment.merged || other === id) throw new BackendError("invalid_input", "That can't be merged.");
    if (undo) {
      const back = this.mergedAway.get(other);
      if (!back) throw new BackendError("invalid_input", "That isn't merged in here.");
      this.mergedAway.delete(other);
      shipment.merged = shipment.merged.filter((m) => m.id !== other);
      this.shipmentList.push(back);
    } else {
      const taken = this.demoShipment(accountId, other);
      if (!taken.merged) throw new BackendError("invalid_input", "That can't be merged.");
      this.mergedAway.set(other, taken);
      this.shipmentList = this.shipmentList.filter((s) => s !== taken);
      const { carrier, number, trackingUrl, merchant, orderRef } = taken;
      shipment.merged.push({ id: other, carrier, number, trackingUrl, merchant, orderRef });
    }
    shipment.updated = new Date().toISOString();
    this.emit({ type: "shipments:changed" });
  }

  async deleteShipment(accountId: string, id: string, ignoreSenders = false) {
    await wait(60);
    const shipment = this.demoShipment(accountId, id);
    this.shipmentList = this.shipmentList.filter((s) => !(s.accountId === accountId && s.id === id));
    if (ignoreSenders && shipment.merged)
      this.ignoredSenders.push({ id: `demo-ignored-${Date.now()}`, sender: "versand@shop.example" });
    this.emit({ type: "shipments:changed" });
  }

  async shipmentIgnored(accountId: string, remove: string[] = []) {
    await wait(60);
    this.serverOnly(accountId);
    this.ignoredSenders = this.ignoredSenders.filter((s) => !remove.includes(s.id));
    return [...this.ignoredSenders];
  }

  async maskedAddresses(accountId: string) {
    await wait(120);
    this.serverOnly(accountId);
    return this.masked.addresses();
  }

  async createMaskedAddress(accountId: string, input: MaskedAddressInput) {
    await wait(200);
    this.serverOnly(accountId);
    return this.masked.create(input);
  }

  async updateMaskedAddress(accountId: string, id: string, patch: MaskedAddressPatch) {
    await wait(120);
    this.serverOnly(accountId);
    this.masked.update(id, patch);
  }

  async profilePicture(accountId: string): Promise<ProfilePicture> {
    await wait(100);
    this.serverOnly(accountId);
    return { ...this.profile };
  }

  async setProfilePicture(accountId: string, picture: Blob | null): Promise<ProfilePicture> {
    await wait(300);
    this.serverOnly(accountId);
    const url = picture ? await blobToDataUrl(picture) : null;
    this.profile = { ...this.profile, url, updated: new Date().toISOString() };
    return { ...this.profile };
  }

  async updateProfilePicture(accountId: string, patch: ProfilePicturePatch): Promise<void> {
    await wait(120);
    this.serverOnly(accountId);
    this.profile = { ...this.profile, ...patch };
  }

  async uwudocsStatus(accountId: string): Promise<UwuDocsStatus> {
    await wait(80);
    this.serverOnly(accountId);
    return { ...this.uwudocs };
  }

  async setUwudocs(accountId: string, patch: UwuDocsPatch): Promise<UwuDocsStatus> {
    await wait(200);
    this.serverOnly(accountId);
    if (patch.disconnect) {
      this.uwudocs = { connected: false, url: null, autoReceipts: false, lastError: null, lastSentAt: null };
    } else {
      if (patch.code !== undefined) {
        if (!patch.code.trim().startsWith("uwudocs1:")) {
          throw new BackendError("invalid_input", "Das ist kein Kopplungscode von UwUDocs.");
        }
        this.uwudocs = { ...this.uwudocs, connected: true, url: "https://docs.example.com" };
      }
      if (patch.url) this.uwudocs.url = patch.url;
      if (patch.autoReceipts !== undefined) this.uwudocs.autoReceipts = patch.autoReceipts;
    }
    return { ...this.uwudocs };
  }

  async sendToUwudocs(
    messageId: string,
    attachmentId?: string,
    options: { blobId?: string; again?: boolean } = {},
  ): Promise<void> {
    await wait(400);
    const message = this.messages.find((m) => m.id === messageId);
    if (!message) throw new BackendError("not_found", "This message no longer exists.");
    this.serverOnly(message.accountId);
    if (!this.uwudocs.connected)
      throw new BackendError("invalid_input", "Dieses Postfach ist nicht mit UwUDocs verbunden.");
    this.uwudocsDocs.send(
      { emailId: messageId, blobId: options.blobId ?? attachmentId ?? null },
      options.again ?? false,
    );
    this.uwudocs.lastSentAt = new Date().toISOString();
  }

  async uwudocsLibraries() {
    await wait(150);
    if (!this.accounts.some((a) => a.id === this.serverAccount) || !this.uwudocs.connected) return [];
    return [this.uwudocsDocs.library(this.serverAccount, this.uwudocs.url ?? "")];
  }

  async uwudocsLogin(accountId: string, name: string, password: string) {
    await wait(300);
    this.docsOf(accountId).login(name, password);
  }

  async uwudocsLogout(accountId: string) {
    await wait(100);
    this.docsOf(accountId).logout();
  }

  async uwudocsDocument(accountId: string, document: UwuDocsDocument) {
    const url = this.docsOf(accountId).fileUrl(document.id);
    return { url, filename: document.filename, mimeType: "application/pdf", size: 48211, dangerous: false };
  }

  async saveUwudocsDocument(accountId: string, document: UwuDocsDocument) {
    await wait(60);
    downloadLink(this.docsOf(accountId).fileUrl(document.id), document.filename);
    return true;
  }

  async deleteUwudocsDocument(accountId: string, id: string) {
    await wait(150);
    this.docsOf(accountId).delete(id);
  }

  async setUwudocsArea(accountId: string, id: string, areas: string[] | null) {
    await wait(100);
    this.docsOf(accountId).setArea(id, areas);
  }

  async createFolder(input: { accountId?: string; name: string; parentId: string | null }) {
    await wait(150);
    const parent = input.parentId ? this.folders.find((f) => f.id === input.parentId) : undefined;
    if (input.parentId && !parent) throw new BackendError("not_found", "The parent folder no longer exists.");
    const accountId =
      parent?.accountId ?? input.accountId ?? (this.accounts.length === 1 ? this.accounts[0]!.id : null);
    if (!accountId || !this.accounts.some((a) => a.id === accountId)) {
      throw new BackendError("invalid_input", "Pick the mailbox for the new folder.");
    }
    if (parent && input.accountId && parent.accountId !== input.accountId) {
      throw new BackendError("invalid_input", "The parent folder belongs to another mailbox.");
    }
    const name = this.cleanFolderName(input.name, accountId, parent?.id ?? null);
    const id = `${accountId}:f${this.nextId++}`;
    this.folders.push({
      id,
      accountId,
      name,
      path: parent ? `${parent.path}/${name}` : name,
      role: null,
      parentId: parent?.id ?? null,
      selectable: true,
      unread: 0,
      total: 0,
    });
    this.emit({ type: "mail:changed", accountId });
    return id;
  }

  async renameFolder(folderId: string, name: string) {
    await wait(120);
    const folder = this.ownFolder(folderId, "System folders like the inbox or the trash keep their names.");
    const clean = this.cleanFolderName(name, folder.accountId, folder.parentId, folder.id);
    const oldPath = folder.path;
    folder.name = clean;
    folder.path = [...oldPath.split("/").slice(0, -1), clean].join("/");
    for (const inside of this.folders) {
      if (inside.accountId === folder.accountId && inside.path.startsWith(`${oldPath}/`)) {
        inside.path = folder.path + inside.path.slice(oldPath.length);
      }
    }
    this.emit({ type: "mail:changed", accountId: folder.accountId });
  }

  async deleteFolder(folderId: string) {
    await wait(150);
    const folder = this.ownFolder(folderId, "System folders like the inbox or the trash can't be deleted.");
    if (this.folders.some((f) => f.parentId === folderId)) {
      throw new BackendError("invalid_input", "This folder still has folders inside. Move or delete those first.");
    }
    const trash = `${folder.accountId}:trash`;
    for (const message of this.messages) if (message.folderId === folderId) message.folderId = trash;
    this.folders = this.folders.filter((f) => f.id !== folderId);
    this.emit({ type: "mail:changed", accountId: folder.accountId });
  }

  async emptyFolder(folderId: string) {
    await wait(200);
    const folder = this.folders.find((f) => f.id === folderId);
    if (!folder) throw new BackendError("not_found", "This folder no longer exists.");
    if (folder.role !== "trash" && folder.role !== "junk") {
      throw new BackendError("invalid_input", "Only the trash and the junk folder can be emptied.");
    }
    const before = this.messages.length;
    this.messages = this.messages.filter((m) => m.folderId !== folderId);
    this.emit({ type: "mail:changed", accountId: folder.accountId });
    return before - this.messages.length;
  }

  /** A folder people made themselves; system folders stay as they are. */
  private ownFolder(folderId: string, systemFolder: string) {
    const folder = this.folders.find((f) => f.id === folderId);
    if (!folder) throw new BackendError("not_found", "This folder no longer exists.");
    if (folder.role) throw new BackendError("invalid_input", systemFolder);
    return folder;
  }

  /** Like the engine: trimmed, not empty, not too long, no "/" or control characters, not taken next to it. */
  private cleanFolderName(name: string, accountId: string, parentId: string | null, except?: string) {
    const clean = name.trim();
    if (!clean) throw new BackendError("invalid_input", "Enter a name for the folder.");
    if ([...clean].length > 200)
      throw new BackendError("invalid_input", "Folder names can have at most 200 characters.");
    if (new TextEncoder().encode(clean).length > 255)
      throw new BackendError("invalid_input", "That folder name is too long.");
    // eslint-disable-next-line no-control-regex
    if (/[\u0000-\u001f\u007f-\u009f\u2028\u2029]/.test(clean)) {
      throw new BackendError("invalid_input", "Folder names can't contain line breaks or control characters.");
    }
    if (clean.includes("/")) throw new BackendError("invalid_input", 'Folder names can\'t contain "/".');
    const taken = this.folders.some(
      (f) =>
        f.accountId === accountId &&
        f.parentId === parentId &&
        f.id !== except &&
        f.name.toLowerCase() === clean.toLowerCase(),
    );
    if (taken) throw new BackendError("invalid_input", `There's already a folder called "${clean}" here.`);
    return clean;
  }

  async listThreads(query: ThreadQuery): Promise<ThreadPage> {
    await wait(120);
    const matching = this.messages.filter(
      (m) => this.inView(m, query) && this.matchesFilter(m, query) && (query.showReports || !this.hiddenReport(m)),
    );
    const { view } = query;
    const trash = view.kind === "folder" && this.folders.find((f) => f.id === view.folderId)?.role === "trash";
    const groups = new Map<string, Message[]>();
    for (const message of matching) {
      const key = query.conversations ? `${trash ? TRASHED_THREAD : ""}${message.threadId}` : `m:${message.id}`;
      const list = groups.get(key) ?? [];
      list.push(message);
      groups.set(key, list);
    }
    const threads = [...groups.entries()]
      .map(([id, list]) =>
        this.summarize(id, query.conversations ? this.threadMessages(list[0]!.threadId, trash) : list),
      )
      .sort((a, b) => b.lastDate.localeCompare(a.lastDate));
    const offset = query.cursor ? Number(query.cursor) : 0;
    const page = threads.slice(offset, offset + query.limit);
    const next = offset + query.limit;
    return { threads: page, nextCursor: next < threads.length ? String(next) : undefined };
  }

  async getThread(threadId: string, conversations: boolean): Promise<ThreadDetail> {
    await wait(90);
    const list = threadId.startsWith("m:")
      ? this.messages.filter((m) => m.id === threadId.slice(2))
      : threadId.startsWith(TRASHED_THREAD)
        ? this.threadMessages(threadId.slice(TRASHED_THREAD.length), true)
        : this.threadMessages(threadId, false);
    if (list.length === 0) throw new BackendError("not_found", "Thread not found");
    const messages = conversations || threadId.startsWith("m:") ? list : list.slice(-1);
    return { thread: this.summarize(threadId, list), messages: structuredClone(messages) };
  }

  async setFlags(messageIds: string[], change: FlagChange) {
    for (const message of this.messages) {
      if (!messageIds.includes(message.id)) continue;
      if (change.seen !== undefined) message.flags.seen = change.seen;
      if (change.flagged !== undefined) message.flags.flagged = change.flagged;
    }
    this.emitChanged(messageIds);
  }

  async markAllRead(scope: MarkReadScope): Promise<string[]> {
    const writable = (accountId: string) => !this.accounts.find((account) => account.id === accountId)?.readOnly;
    const marked = this.messages.filter((message) => {
      if (message.flags.seen || !writable(message.accountId)) return false;
      if (scope.kind === "account") {
        const role = this.roleOf(message);
        return (
          message.accountId === scope.accountId && role !== "trash" && role !== "junk" && !this.hiddenInInbox(message)
        );
      }
      return this.inView(message, {
        view: scope.view,
        filter: "all",
        conversations: false,
        limit: 0,
        accountIds: scope.accountIds,
        includeFolderIds: scope.includeFolderIds,
      });
    });
    const ids = marked.map((message) => message.id);
    await this.setFlags(ids, { seen: true });
    return ids;
  }

  async archive(messageIds: string[]) {
    return this.moveToRole(messageIds, "archive");
  }

  async trash(messageIds: string[]) {
    return this.moveToRole(messageIds, "trash");
  }

  async deleteForever(messageIds: string[]) {
    await wait(120);
    const doomed = new Set(
      this.messages.filter((m) => messageIds.includes(m.id) && this.roleOf(m) === "trash").map((m) => m.id),
    );
    this.emitChanged([...doomed]);
    this.messages = this.messages.filter((m) => !doomed.has(m.id));
    return doomed.size;
  }

  async moveMessages(messageIds: string[], folderId: string) {
    await wait(120);
    const folder = this.folders.find((f) => f.id === folderId);
    if (!folder) throw new BackendError("not_found", "This folder no longer exists.");
    const moved: MovedMessage[] = [];
    for (const message of this.messages) {
      if (!messageIds.includes(message.id) || message.folderId === folderId) continue;
      if (message.accountId !== folder.accountId) {
        throw new BackendError("invalid_input", "Mail can only move to folders of its own mailbox.");
      }
      moved.push({ id: message.id, fromFolderId: message.folderId });
      message.folderId = folderId;
    }
    this.emitChanged(messageIds);
    return moved;
  }

  /** Like the engine: a "Snoozed" folder per mailbox, mail found again by its Message-ID. */
  async snoozeMessages(messageIds: string[]) {
    await wait(120);
    const snoozed: SnoozedMessage[] = [];
    for (const message of this.messages) {
      if (!messageIds.includes(message.id)) continue;
      const folder = this.snoozedFolder(message.accountId, true)!;
      snoozed.push({
        id: message.id,
        accountId: message.accountId,
        headerId: demoHeaderId(message),
        folderId: message.folderId === folder.id ? null : message.folderId,
      });
      message.folderId = folder.id;
    }
    this.emitChanged(messageIds);
    return snoozed;
  }

  async unsnooze(accountId: string, headerId: string, folderId: string | null): Promise<UnsnoozeOutcome> {
    await wait(60);
    const folder = this.snoozedFolder(accountId, false);
    const found = this.messages.filter((m) => m.folderId === folder?.id && demoHeaderId(m) === headerId);
    if (found.length === 0) return "gone";
    const target =
      this.folders.find((f) => f.id === folderId && f.accountId === accountId && f.selectable) ??
      this.folders.find((f) => f.accountId === accountId && f.role === "inbox");
    if (!target) return "waiting";
    for (const message of found) {
      message.flags.seen = false;
      message.folderId = target.id;
    }
    this.emitChanged(found.map((m) => m.id));
    return "moved";
  }

  async folderHeaderIds(folderId: string): Promise<[string, string][]> {
    return this.messages
      .filter((m) => m.folderId === folderId)
      .flatMap((m): [string, string][] => [
        [m.threadId, demoHeaderId(m)],
        [`m:${m.id}`, demoHeaderId(m)],
      ]);
  }

  private snoozedFolder(accountId: string, create: boolean): Folder | undefined {
    const found = this.folders.find(
      (f) => f.accountId === accountId && f.role === null && f.name.toLowerCase() === "snoozed",
    );
    if (found || !create) return found;
    const folder: Folder = {
      id: `${accountId}:snoozed`,
      accountId,
      name: "Snoozed",
      path: "Snoozed",
      role: null,
      parentId: null,
      selectable: true,
      unread: 0,
      total: 0,
    };
    this.folders.push(folder);
    this.emit({ type: "mail:changed", accountId });
    return folder;
  }

  async markSpam(messageIds: string[], spam: boolean) {
    return this.moveToRole(messageIds, spam ? "junk" : "inbox");
  }

  async unsubscribe(messageId: string, options: { oneClick?: boolean } = {}): Promise<UnsubscribeOutcome> {
    await wait(700);
    const message = this.messages.find((m) => m.id === messageId);
    const ways = message?.unsubscribe;
    if (!message || !ways) throw new BackendError("invalid_input", "This mail has no way to unsubscribe.");
    // Like the engine: the one click where offered, and a refusal said as such, nothing else done.
    if (options.oneClick !== false && ways.oneClick && ways.url?.startsWith("https://")) {
      if (message.from.email.endsWith("@kaffeekuchen.example")) {
        return {
          kind: "oneClickFailed",
          reason: "kaffeekuchen.example answered 503.",
          fallback: unsubscribeFallback(ways),
        };
      }
    } else if (!(ways.mailto && unsubscribeMail(ways.mailto))) {
      if (ways.url) return { kind: "openPage", url: ways.url };
      throw new BackendError("invalid_input", "This mail has no way to unsubscribe that works.");
    }
    for (const other of this.messages) {
      if (other.from.email === message.from.email) delete other.unsubscribe;
    }
    return { kind: "done" };
  }

  async inboxMessagesFrom(email: string) {
    await wait(60);
    return this.messages
      .filter((m) => m.from.email.toLowerCase() === email.toLowerCase() && this.roleOf(m) === "inbox")
      .map((m) => m.id);
  }

  async blockedSenders() {
    await wait(40);
    return [...this.blocked];
  }

  async blockSender(entry: string, accountId?: string) {
    await wait(80);
    const normalized = entry.trim().toLowerCase();
    if (!/^(@[^@\s]+\.[^@\s]+|[^@\s]+@[^@\s]+\.[^@\s]+)$/.test(normalized)) {
      throw new BackendError("invalid_input", `"${entry}" isn't an address or @domain.`);
    }
    // The demo's JMAP mailbox plays a UwUMail server that keeps the list itself.
    const onServer = this.accounts.find((account) => account.id === accountId)?.protocol === "jmap";
    const existing = this.blocked.find(
      (sender) => sender.entry === normalized && sender.accountId === (onServer ? accountId : null),
    );
    if (existing) return existing;
    const sender: BlockedSender = {
      entry: normalized,
      accountId: onServer ? accountId! : null,
      serverId: onServer ? `l${this.nextId++}` : null,
    };
    this.blocked.push(sender);
    return sender;
  }

  async unblockSender(sender: BlockedSender) {
    await wait(60);
    this.blocked = this.blocked.filter(
      (other) => !(other.entry === sender.entry && other.accountId === sender.accountId),
    );
  }

  async queueSend(message: OutgoingMessage, delaySeconds: number): Promise<QueuedSend> {
    if (message.to.length + message.cc.length + message.bcc.length === 0) {
      throw new BackendError("invalid_input", "No recipients");
    }
    const id = `send-${this.nextId++}`;
    const timer = setTimeout(() => {
      this.queued.delete(id);
      void this.send(message).then(
        () => this.emit({ type: "send:done", sendId: id, accountId: message.accountId }),
        (reason: unknown) =>
          this.emit({
            type: "send:failed",
            sendId: id,
            accountId: message.accountId,
            reason: reason instanceof Error ? reason.message : String(reason),
            message,
          }),
      );
    }, delaySeconds * 1000);
    this.queued.set(id, { timer, message });
    return { id, sendAt: new Date(Date.now() + delaySeconds * 1000).toISOString() };
  }

  async cancelSend(sendId: string) {
    const entry = this.queued.get(sendId);
    if (!entry) throw new BackendError("invalid_input", "This mail is already on its way.");
    clearTimeout(entry.timer);
    this.queued.delete(sendId);
    return entry.message;
  }

  async sendLaterInfo(accountId: string): Promise<SendLaterInfo> {
    const account = this.accounts.find((a) => a.id === accountId);
    if (!account) throw new BackendError("not_found", "Account not found");
    // The JMAP mailbox stands for one on a UwUMail server, which holds mail for 30 days.
    return account.protocol === "jmap"
      ? { kind: "server", maxDelaySeconds: 30 * 86_400 }
      : { kind: "local", maxDelaySeconds: 365 * 86_400 };
  }

  async sendLater(message: OutgoingMessage, sendAt: string): Promise<ScheduledReceipt> {
    if (message.to.length + message.cc.length + message.bcc.length === 0) {
      throw new BackendError("invalid_input", "No recipients");
    }
    const { kind, maxDelaySeconds } = await this.sendLaterInfo(message.accountId);
    const at = this.laterTime(sendAt, maxDelaySeconds);
    await wait(200);
    const id = `later-${this.nextId++}`;
    this.later.set(id, { kind, message, sendAt: at, timer: undefined });
    this.armLater(id);
    if (message.draftKey) this.removeDraftMessage(message.draftKey);
    this.emit({ type: "mail:changed", accountId: message.accountId });
    this.emit({ type: "scheduled:changed" });
    return { id, kind, sendAt: at };
  }

  async scheduledSends(): Promise<ScheduledSend[]> {
    await wait(120);
    return [...this.later.entries()]
      .map(([id, entry]) => ({
        id,
        accountId: entry.message.accountId,
        kind: entry.kind,
        sendAt: entry.sendAt,
        subject: entry.message.subject,
        to: entry.message.to.length > 0 ? entry.message.to : entry.message.cc,
      }))
      .sort((a, b) => a.sendAt.localeCompare(b.sendAt));
  }

  async rescheduleSend(scheduled: ScheduledRef, sendAt: string) {
    const entry = this.laterEntry(scheduled);
    const { maxDelaySeconds } = await this.sendLaterInfo(entry.message.accountId);
    entry.sendAt = this.laterTime(sendAt, maxDelaySeconds);
    this.armLater(scheduled.id);
    this.emit({ type: "scheduled:changed" });
  }

  async sendScheduledNow(scheduled: ScheduledRef) {
    const entry = this.laterEntry(scheduled);
    entry.sendAt = new Date().toISOString();
    this.armLater(scheduled.id);
  }

  async stopScheduled(scheduled: ScheduledRef) {
    const message = this.takeLater(scheduled);
    await this.saveDraft(message);
  }

  async editScheduled(scheduled: ScheduledRef) {
    return this.takeLater(scheduled);
  }

  private laterTime(sendAt: string, maxDelaySeconds: number): string {
    const at = Date.parse(sendAt);
    if (Number.isNaN(at)) throw new BackendError("invalid_input", "Pick a date and a time.");
    const ahead = at - Date.now();
    if (ahead < 60_000) throw new BackendError("invalid_input", "Pick a time at least a few minutes from now.");
    if (ahead > maxDelaySeconds * 1000) throw new BackendError("invalid_input", "That is too far ahead.");
    return new Date(at).toISOString();
  }

  private laterEntry(scheduled: ScheduledRef): DemoLater {
    const entry = this.later.get(scheduled.id);
    if (!entry || entry.message.accountId !== scheduled.accountId) {
      throw new BackendError("not_found", "This mail is already on its way.");
    }
    return entry;
  }

  private takeLater(scheduled: ScheduledRef): OutgoingMessage {
    const entry = this.laterEntry(scheduled);
    clearTimeout(entry.timer);
    this.later.delete(scheduled.id);
    this.emit({ type: "scheduled:changed" });
    return entry.message;
  }

  /** Waits for the mail's time; a day at most at once, as timers can't wait much longer. */
  private armLater(id: string) {
    const entry = this.later.get(id);
    if (!entry) return;
    clearTimeout(entry.timer);
    const left = Date.parse(entry.sendAt) - Date.now();
    entry.timer = setTimeout(
      () => {
        if (Date.parse(entry.sendAt) > Date.now()) return this.armLater(id);
        this.later.delete(id);
        this.emit({ type: "scheduled:changed" });
        void this.send(entry.message).then(
          () => this.emit({ type: "send:done", sendId: id, accountId: entry.message.accountId }),
          (reason: unknown) =>
            this.emit({
              type: "send:failed",
              sendId: id,
              accountId: entry.message.accountId,
              reason: reason instanceof Error ? reason.message : String(reason),
              message: entry.message,
            }),
        );
      },
      Math.max(0, Math.min(left, 86_400_000)),
    );
  }

  async saveDraft(draft: OutgoingMessage): Promise<DraftSaveResult> {
    await wait(350);
    const account = this.accounts.find((a) => a.id === draft.accountId);
    if (!account) throw new BackendError("not_found", "Account not found");
    const draftKey = draft.draftKey ?? `demo-${this.nextId++}@${account.email.split("@")[1] ?? "uwumail.example"}`;
    this.removeDraftMessage(draftKey);
    const original = draft.inReplyTo ? this.messages.find((m) => m.id === draft.inReplyTo) : undefined;
    const id = `msg-${this.nextId++}`;
    this.messages.push({
      id,
      threadId: original?.threadId ?? `thr-${id}`,
      accountId: account.id,
      folderId: `${account.id}:drafts`,
      from: this.senderOf(account, draft.fromEmail),
      to: draft.to,
      cc: draft.cc,
      bcc: draft.bcc,
      replyTo: [],
      subject: draft.subject,
      date: new Date().toISOString(),
      flags: { seen: true, flagged: false, answered: false, draft: true },
      snippet: draft.text.slice(0, 140),
      bodyHtml: draft.html,
      bodyText: draft.text,
      hasRemoteContent: false,
      attachments: draft.attachments.map((a, i) => ({
        id: `att-${id}-${i}`,
        filename: a.filename,
        mimeType: a.mimeType,
        size: a.size,
        inline: false,
      })),
    });
    this.drafts.set(draftKey, { messageId: id, draft: { ...draft, draftKey } });
    this.emit({ type: "mail:changed", accountId: account.id });
    return { draftKey, savedAt: new Date().toISOString(), messageId: id };
  }

  async deleteDraft(accountId: string, draftKey: string) {
    await wait(150);
    this.removeDraftMessage(draftKey);
    this.emit({ type: "mail:changed", accountId });
  }

  async openDraft(messageId: string): Promise<DraftContent> {
    await wait(200);
    const entry = [...this.drafts.values()].find((d) => d.messageId === messageId);
    const message = this.messages.find((m) => m.id === messageId);
    if (!message) throw new BackendError("not_found", "This draft no longer exists.");
    const draft = entry?.draft;
    return {
      accountId: message.accountId,
      fromEmail: draft?.fromEmail ?? null,
      draftKey: draft?.draftKey ?? null,
      to: message.to,
      cc: message.cc,
      bcc: draft?.bcc ?? [],
      subject: message.subject,
      html: message.bodyHtml ?? message.bodyText ?? "",
      inReplyTo: draft?.inReplyTo ?? null,
      attachments: draft?.attachments ?? [],
      aiDraft: await this.aiDraft(messageId),
    };
  }

  async messageAttachments(messageId: string): Promise<OutgoingAttachment[]> {
    await wait(200);
    const message = this.messages.find((m) => m.id === messageId);
    if (!message) throw new BackendError("not_found", "This message no longer exists.");
    return Promise.all(
      message.attachments
        .filter((a) => !a.inline)
        .map(async (a) => {
          const bytes = new Uint8Array(await demoAttachmentBlob(a.filename, a.mimeType).arrayBuffer());
          let binary = "";
          for (const byte of bytes) binary += String.fromCharCode(byte);
          return {
            filename: a.filename,
            mimeType: a.mimeType,
            size: bytes.length,
            source: { kind: "base64" as const, data: btoa(binary) },
          };
        }),
    );
  }

  private senderOf(account: Account, fromEmail?: string): Address {
    const identity = this.identities.find(
      (i) => i.accountId === account.id && i.email.toLowerCase() === fromEmail?.toLowerCase(),
    );
    return identity
      ? { name: identity.name || account.displayName, email: identity.email }
      : { name: account.displayName, email: account.email };
  }

  private removeDraftMessage(draftKey: string) {
    const entry = this.drafts.get(draftKey);
    if (!entry) return;
    this.messages = this.messages.filter((m) => m.id !== entry.messageId);
    this.drafts.delete(draftKey);
  }

  async send(outgoing: OutgoingMessage) {
    await wait(900);
    if (outgoing.to.length + outgoing.cc.length + outgoing.bcc.length === 0) {
      throw new BackendError("invalid_input", "No recipients");
    }
    const account = this.accounts.find((a) => a.id === outgoing.accountId);
    if (!account) throw new BackendError("not_found", "Account not found");
    if (outgoing.draftKey) this.removeDraftMessage(outgoing.draftKey);
    const original = outgoing.inReplyTo ? this.messages.find((m) => m.id === outgoing.inReplyTo) : undefined;
    const id = `msg-${this.nextId++}`;
    if (original) original.flags.answered = true;
    this.messages.push({
      id,
      threadId: original?.threadId ?? `thr-${id}`,
      accountId: account.id,
      folderId: `${account.id}:sent`,
      from: this.senderOf(account, outgoing.fromEmail),
      to: outgoing.to,
      cc: outgoing.cc,
      bcc: outgoing.bcc,
      replyTo: [],
      subject: outgoing.subject,
      date: new Date().toISOString(),
      flags: { seen: true, flagged: false, answered: false, draft: false },
      snippet: outgoing.text.slice(0, 140),
      bodyHtml: outgoing.html,
      bodyText: outgoing.text,
      hasRemoteContent: false,
      attachments: outgoing.attachments.map((a, i) => ({
        id: `att-${id}-${i}`,
        filename: a.filename,
        mimeType: a.mimeType,
        size: a.size,
        inline: false,
      })),
    });
    this.emit({ type: "mail:changed", accountId: account.id });
  }

  async getAttachment(attachmentId: string): Promise<AttachmentContent> {
    await wait(250);
    const attachment = this.messages.flatMap((m) => m.attachments).find((a) => a.id === attachmentId);
    if (!attachment) throw new BackendError("not_found", "This attachment no longer exists.");
    let url = this.attachmentUrls.get(attachmentId);
    if (!url) {
      url = URL.createObjectURL(demoAttachmentBlob(attachment.filename, attachment.mimeType));
      this.attachmentUrls.set(attachmentId, url);
    }
    return {
      url,
      filename: attachment.filename,
      mimeType: attachment.mimeType,
      size: attachment.size,
      dangerous: isDangerous(attachment.filename),
    };
  }

  async openAttachment(attachmentId: string) {
    const file = await this.getAttachment(attachmentId);
    // Stands in for the engine's native warning dialog.
    if (file.dangerous && !(await confirmDangerousFile(file.filename, "open"))) return false;
    window.open(file.url, "_blank", "noopener,noreferrer");
    return true;
  }

  async saveMessage(messageId: string) {
    const message = this.messages.find((m) => m.id === messageId);
    if (!message) throw new BackendError("not_found", "This message no longer exists.");
    const eml = [
      `From: ${message.from.name ?? ""} <${message.from.email}>`,
      `To: ${message.to.map((a) => a.email).join(", ")}`,
      `Subject: ${message.subject}`,
      `Date: ${new Date(message.date).toUTCString()}`,
      "Content-Type: text/html; charset=utf-8",
      "",
      message.bodyHtml ?? message.bodyText ?? "",
    ].join("\r\n");
    const link = document.createElement("a");
    link.href = URL.createObjectURL(new Blob([eml], { type: "message/rfc822" }));
    link.download = `${message.subject || "Mail"}.eml`;
    link.click();
    return true;
  }

  async saveAttachment(attachmentId: string) {
    const file = await this.getAttachment(attachmentId);
    // Stands in for the engine's native warning dialog, as when opening.
    if (file.dangerous && !(await confirmDangerousFile(file.filename, "save"))) return false;
    const link = document.createElement("a");
    link.href = file.url;
    link.download = file.filename;
    link.click();
    return true;
  }

  /** Like a UwUMail server's lookup: a contact's photo, a person's own picture there, then logos. */
  async getSenderPicture(email: string, lookup: SenderPictureLookup = {}): Promise<SenderPicture | null> {
    await wait(150);
    const address = email.trim().toLowerCase();
    if (!lookup.logo) {
      for (const contact of this.addressBook.contacts()) {
        if (!contact.photo?.startsWith("data:image/")) continue;
        if (contact.emails.some((entry) => entry.address.trim().toLowerCase() === address)) {
          return { url: contact.photo, kind: "photo" };
        }
      }
      const profile = DEMO_PROFILE_PICTURES[address];
      if (profile) return { url: profile, kind: "photo" };
    }
    return demoSenderPicture(address, lookup.local);
  }

  async clearSenderPictures() {
    await wait(100);
  }

  async fetchMailImage(): Promise<Blob | null> {
    // The demo's images are embedded; remote ones can only be read where their server allows it.
    return null;
  }

  async imageText(messageId: string): Promise<ImageTextResult> {
    // Like reading a picture, which takes a moment. Only the poster mail has text in its picture.
    await wait(500);
    const text = DEMO_IMAGE_TEXT.get(messageId);
    return {
      emailId: messageId,
      unavailable: false,
      images: text ? [{ source: "cid:poster@kaffeekuchen.example", text, width: 420, height: 560 }] : [],
      skipped: 0,
    };
  }

  async verificationCodes(): Promise<VerificationCode[]> {
    // The demo's mailboxes have no server finding codes; `?demoCodes` shows the design instead.
    return [];
  }

  /** The private mailbox's "server" has an AI assistant that waits for approvals. */
  private approvals = new DemoApprovals();

  async mcpApprovals(): Promise<McpApproval[]> {
    await wait(150);
    return this.approvals.list();
  }

  async mcpApproval(accountId: string, approvalId: string): Promise<McpApproval> {
    await wait(100);
    return this.approvals.get(accountId, approvalId);
  }

  async decideMcpApproval(accountId: string, approvalId: string, approve: boolean): Promise<McpApproval> {
    await wait(400);
    const decided = this.approvals.decide(accountId, approvalId, approve);
    this.emit({ type: "approvals:changed", accountId });
    return decided;
  }

  async aiDraft(messageId: string): Promise<AiDraft | null> {
    const message = this.messages.find((m) => m.id === messageId);
    return message?.keywords?.includes("$aidraft") ? { connectionName: "Claude" } : null;
  }

  /**
   * The AI assistant, played with made-up answers: the JMAP account's "server" and, for the IMAP
   * account, "this device" with a local model.
   */
  private assistServer = new DemoAssist(
    lang(),
    () => this.messages.filter((message) => message.accountId === DEMO_ACCOUNTS[0]!.id),
    (mail) => this.assistChanged(DEMO_ACCOUNTS[0]!.id, mail),
    false,
    () => (this.serverForOthers() ? this.messages.filter((message) => message.accountId !== DEMO_ACCOUNTS[0]!.id) : []),
  );
  private assistDevice = new DemoAssist(
    lang(),
    () => this.messages.filter((message) => message.accountId !== DEMO_ACCOUNTS[0]!.id),
    (mail) => this.assistChanged(null, mail),
    true,
  );

  private assistChanged(accountId: string | null, mail: boolean) {
    this.emit({ type: "assist:changed", accountId });
    if (mail) for (const account of this.accounts) this.emit({ type: "mail:changed", accountId: account.id });
  }

  /** The demo assistant of a scope ("device" or the JMAP account). */
  private assistOf(scope: string): DemoAssist {
    return scope === DEVICE_ASSIST_SCOPE ? this.assistDevice : this.assistServer;
  }

  /** The other mailboxes use the JMAP account's server for their AI (the device's `serverAssist`). */
  private serverForOthers(): boolean {
    return this.assistDevice.getSettings().serverAssist === DEMO_ACCOUNTS[0]!.id;
  }

  /** The demo assistant whose model answers for a mailbox. */
  private assistFor(accountId: string): DemoAssist {
    return accountId === DEMO_ACCOUNTS[0]!.id || this.serverForOthers() ? this.assistServer : this.assistDevice;
  }

  private assistForMessage(messageId: string): DemoAssist {
    const message = this.messages.find((entry) => entry.id === messageId);
    if (!message) throw new AssistError("notFound", "That mail is gone.");
    return this.assistFor(message.accountId);
  }

  /** The consents to send mail somewhere, in memory (the engine keeps them in its database). */
  private consents = new Map<string, AiConsent>();

  /**
   * Where a demo assistant sends mail: the "server" of the UwUMail account. This device's Ollama
   * runs on this computer, so its mail stays here and needs no consent.
   */
  private destinationOf(assist: DemoAssist): AiDestination | null {
    if (assist !== this.assistServer) return null;
    const account = DEMO_ACCOUNTS[0]!;
    return { destination: `server:${account.id}`, kind: "uwumailServer", name: account.email, host: "uwumail.example" };
  }

  /** Like the engine: nothing goes to a destination the person hasn't agreed to. */
  private requireConsent(assist: DemoAssist): DemoAssist {
    const consent = this.destinationOf(assist);
    if (consent && !this.consents.has(consent.destination)) {
      throw new AssistError("consentRequired", `Allow sending mail to ${consent.name} (${consent.host}) first.`, {
        consent,
      });
    }
    return assist;
  }

  async assistDestination(scope: string, _feature: AssistFeature): Promise<AiDestinationState | null> {
    await wait(30);
    const assist =
      scope === DEVICE_ASSIST_SCOPE
        ? this.serverForOthers()
          ? this.assistServer
          : this.assistDevice
        : this.assistFor(scope);
    const destination = this.destinationOf(assist);
    return destination ? { ...destination, granted: this.consents.has(destination.destination) } : null;
  }

  async assistConsents(): Promise<AiConsent[]> {
    await wait(30);
    return [...this.consents.values()];
  }

  async grantAssistConsent(destination: string, host: string) {
    await wait(30);
    const known = this.destinationOf(this.assistServer)!;
    if (destination !== known.destination || host !== known.host) {
      throw new AssistError("invalidArguments", "The destination changed. Please confirm again.");
    }
    this.consents.set(destination, { ...known, grantedAt: Math.floor(Date.now() / 1000) });
    this.emit({ type: "assist:changed", accountId: null });
  }

  async revokeAssistConsent(destination: string) {
    await wait(30);
    this.consents.delete(destination);
    this.emit({ type: "assist:changed", accountId: null });
  }

  async assistScopes(): Promise<AssistScope[]> {
    const server = DEMO_ACCOUNTS[0]!.id;
    const others = this.accounts.filter((account) => account.id !== server).map((account) => account.id);
    return [
      { id: server, kind: "server", accountId: server, accountIds: [server], options: this.assistServer.options() },
      {
        id: DEVICE_ASSIST_SCOPE,
        kind: "device",
        accountId: null,
        accountIds: others,
        options: {
          ...this.assistDevice.options(),
          ...(this.serverForOthers() ? { features: this.assistServer.options().features } : {}),
          foreignServers: [server],
        },
      },
    ];
  }

  async assistFeatures(accountId: string): Promise<AssistFeatures | null> {
    return this.assistFor(accountId).features();
  }

  async extractEvents(messageId: string, _includeImages: boolean): Promise<AssistEventsResult> {
    // The demo assistant reads only the text; the poster mail's picture text is found by the rules.
    return this.requireConsent(this.assistForMessage(messageId)).extractEvents(messageId);
  }

  async assistProviders(scope: string) {
    await wait(80);
    return this.assistOf(scope).listProviders();
  }

  async createAssistProvider(scope: string, input: AssistProviderInput) {
    await wait(150);
    if (scope === DEVICE_ASSIST_SCOPE && input.kind === "chatgpt") {
      throw new AssistError("invalidProperties", "ChatGPT sign-in is not available on this device.", {
        properties: ["kind"],
      });
    }
    return this.assistOf(scope).createProvider(input);
  }

  async updateAssistProvider(scope: string, id: string, patch: AssistProviderInput) {
    await wait(120);
    this.assistOf(scope).updateProvider(id, patch);
  }

  async deleteAssistProvider(scope: string, id: string) {
    await wait(100);
    this.assistOf(scope).deleteProvider(id);
  }

  async assistModels(scope: string, providerId: string) {
    await wait(400);
    return this.assistOf(scope).models(providerId);
  }

  async assistProbeModels(input: AssistProbeInput) {
    await wait(300);
    return this.assistDevice.probeModels(input.kind, input.baseUrl);
  }

  /** The demo pretends an Ollama runs on this computer. */
  async assistLocalModels(): Promise<LocalModelServer[]> {
    await wait(200);
    const baseUrl = "http://127.0.0.1:11434";
    return [
      {
        kind: "ollama",
        name: "Ollama",
        baseUrl,
        models: ["gemma3:4b", "llama3.2:3b", "qwen3:8b"].map((id) => ({ id, name: id })),
        added: this.assistDevice.hasAddress(baseUrl),
      },
    ];
  }

  async assistEstimate(
    accountId: string,
    method: AssistEstimateMethod,
    args: Record<string, unknown>,
    currency?: string,
  ) {
    await wait(60);
    const emailId = typeof args.emailId === "string" ? args.emailId : null;
    const assist = method === "Assist/compose" || !emailId ? this.assistFor(accountId) : this.assistForMessage(emailId);
    // Another mailbox's estimate would send its mail to the server: not before the person agreed.
    const destination = this.destinationOf(assist);
    if (accountId !== DEMO_ACCOUNTS[0]!.id && destination && !this.consents.has(destination.destination)) return null;
    return assist.estimate(method, args, currency);
  }

  async chatgptLogin(scope: string, providerId: string) {
    await wait(300);
    return this.assistOf(scope).chatgptLogin(providerId);
  }

  async chatgptPoll(scope: string, providerId: string) {
    await wait(120);
    return this.assistOf(scope).chatgptPoll(providerId);
  }

  async assistSettings(scope: string) {
    await wait(60);
    return this.assistOf(scope).getSettings();
  }

  async updateAssistSettings(scope: string, patch: AssistSettingsPatch) {
    await wait(100);
    this.assistOf(scope).updateSettings(patch);
  }

  async assistUsage(scope: string, days = 30, currency?: string) {
    await wait(80);
    return this.assistOf(scope).usageReport(Math.min(90, Math.max(1, days)), currency);
  }

  async assistLabels(scope: string) {
    await wait(60);
    return this.assistOf(scope).listLabels();
  }

  async createAssistLabel(scope: string, input: AssistLabelInput) {
    await wait(120);
    return this.assistOf(scope).createLabel(input);
  }

  async updateAssistLabel(scope: string, id: string, patch: AssistLabelPatch) {
    await wait(100);
    this.assistOf(scope).updateLabel(id, patch);
  }

  async deleteAssistLabel(scope: string, id: string) {
    await wait(100);
    this.assistOf(scope).deleteLabel(id);
  }

  async restoreBaseLabel(scope: string, base: LabelBase, auto?: boolean) {
    await wait(100);
    return this.assistOf(scope).restoreBaseLabel(base, auto);
  }

  async checkLabelOverlap(scope: string, name: string, description: string, id?: string) {
    await wait(40);
    return this.assistOf(scope).checkOverlap(name, description, id);
  }

  async assistLabelLog(scope: string, messageIds: string[] | null, limit = 100) {
    await wait(60);
    return this.assistOf(scope).labelLog(messageIds, limit);
  }

  async undoAssistLabels(scope: string, logIds: string[]) {
    await wait(100);
    this.assistOf(scope).undo(logIds);
  }

  async suggestLabels(messageId: string, _language?: string, suggestNew = true) {
    const message = this.messages.find((entry) => entry.id === messageId);
    if (!message) throw new AssistError("notFound", "That mail is gone.");
    // Labels are the mailbox's own; the model may be its server's.
    const labels = message.accountId === DEMO_ACCOUNTS[0]!.id ? this.assistServer : this.assistDevice;
    return labels.suggest(messageId, suggestNew, this.requireConsent(this.assistFor(message.accountId)));
  }

  async applyAssistLabels(messageIds: string[]) {
    const server = messageIds.filter(
      (id) => this.messages.find((m) => m.id === id)?.accountId === DEMO_ACCOUNTS[0]!.id,
    );
    const device = messageIds.filter((id) => !server.includes(id));
    if (server.length > 0 || (device.length > 0 && this.serverForOthers())) this.requireConsent(this.assistServer);
    return {
      ...(server.length > 0 ? await this.assistServer.apply(server) : {}),
      ...(device.length > 0 ? await this.assistDevice.apply(device) : {}),
    };
  }

  async recentInboxIds(scope: string, limit: number) {
    await wait(40);
    const accounts = (await this.assistScopes()).find((entry) => entry.id === scope)?.accountIds ?? [];
    return this.messages
      .filter((message) => accounts.some((account) => message.folderId === `${account}:inbox`))
      .sort((a, b) => b.date.localeCompare(a.date))
      .slice(0, Math.max(0, limit))
      .map((message) => message.id);
  }

  async assistCompose(accountId: string, request: AssistComposeRequest, handlers?: AssistStreamHandlers) {
    return this.requireConsent(this.assistFor(accountId)).compose(request, handlers);
  }

  async assistSummarize(request: AssistSummarizeRequest, handlers?: AssistStreamHandlers) {
    const messageId =
      request.emailId ?? this.messages.find((message) => message.threadId === request.threadId)?.id ?? "";
    return this.requireConsent(this.assistForMessage(messageId)).summarize(request, handlers);
  }

  async assistSpamCheck(messageId: string) {
    return this.requireConsent(this.assistForMessage(messageId)).spamCheck(messageId);
  }

  async labelCounts(labels: LabelRef[]): Promise<LabelCount[]> {
    await wait(40);
    return labels.map((ref) => {
      const on = this.messages.filter((m) => {
        const role = this.roleOf(m);
        return role !== "trash" && role !== "junk" && hasLabel(m, ref);
      });
      return { total: on.length, unread: on.filter((m) => !m.flags.seen).length };
    });
  }

  async setKeywords(messageIds: string[], keywords: Record<string, boolean>) {
    await wait(60);
    for (const message of this.messages) {
      if (!messageIds.includes(message.id)) continue;
      const set = new Set(message.keywords ?? []);
      for (const [keyword, on] of Object.entries(keywords)) {
        if (on) set.add(keyword);
        else set.delete(keyword);
      }
      message.keywords = [...set].sort();
    }
    this.assistServer.keywordsChanged(messageIds, keywords);
    this.assistDevice.keywordsChanged(messageIds, keywords);
    for (const account of this.accounts) this.emit({ type: "mail:changed", accountId: account.id });
  }

  async setAssignee(messageIds: string[], keyword: string | null) {
    const others = this.messages
      .filter((m) => messageIds.includes(m.id))
      .flatMap((m) => m.keywords ?? [])
      .filter((k) => k.startsWith(ASSIGNED_PREFIX) && k !== keyword);
    await this.setKeywords(messageIds, {
      ...Object.fromEntries(others.map((k) => [k, false])),
      ...(keyword ? { [keyword]: true } : {}),
    });
  }

  async setDone(messageIds: string[], done: boolean) {
    await this.setKeywords(messageIds, { [DONE_KEYWORD]: done });
  }

  async companyDomain(email: string) {
    // Good enough for made-up addresses; the real engine uses the public suffix list.
    const labels = (email.split("@")[1] ?? "").toLowerCase().split(".").filter(Boolean);
    const domain = labels.slice(-2).join(".");
    return labels.length < 2 || DEMO_FREEMAIL.has(domain) ? null : domain;
  }

  async searchContacts(query: string): Promise<Contact[]> {
    const q = query.trim().toLowerCase();
    const counts = new Map<string, Contact>();
    for (const message of this.messages) {
      for (const address of [message.from, ...message.to, ...message.cc]) {
        if (this.accounts.some((a) => a.email === address.email)) continue;
        const key = address.email.toLowerCase();
        const existing = counts.get(key);
        if (existing) existing.timesContacted += 1;
        else counts.set(key, { name: address.name, email: address.email, timesContacted: 1, lastUsed: message.date });
      }
    }
    const fromHistory = [...counts.values()]
      .filter((c) => !q || c.email.toLowerCase().includes(q) || c.name?.toLowerCase().includes(q))
      .sort((a, b) => b.timesContacted - a.timesContacted);
    // The address books first, as the engine puts them.
    const fromBooks = this.addressBook.search(q);
    const known = new Set(fromBooks.map((c) => c.email.toLowerCase()));
    return [...fromBooks, ...fromHistory.filter((c) => !known.has(c.email.toLowerCase()))].slice(0, 8);
  }

  async setRunInBackground() {}

  async setNotificationPrefs() {}

  async setUpdateChannel() {}

  async setUpdateChecks() {}

  imageProxy() {
    // The demo's stand-in for the app "fetches" the sample mail's pictures; every other address
    // stays as it is and blocked, like one that can't be had.
    return (url: string) => DEMO_REMOTE_PICTURES[url.trim()]?.url ?? url;
  }

  async trackerPolicy(): Promise<TrackerPolicy | null> {
    return null;
  }

  /** Sizes the way the app finds them out: each after its own moment, a dead host after a short wait. */
  imageSizes(): ImageSizeProbe {
    return async (urls, onSize, signal) => {
      await Promise.all(
        urls.map(async (url) => {
          const known = DEMO_REMOTE_PICTURES[url];
          await wait(known?.delay ?? 600);
          if (signal.aborted) return;
          onSize(
            known?.url
              ? { url, width: known.width, height: known.height, failed: false }
              : { url, width: null, height: null, failed: true },
          );
        }),
      );
    };
  }

  async setPrivacyProxy() {}

  async updateStatus(): Promise<UpdateInfo | null> {
    return null;
  }

  async distribution(): Promise<Distribution> {
    return "direct";
  }

  async macIntegration(): Promise<MacIntegration | null> {
    return null;
  }

  async macMakeDefaultMail(): Promise<MacIntegration | null> {
    return null;
  }

  async macSetLoginItem(): Promise<MacIntegration | null> {
    return null;
  }

  /** Pretends a new version was found, so the update hint can be seen in the browser. */
  async checkForUpdates(): Promise<UpdateInfo | null> {
    await wait(1200);
    const update: UpdateInfo = {
      version: "0.2.0",
      notes: JSON.stringify({
        de: "- Eigener Installer mit Nyu\n- Updates kommen jetzt von selbst\n- UwUMail kann im Infobereich weiterlaufen",
        en: "- UwUMail's own installer with Nyu\n- Updates now arrive by themselves\n- UwUMail can keep running in the notification area",
      }),
    };
    this.emit({ type: "update:ready", ...update });
    return update;
  }

  async installUpdate() {
    window.location.reload();
  }

  async takeMailto(): Promise<MailtoDraft | null> {
    // Try it in the browser: open the demo with ?mailto=mailto:someone@example.com
    const link = new URLSearchParams(window.location.search).get("mailto");
    if (!link?.toLowerCase().startsWith("mailto:") || this.mailtoTaken) return null;
    this.mailtoTaken = true;
    const [recipients = "", query = ""] = link.slice(7).split("?");
    const params = new URLSearchParams(query);
    const addresses = (value: string | null) =>
      (value ?? "")
        .split(",")
        .map((email) => email.trim())
        .filter((email) => email.includes("@"))
        .map((email) => ({ email }));
    return {
      to: [...addresses(decodeURIComponent(recipients)), ...addresses(params.get("to"))],
      cc: addresses(params.get("cc")),
      bcc: addresses(params.get("bcc")),
      subject: params.get("subject") ?? "",
      body: params.get("body") ?? "",
    };
  }

  subscribe(listener: (event: BackendEvent) => void) {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  }

  private emit(event: BackendEvent) {
    for (const listener of this.listeners) listener(event);
  }

  private emitChanged(messageIds: string[]) {
    const accounts = new Set(this.messages.filter((m) => messageIds.includes(m.id)).map((m) => m.accountId));
    for (const accountId of accounts) this.emit({ type: "mail:changed", accountId });
  }

  private moveToRole(messageIds: string[], role: "archive" | "trash" | "junk" | "inbox") {
    const moved: MovedMessage[] = [];
    for (const message of this.messages) {
      const target = `${message.accountId}:${role}`;
      if (!messageIds.includes(message.id) || message.folderId === target) continue;
      moved.push({ id: message.id, fromFolderId: message.folderId });
      message.folderId = target;
    }
    this.emitChanged(messageIds);
    return moved;
  }

  private roleOf(message: Message) {
    return this.folders.find((f) => f.id === message.folderId)?.role ?? null;
  }

  private inView(message: Message, query: ThreadQuery) {
    const { view } = query;
    if (query.accountIds && !query.accountIds.includes(message.accountId)) return false;
    if (view.kind === "folder") return message.folderId === view.folderId && !this.hiddenInInbox(message);
    const role = this.roleOf(message);
    if (view.kind === "label") return role !== "trash" && role !== "junk" && hasLabel(message, view);
    if (view.kind === "group") {
      const rules = this.senderGroupList.find((group) => group.id === view.groupId)?.rules ?? [];
      return (
        role !== "trash" &&
        role !== "junk" &&
        role !== "sent" &&
        role !== "drafts" &&
        rules.some((rule) => matchesRule(rule, message.from.email))
      );
    }
    if ((view.role === "inbox" || view.role === "unread") && this.hiddenInInbox(message)) return false;
    const included = query.includeFolderIds?.includes(message.folderId) ?? false;
    switch (view.role) {
      case "inbox":
        return role === "inbox" || included;
      case "unread":
        return (role === "inbox" || included) && !message.flags.seen;
      case "flagged":
        return message.flags.flagged && role !== "trash";
      case "drafts":
        return role === "drafts";
      case "sent":
        return role === "sent";
    }
  }

  private matchesFilter(message: Message, query: ThreadQuery) {
    if (query.filter === "unread" && message.flags.seen) return false;
    if (query.filter === "flagged" && !message.flags.flagged) return false;
    if (query.filter === "attachments" && message.attachments.length === 0) return false;
    if (query.labels && !matchesLabels(message, query.labels)) return false;
    if (!query.search?.trim()) return true;
    const names = (list: { name?: string | null; email: string }[]) =>
      list.map((a) => `${a.name ?? ""} ${a.email}`).join("\n");
    return matchesSearch(
      {
        subject: message.subject,
        from: names([message.from]),
        to: names([...message.to, ...message.cc]),
        body: message.bodyText ?? "",
        date: message.date,
        seen: message.flags.seen,
        flagged: message.flags.flagged,
        attachments: message.attachments.length,
      },
      parseSearch(query.search),
    );
  }

  private threadMessages(threadId: string, trashed: boolean) {
    return this.messages
      .filter((m) => m.threadId === threadId && (this.roleOf(m) === "trash") === trashed)
      .sort((a, b) => a.date.localeCompare(b.date));
  }

  private summarize(id: string, list: Message[]): ThreadSummary {
    const sorted = [...list].sort((a, b) => a.date.localeCompare(b.date));
    const last = sorted[sorted.length - 1]!;
    const firstSubject = sorted[0]!.subject;
    return {
      id,
      accountIds: [...new Set(sorted.map((m) => m.accountId))],
      subject: firstSubject,
      participants: uniqueAddresses(sorted.map((m) => m.from)),
      snippet: last.snippet,
      lastDate: last.date,
      messageCount: sorted.length,
      unreadCount: sorted.filter((m) => !m.flags.seen).length,
      flagged: sorted.some((m) => m.flags.flagged),
      hasAttachments: sorted.some((m) => m.attachments.length > 0),
      hasDraft: sorted.some((m) => m.flags.draft),
      keywords: [...new Set(sorted.flatMap((m) => m.keywords ?? []))].sort(),
    };
  }
}

/** The demo's mail has no headers; a Message-ID made from its id stands in. */
function demoHeaderId(message: Message): string {
  return `${message.id.replace(/[^A-Za-z0-9.-]/g, "-")}@demo.uwumail.example`;
}
