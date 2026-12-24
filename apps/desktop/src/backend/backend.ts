import type {
  VerificationCode,
  AiDraft,
  McpApproval,
  AiConsent,
  AiDestination,
  AiDestinationState,
  AssistFeature,
  AccountDomainSignatures,
  AccountVacation,
  Vacation,
  LabelCount,
  LabelRef,
  BlockedSender,
  Account,
  SharedSearchResult,
  AddressBookInfo,
  AssistComposeRequest,
  AssistComposeResult,
  AssistEstimate,
  AssistEstimateMethod,
  AssistEventsResult,
  AssistFeatures,
  AssistLabel,
  AssistLabelInput,
  AssistLabelPatch,
  AssistLabelLogEntry,
  AssistLabelSuggestion,
  LabelBase,
  LabelOverlap,
  AssistModels,
  AssistProbeInput,
  AssistProvider,
  AssistProviderInput,
  AssistScope,
  AssistSettings,
  AssistSettingsPatch,
  AssistSpamCheck,
  AssistStreamHandlers,
  AssistSummarizeRequest,
  AssistSummary,
  AssistUsage,
  AttachmentContent,
  ChatgptLogin,
  ChatgptPoll,
  BackendEvent,
  BirthdayFeatures,
  BirthdayImportEntry,
  BirthdayImportResult,
  BirthdayScan,
  CalendarAccount,
  CalendarInfo,
  CalendarOccurrence,
  MailScheduling,
  ParticipationStatus,
  Contact,
  ContactEntry,
  ContactEntryInput,
  ContactInput,
  ContactMailPage,
  ContactPrivate,
  PrmSettings,
  ContactRecord,
  ContactsAccount,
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
  MaskedAddress,
  MaskedAddressInput,
  MaskedAddressPatch,
  MovedMessage,
  SnoozedMessage,
  UnsnoozeOutcome,
  NewAccount,
  OutgoingMessage,
  Person,
  ProfilePicture,
  ProfilePicturePatch,
  UwuDocsDocument,
  UwuDocsLibrary,
  UwuDocsPatch,
  UwuDocsStatus,
  Protocol,
  QueuedSend,
  ScheduledReceipt,
  ScheduledRef,
  ScheduledSend,
  SendLaterInfo,
  SenderPicture,
  SenderPictureLookup,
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
  ShipmentStatus,
  ReceiptList,
  ReceiptAccount,
  ReceiptDocument,
  ReceiptExportInput,
  ReceiptFilter,
  ReceiptPatch,
  BackupFilter,
  BackupPreview,
  BackupRestoreOutcome,
  BackupSearch,
  ShareLevel,
  Signature,
  ThreadDetail,
  ThreadPage,
  ThreadQuery,
  UnsubscribeOutcome,
  UpdateInfo,
  NewsAccount,
  SpaceAccount,
  SpamAccount,
  NewsInvocation,
} from "./types";
import type { DomainSignatureChange } from "@/lib/domainSignatures";
import type { ImageProxy } from "@/lib/remoteImages";
import type { TrackerPolicy } from "@/features/mail/trackers";
import type { SaveOutcome } from "@/lib/settingsSyncQueue";

export type BackendErrorCode =
  | "auth_failed"
  | "connection_failed"
  | "not_found"
  | "invalid_input"
  | "not_supported"
  | "internal"
  /** An administrator switched IMAP off for this mailbox. */
  | "imap_disabled"
  /** This mailbox may not submit mail over SMTP. */
  | "smtp_disabled"
  /** A company tenant lets only an administrator allow UwUMail. */
  | "admin_consent_required"
  /** This build carries no client id for the provider. */
  | "oauth_not_configured"
  /** The sign-in lacks a permission it needs now (calendars, contacts): signing in again asks for it. */
  | "sign_in_again"
  /** The server refused: the mailbox may not do this (e.g. public profile pictures switched off). */
  | "forbidden"
  /** Changed elsewhere since it was read (`ifInState` didn't match): read it again first. */
  | "state_mismatch"
  /** Sending broke off after the server may have taken the mail; it may have gone out. */
  | "maybe_sent"
  /** The AI assistant would send mail somewhere the person hasn't agreed to yet; nothing was sent. */
  | "consent_required"
  /** UwUDocs has this already; sending it again is the person's choice. */
  | "already_filed";

export class BackendError extends Error {
  readonly code: BackendErrorCode;

  constructor(code: BackendErrorCode, message: string) {
    super(message);
    this.name = "BackendError";
    this.code = code;
  }
}

/**
 * A refusal of the AI assistant, with the type its server (or this device) gave it:
 * `assistUnavailable` (switched off, or no provider may do it), `overQuota` (the day's limit is
 * used up), `providerFailed` (the model didn't give a usable answer; `retryAfter` seconds when it
 * named them), `notFound`, `forbidden`, `invalidArguments`, `notForAi` (the mail, or one in its
 * conversation, is marked "Not for AI") or, for a refused create or update, `invalidProperties`.
 */
export class AssistError extends BackendError {
  readonly type: string;
  /** The server's own words, for administrators more than for people. */
  readonly description: string | null;
  readonly retryAfter: number | null;
  /** For `invalidProperties`: the fields it names. */
  readonly properties: string[];
  /** For `consentRequired`: where the mail would go, for the question to the person. */
  readonly consent: AiDestination | null;

  constructor(
    type: string,
    description: string | null = null,
    extra: {
      retryAfter?: number | null;
      properties?: string[];
      code?: BackendErrorCode;
      consent?: AiDestination | null;
    } = {},
  ) {
    super(extra.code ?? assistErrorCode(type), description ?? type);
    this.name = "AssistError";
    this.type = type;
    this.description = description;
    this.retryAfter = extra.retryAfter ?? null;
    this.properties = extra.properties ?? [];
    this.consent = extra.consent ?? null;
  }
}

/** The refusal of a call that would send mail somewhere the person hasn't agreed to yet. */
export function consentRequired(error: unknown): AiDestination | null {
  return error instanceof AssistError && error.type === "consentRequired" ? error.consent : null;
}

function assistErrorCode(type: string): BackendErrorCode {
  switch (type) {
    case "assistUnavailable":
    case "unknownMethod":
    case "unknownCapability":
    case "accountNotSupportedByMethod":
      return "not_supported";
    case "notFound":
      return "not_found";
    case "providerFailed":
      return "connection_failed";
    case "forbidden":
    case "overQuota":
    case "invalidArguments":
    case "invalidProperties":
    case "notForAi":
      return "invalid_input";
    case "consentRequired":
      return "consent_required";
    default:
      return "internal";
  }
}

/** Everything the UI needs from the mail engine. */
export interface Backend {
  readonly kind: "tauri" | "demo";

  listAccounts(): Promise<Account[]>;
  /** Each mailbox's own address first, then its aliases. */
  listIdentities(): Promise<Identity[]>;
  addIdentity(accountId: string, email: string, name: string): Promise<Identity>;
  renameIdentity(identityId: string, name: string): Promise<void>;
  removeIdentity(identityId: string): Promise<void>;
  listSignatures(): Promise<Signature[]>;
  saveSignature(signature: Signature): Promise<Signature>;
  deleteSignature(signatureId: string): Promise<void>;
  /** Stores a signature from the settings sync as it came, whether or not its address is set up here. */
  putSyncedSignature(signature: Signature): Promise<Signature>;
  /**
   * Signatures per domain of every account whose UwUMail server has them
   * (`urn:uwumail:jmap:signatures`, lib/domainSignatures); unreachable ones are left out.
   */
  domainSignatures(): Promise<AccountDomainSignatures[]>;
  /** Sets or removes an account's signatures on its server, all or none; returns them after the change. */
  saveDomainSignatures(accountId: string, change: DomainSignatureChange): Promise<AccountDomainSignatures>;
  /** The out-of-office reply of every mailbox, or why it can't be set here (lib/vacation). */
  vacations(): Promise<AccountVacation[]>;
  /** Sets a mailbox's out-of-office reply; returns it as the server keeps it now. */
  saveVacation(accountId: string, vacation: Vacation): Promise<AccountVacation>;
  /** Accounts whose UwUMail server keeps settings for its apps; unreachable ones are left out. */
  settingsSyncAccounts(): Promise<string[]>;
  /** The settings an account's server keeps for all devices, see lib/settingsSync. */
  loadUserSettings(accountId: string): Promise<{ state: string; values: Record<string, unknown> }>;
  /** Sets keys (`null` removes); with `ifInState` only if nothing was written since. */
  saveUserSettings(accountId: string, patch: Record<string, unknown>, ifInState?: string): Promise<SaveOutcome>;
  /** Accounts whose UwUMail server runs mail rules (JMAP with Sieve scripts); unreachable ones are left out. */
  ruleAccounts(): Promise<string[]>;
  /** Whether the mailbox's server runs mail rules (see ruleAccounts); without an id, whether any does. */
  mailRulesAvailable(accountId?: string): Promise<boolean>;
  /** The Sieve script "UwUMail" and whether the server runs it; the first rules account when `accountId` is left out. */
  mailRules(accountId?: string): Promise<{ script: string | null; active: boolean; otherActive?: string | null }>;
  /** Uploads the script as "UwUMail" and makes it the active one. */
  saveMailRules(script: string, accountId?: string): Promise<void>;
  /** What the server finds wrong with the script (error text), or null when it can run it. */
  validateMailRules(script: string, accountId?: string): Promise<string | null>;
  discoverSettings(email: string): Promise<DiscoveredSettings>;
  /** The page an administrator opens to allow UwUMail for a whole company. */
  microsoftAdminConsentUrl(email: string): Promise<string>;
  addAccount(account: NewAccount): Promise<Account>;
  /** Removes a mailbox; a Microsoft account's shared mailboxes go with it unless `keepShared`. */
  removeAccount(accountId: string, options?: { keepShared?: boolean }): Promise<void>;
  /** Searches a Microsoft 365 account for its shared mailboxes now and adds the new ones. */
  findSharedMailboxes(accountId: string): Promise<SharedSearchResult>;
  /** Adds a shared mailbox by address under a Microsoft 365 account, after checking its sign-in opens it. */
  addSharedMailbox(accountId: string, email: string, displayName?: string): Promise<Account>;
  /** Signs in again in the browser (for a shared mailbox: its account), e.g. for a new permission. */
  signInAgain(accountId: string): Promise<Account>;
  /** Switches between IMAP/SMTP and JMAP; the mailbox syncs again from scratch. */
  setAccountProtocol(accountId: string, protocol: Protocol): Promise<Account>;
  /** Renames a mailbox; an empty name calls it by its address again. */
  renameAccount(accountId: string, name: string): Promise<void>;
  /** What this computer is called (for naming its app password); null on phones and in the browser. */
  deviceName(): Promise<string | null>;
  /** Whether a password mailbox's server signs in with UwUMail. */
  uwumailLoginAvailable(accountId: string): Promise<boolean>;
  /** Signs in again with UwUMail in the browser: a new app password named `name` replaces the password. */
  uwumailSignInAgain(accountId: string, name: string): Promise<Account>;
  syncNow(accountId?: string): Promise<void>;

  /** Whether any account has calendars (see calendarAccounts); without one the calendar stays hidden. */
  calendarsAvailable(): Promise<boolean>;
  /** Every calendar of every account that has some; ids start with the account id. */
  calendars(): Promise<CalendarInfo[]>;
  /** Per account: JMAP calendars, CalDAV, or why there's no calendar (e.g. Microsoft or Google sign-in). */
  calendarAccounts(): Promise<CalendarAccount[]>;
  /** A CalDAV address typed in by hand for an account; null goes back to finding it by itself. */
  setCalDavUrl(accountId: string, url: string | null): Promise<void>;
  createCalendar(input: { accountId?: string; name: string; color: string | null }): Promise<CalendarInfo>;
  updateCalendar(id: string, patch: { name?: string; color?: string | null; isVisible?: boolean }): Promise<void>;
  /** Removes its events too; for a calendar someone else shared, only this mailbox leaves it. */
  deleteCalendar(id: string): Promise<void>;
  /** The people of a mailbox's UwUMail server a calendar can be shared with, not the mailbox itself. */
  calendarPeople(accountId: string): Promise<Person[]>;
  /** Shares a calendar (one with `mayShare`) with a person at a level; null stops sharing with them. */
  shareCalendar(calendarId: string, personId: string, level: ShareLevel | null): Promise<void>;
  setDefaultCalendar(id: string): Promise<void>;
  /** Occurrences in [from, to): wall times ("YYYY-MM-DDTHH:mm:ss") in `timeZone`, the viewer's IANA zone. */
  calendarEvents(from: string, to: string, timeZone: string): Promise<CalendarOccurrence[]>;
  /** Returns the event's id. */
  createEvent(input: EventInput): Promise<string>;
  /**
   * The whole series; only changed fields are patched. `occurrenceStart` is the start of the
   * occurrence the edit began from: a repeating event's start moves by as much as that
   * occurrence's start was moved, instead of jumping to its date.
   */
  updateEvent(eventId: string, input: EventInput, occurrenceStart?: string): Promise<void>;
  deleteEvent(occurrenceId: string, scope: EventDeleteScope): Promise<void>;
  /**
   * The invitation, cancellation or answer a mail's iCalendar part carries, with its event as the
   * mailbox's calendar has it; null for mail without one, or one the mailbox isn't part of.
   */
  mailInvitation(messageId: string): Promise<MailScheduling | null>;
  /**
   * Answers a mail's invitation, only ever on a click: the provider tells the organizer, or the app
   * mails them an iTIP REPLY (in `language`, with the comment where `canComment`).
   */
  respondToInvitation(
    messageId: string,
    status: Exclude<ParticipationStatus, "needs-action">,
    comment?: string,
    language?: string,
  ): Promise<void>;
  /** Takes the event (or the dates) the organizer cancelled out of the calendar; only on a click. */
  removeCancelledEvent(messageId: string): Promise<void>;
  /**
   * Per account: whether its server keeps birthdays (calendar and reminders), and whether birthday
   * events of its calendars can be moved into its contacts. Never searches for DAV servers.
   */
  birthdayFeatures(): Promise<BirthdayFeatures[]>;
  /** The birthday events of an account's calendars, each with the contacts it may belong to. */
  scanBirthdays(accountId: string): Promise<BirthdayScan>;
  /**
   * Moves found birthdays into the account's contacts; each event is deleted once its birthday is
   * in the contact, never when that failed. Events left out stay as they are.
   */
  importBirthdays(accountId: string, entries: BirthdayImportEntry[]): Promise<BirthdayImportResult>;

  /** Whether any account has address books (see contactsAccounts); without one the contacts stay hidden. */
  contactsAvailable(): Promise<boolean>;
  /** Per account: JMAP Contacts, CardDAV, or why there are no address books (e.g. Microsoft or Google sign-in). */
  contactsAccounts(): Promise<ContactsAccount[]>;
  /** A CardDAV address typed in by hand for an account; null goes back to finding it by itself. */
  setCardDavUrl(accountId: string, url: string | null): Promise<void>;
  /** Every address book of every account that has some; ids start with the account id. */
  addressBooks(): Promise<AddressBookInfo[]>;
  /** In the given account, or the first one that has address books. */
  createAddressBook(name: string, accountId?: string): Promise<AddressBookInfo>;
  renameAddressBook(id: string, name: string): Promise<void>;
  /** Removes the address book with its contacts. */
  deleteAddressBook(id: string): Promise<void>;
  setDefaultAddressBook(id: string): Promise<void>;
  /** Every contact of every address book. */
  contacts(): Promise<ContactRecord[]>;
  /**
   * The contacts of the accounts whose address books are known already; never searches for a
   * CardDAV server, so opening a mail may use it (Nyu's birthday and contact scenes).
   */
  knownContacts(): Promise<ContactRecord[]>;
  /** Returns the new contact's id. */
  createContact(input: ContactInput): Promise<string>;
  /** Changes what the editor shows and leaves the rest of the card as it is. */
  updateContact(id: string, input: ContactInput): Promise<void>;
  deleteContact(id: string): Promise<void>;
  /**
   * The photo Microsoft or Google keep for a contact with `remotePhoto`, as a data: URL; null
   * without one. Cards of other address books carry theirs in `photo`.
   */
  contactPhoto(id: string): Promise<string | null>;
  /** A company's logo for a contact's picture; null for people and mail providers. */
  companyLogo(email: string): Promise<Blob | null>;

  /**
   * Changes only what the own account keeps about a card (star, archive, stay in touch); also on
   * read-only books. Only contacts of accounts with `prm` (see contactsAccounts) have it.
   */
  updateContactPrivate(
    id: string,
    patch: Partial<Pick<ContactPrivate, "favorite" | "archived" | "stayInTouchDays">>,
  ): Promise<void>;
  /** Every entry on a contact. */
  contactEntries(contactId: string): Promise<ContactEntry[]>;
  /** Returns the new entry's id. A relationship to another card also appears there. */
  createContactEntry(input: ContactEntryInput): Promise<string>;
  /** What can't change (the kind, whom a linked relationship names) stays as it was. */
  updateContactEntry(before: ContactEntry, input: ContactEntryInput): Promise<void>;
  deleteContactEntry(id: string): Promise<void>;
  /** A page of the mail to and from a contact, newest first, without junk and trash. */
  contactMails(contactId: string, position: number): Promise<ContactMailPage>;
  /** Saves the contact as a vCard where the user picks; false when they cancelled. */
  exportContactVcard(id: string): Promise<boolean>;
  /** The calendars an account's activities and reminders go to (with `prmCalendars`). */
  prmSettings(accountId: string): Promise<PrmSettings>;
  setPrmSettings(accountId: string, settings: PrmSettings): Promise<void>;
  /**
   * PRM 2's methods (`PrmChannel/*`, `PrmHandle/*`, `PrmMessage/*`, `PrmSignal/*`,
   * `PrmPhotoSource/*`, `PrmPhotoPerson/*`, `PrmSuggestion/*`, `Prm/*`) in an
   * account with `prmChannels`; call ids are the positions. See prmChannels.ts.
   */
  prmCall(accountId: string, calls: NewsInvocation[]): Promise<[string, Record<string, unknown>][]>;
  /** A chat export (base64) for `Prm/importChat`; returns the blob id. */
  prmUpload(accountId: string, base64: string, mimeType: string): Promise<string>;
  /** What turns a card or entry id of the server into the app's (prepended) for an account. */
  prmContactPrefix(accountId: string): string;

  /**
   * Per mailbox on a UwUMail server, whether it makes masked addresses and keeps a profile
   * picture; other mailboxes and servers that can't be reached right now are left out.
   */
  serverAccountFeatures(): Promise<ServerAccountFeatures[]>;
  /**
   * The parcels of every mailbox, hidden ones or the others, last changed first. UwUMail servers
   * keep their own; for other mailboxes UwUMail finds them in new mail and keeps them here.
   */
  /** Per mailbox whether it has parcels; unreachable servers and shares are left out. */
  shipmentAccounts(): Promise<ShipmentAccount[]>;
  /** Per mailbox whether its DMARC/TLS reports go to the report overview (asked once per device). */
  reportAccounts(): Promise<ReportAccount[]>;
  setReportsSeparate(accountId: string, separate: boolean): Promise<void>;
  /** The reports of the last `days` days, of the mailboxes that collect them; reads up to 25 new ones per call. */
  reportOverview(days: number): Promise<ReportOverview>;
  /** Desktop: the report summary as a notification; false when quiet hours hold it back (or on a phone). */
  showReportDigest(title: string, body: string): Promise<boolean>;
  /** The sender groups in their order, with their rules and unread mail. */
  senderGroups(): Promise<SenderGroup[]>;
  /** Creates (empty id) or changes a group, rules included; a sender in another group moves here. */
  saveSenderGroup(group: SenderGroup): Promise<SenderGroup>;
  /** Its senders' mail is back in the inboxes. */
  deleteSenderGroup(id: string): Promise<void>;
  /** Puts an address or `@domain` in a group, out of any other one. */
  addGroupRule(groupId: string, rule: string): Promise<void>;
  removeGroupRule(groupId: string, rule: string): Promise<void>;
  shipments(hidden?: boolean): Promise<Shipment[]>;
  /** Adds one by hand; returns its id. */
  createShipment(input: ShipmentInput): Promise<string>;
  updateShipment(accountId: string, id: string, patch: ShipmentPatch): Promise<void>;
  /** Marks `status` at `at` by hand, or takes that mark back (`undo`). */
  markShipment(accountId: string, id: string, at: string, status: ShipmentStatus, undo: boolean): Promise<void>;
  /** Asks the server to ask the carrier now; null when it did, else why not. */
  refreshShipment(accountId: string, id: string): Promise<ShipmentRefusal | null>;
  /** Puts parcel `other` into `id`, or takes it back out (`undo`); UwUMail servers from 0.40.0. */
  mergeShipment(accountId: string, id: string, other: string, undo: boolean): Promise<void>;
  /** `ignoreSenders`: its server makes no parcels from the senders' mail any more. */
  deleteShipment(accountId: string, id: string, ignoreSenders?: boolean): Promise<void>;
  /** The senders whose mail makes no parcel, after taking `remove` off the list. */
  shipmentIgnored(accountId: string, remove?: string[]): Promise<IgnoredSender[]>;
  /** "Als Paket erkennen" for one mail; `learnSender` also counts the sender's later mail. */
  recognizeShipment(accountId: string, messageId: string, learnSender: boolean): Promise<ShipmentRecognition>;
  /** `forgetSender` when the recognition learned the sender. */
  undoRecognizeShipment(accountId: string, messageId: string, forgetSender: boolean): Promise<void>;
  /** The senders whose mail always counts as parcel mail, after taking `remove` off the list. */
  shipmentLearned(accountId: string, remove?: string[]): Promise<IgnoredSender[]>;
  /** Mailboxes whose UwUMail server keeps receipts (they come and go with its parcel switch). */
  receiptAccounts(): Promise<ReceiptAccount[]>;
  /** The receipts the filter names, of one mailbox or of all, newest first (trashed ones only with `trashed: true`). */
  receipts(filter: ReceiptFilter, accountId?: string): Promise<ReceiptList>;
  /** Marks it business, remembers its payee or takes it back from the trash. */
  updateReceipt(accountId: string, id: string, patch: ReceiptPatch): Promise<void>;
  /** Gone at once, or (business) into the trash: until when it waits there, null when gone. */
  deleteReceipt(accountId: string, id: string): Promise<string | null>;
  /** Saves a receipt's PDF where the user picks; false when they cancelled. */
  saveReceiptDocument(accountId: string, document: ReceiptDocument): Promise<boolean>;
  /** The receipt's PDF as a file the preview can show. */
  receiptDocument(accountId: string, document: ReceiptDocument): Promise<AttachmentContent>;
  /** Makes the CSV or ZIP on the server and saves it where the user picks; false when cancelled. */
  exportReceipts(accountId: string, input: ReceiptExportInput): Promise<boolean>;
  /** Mailboxes whose UwUMail server has a spam filter the person looks after (never shares). */
  spamAccounts(): Promise<SpamAccount[]>;
  /**
   * Runs spam filter JMAP methods (`SenderList/`; `SpamRule/`, `SpamSettings/` for admins) in one
   * request and hands back the raw responses, `["error", { type }]` included.
   */
  spamCall(accountId: string, calls: NewsInvocation[]): Promise<[string, Record<string, unknown>][]>;
  /** Mailboxes whose own UwUMail account has News (never shares). */
  newsAccounts(): Promise<NewsAccount[]>;
  /**
   * Runs News JMAP methods (`NewsSource/`, `NewsCollection/`, `NewsItem/` only) in one request and
   * hands back the raw responses, `["error", { type }]` included.
   */
  newsCall(accountId: string, calls: NewsInvocation[]): Promise<[string, Record<string, unknown>][]>;
  /** A News picture (`/jmap/image/…` of its server) as a `data:` URL. */
  newsImage(accountId: string, url: string): Promise<string>;
  /** Mailboxes whose own UwUMail account has Space (never shares), and the ones that can't be asked now. */
  spaceAccounts(): Promise<SpaceAccount[]>;
  /**
   * Runs Space JMAP methods (`SpaceNote/`, `Journal/`, `SpaceTask/`, `Space/capture` only) in one
   * request and hands back the raw responses, `["error", { type }]` included.
   */
  spaceCall(accountId: string, calls: NewsInvocation[]): Promise<[string, Record<string, unknown>][]>;
  /** Uploads a journal photo (base64, at most 15 MB) into the mailbox's account; returns its blob id. */
  spaceUpload(accountId: string, base64: string, mimeType: string): Promise<string>;
  /** A journal photo (its blob id from `photos`) as a `data:` URL. */
  spacePhoto(accountId: string, blobId: string): Promise<string>;
  /** The server's id of a mail of the mailbox (the app's message id) for a Space link; null when it has none. */
  spaceEmailId(accountId: string, messageId: string): Promise<string | null>;
  /**
   * The global shortcut and the tray entry for quick capture (desktop only); null takes both away,
   * "" keeps only the tray entry. Throws when the system won't give the shortcut.
   */
  setCaptureShortcut(shortcut: string | null): Promise<void>;
  /** Subscribes to the feeds of an OPML file (at most 2 MB), its bytes as base64 (`data`). */
  newsOpmlImport(accountId: string, data: string): Promise<{ created: number; failed: number }>;
  /** Saves the sources as OPML where the person picks; false when they cancelled. */
  newsOpmlExport(accountId: string): Promise<boolean>;
  /** Days items are kept (`newsRetentionDays`). */
  newsRetention(accountId: string): Promise<number>;
  setNewsRetention(accountId: string, days: number): Promise<void>;
  /** The conversation and message a newsletter's server mail is here; null when not (yet) synced. */
  newsEmail(accountId: string, emailId: string): Promise<{ threadId: string; messageId: string } | null>;
  /** Every masked address of the mailbox, deleted ones included, newest first. */
  maskedAddresses(accountId: string): Promise<MaskedAddress[]>;
  /** Makes one by hand; it is `enabled` at once. */
  createMaskedAddress(accountId: string, input: MaskedAddressInput): Promise<MaskedAddress>;
  updateMaskedAddress(accountId: string, id: string, patch: MaskedAddressPatch): Promise<void>;
  profilePicture(accountId: string): Promise<ProfilePicture>;
  /** Stores a new picture (already cropped) or removes it with null; returns it after the change. */
  setProfilePicture(accountId: string, picture: Blob | null): Promise<ProfilePicture>;
  updateProfilePicture(accountId: string, patch: ProfilePicturePatch): Promise<void>;
  /** The mailbox's link with UwUDocs (only where `ServerAccountFeatures.uwudocs`). */
  uwudocsStatus(accountId: string): Promise<UwuDocsStatus>;
  /** Links with a pairing code, changes the address or automatic receipts, or disconnects. */
  setUwudocs(accountId: string, patch: UwuDocsPatch): Promise<UwuDocsStatus>;
  /**
   * Files the mail, or one of its attachments (the app's id, or `blobId` the server's as receipts
   * name their PDFs), in UwUDocs through its server. Already there: `already_filed` unless `again`.
   */
  sendToUwudocs(
    messageId: string,
    attachmentId?: string,
    options?: { blobId?: string; again?: boolean },
  ): Promise<void>;
  /** Every mailbox linked with UwUDocs, with its documents where this device is logged in there. */
  uwudocsLibraries(): Promise<UwuDocsLibrary[]>;
  /** Logs in at the mailbox's UwUDocs; only the session is kept (keychain), never the password. */
  uwudocsLogin(accountId: string, name: string, password: string): Promise<void>;
  uwudocsLogout(accountId: string): Promise<void>;
  /** A UwUDocs document as a file the preview can show. */
  uwudocsDocument(accountId: string, document: UwuDocsDocument): Promise<AttachmentContent>;
  /** Saves a UwUDocs document where the user picks; false when they cancelled. */
  saveUwudocsDocument(accountId: string, document: UwuDocsDocument): Promise<boolean>;
  /** Deletes it in UwUDocs, for good. */
  deleteUwudocsDocument(accountId: string, id: string): Promise<void>;
  /** Puts it into these areas by hand; null sorts it automatically again. */
  setUwudocsArea(accountId: string, id: string, areas: string[] | null): Promise<void>;
  /** The mailbox's own deleted mail in its server's backups, newest first (up to 200). */
  searchBackups(accountId: string, filter: BackupFilter): Promise<BackupSearch>;
  /** Up to 10 mails from the backups with their text. */
  previewBackupMail(accountId: string, ids: string[]): Promise<BackupPreview[]>;
  /** Takes up to 50 mails back into "Restored <date>"; the mailbox syncs afterwards. */
  restoreBackupMail(accountId: string, ids: string[]): Promise<BackupRestoreOutcome>;

  listFolders(accountId?: string): Promise<Folder[]>;
  /** A new folder below `parentId`, or at the top of the mailbox (the only one when `accountId` is left out). Returns its id. */
  createFolder(input: { accountId?: string; name: string; parentId: string | null }): Promise<string>;
  /** System folders keep their names. */
  renameFolder(folderId: string, name: string): Promise<void>;
  /** Moves its mail into the trash first; refuses while folders are inside. */
  deleteFolder(folderId: string): Promise<void>;
  /** Trash and junk only: deletes everything in it for good. Returns how many messages went. */
  emptyFolder(folderId: string): Promise<number>;
  listThreads(query: ThreadQuery): Promise<ThreadPage>;
  getThread(threadId: string, conversations: boolean): Promise<ThreadDetail>;

  setFlags(messageIds: string[], change: FlagChange): Promise<void>;
  /**
   * Marks every unread mail of a view or mailbox as read, on the servers too; read-only shared
   * mailboxes stay as they are. Returns the marked ids, for undoing.
   */
  markAllRead(scope: MarkReadScope): Promise<string[]>;
  /** These return what moved and from where, for undoing. Mail already in that folder stays and isn't returned. */
  archive(messageIds: string[]): Promise<MovedMessage[]>;
  trash(messageIds: string[]): Promise<MovedMessage[]>;
  /** Deletes mail in the trash for good, on the server too; mail elsewhere stays. Returns how many went. */
  deleteForever(messageIds: string[]): Promise<number>;
  /** Into another folder of the same mailbox. */
  moveMessages(messageIds: string[], folderId: string): Promise<MovedMessage[]>;
  /**
   * Snooze: into the mailbox's "Snoozed" folder, made when missing. Refused for mail without a
   * Message-ID. When it comes back is kept in the settings (`snooze:<id>`).
   */
  snoozeMessages(messageIds: string[]): Promise<SnoozedMessage[]>;
  /**
   * Brings snoozed mail back, unread: the mail with this Message-ID in the Snoozed folder moves
   * to `folderId` (the inbox for null or a folder that's gone).
   */
  unsnooze(accountId: string, headerId: string, folderId: string | null): Promise<UnsnoozeOutcome>;
  /** Thread id and Message-ID of the mail in a folder, for "Snoozed until …" on its rows. */
  folderHeaderIds(folderId: string): Promise<[string, string][]>;
  /** Spam goes into the junk folder; not spam back to the inbox. */
  markSpam(messageIds: string[], spam: boolean): Promise<MovedMessage[]>;
  /** The app's own blocked senders, then what each account keeps on its UwUMail server. New mail from them goes to junk. */
  blockedSenders(): Promise<BlockedSender[]>;
  /**
   * One click or a mail where possible; otherwise the page to open. A refused one click comes back
   * as `oneClickFailed`; `{ oneClick: false }` then takes the other way.
   */
  unsubscribe(messageId: string, options?: { oneClick?: boolean }): Promise<UnsubscribeOutcome>;
  /** Inbox mail from an address, e.g. a newsletter's earlier issues. */
  inboxMessagesFrom(email: string): Promise<string[]>;
  /** Blocks on the account's UwUMail server where there is one, otherwise in this app. */
  blockSender(entry: string, accountId?: string): Promise<BlockedSender>;
  unblockSender(sender: BlockedSender): Promise<void>;
  send(message: OutgoingMessage): Promise<void>;
  /** Sends after `delaySeconds` unless `cancelSend` comes first; the result arrives as send:done or send:failed. */
  queueSend(message: OutgoingMessage, delaySeconds: number): Promise<QueuedSend>;
  /** Takes a queued mail back and returns it for the composer. */
  cancelSend(sendId: string): Promise<OutgoingMessage>;
  /** Where this mailbox's mail sent later waits (its UwUMail server or this device) and how far ahead it may go. */
  sendLaterInfo(accountId: string): Promise<SendLaterInfo>;
  /** Sends at `sendAt` (ISO 8601): held by the UwUMail server, or in this device's outbox for every other mailbox. */
  sendLater(message: OutgoingMessage, sendAt: string): Promise<ScheduledReceipt>;
  /** Mail waiting for its time, soonest first. */
  scheduledSends(): Promise<ScheduledSend[]>;
  rescheduleSend(scheduled: ScheduledRef, sendAt: string): Promise<void>;
  sendScheduledNow(scheduled: ScheduledRef): Promise<void>;
  /** Stops it without opening it: it is a draft in Drafts again. */
  stopScheduled(scheduled: ScheduledRef): Promise<void>;
  /** Stops it and returns it for the composer, which saves it as a draft. */
  editScheduled(scheduled: ScheduledRef): Promise<OutgoingMessage>;
  /** Saves into the account's Drafts folder, replacing the draft's earlier version. */
  saveDraft(draft: OutgoingMessage): Promise<DraftSaveResult>;
  deleteDraft(accountId: string, draftKey: string): Promise<void>;
  openDraft(messageId: string): Promise<DraftContent>;
  /** A message's files as attachments for a new mail, e.g. a forward. */
  messageAttachments(messageId: string): Promise<OutgoingAttachment[]>;

  /** Recipient suggestions: people from the address books first, then addresses learned from mail. */
  searchContacts(query: string): Promise<Contact[]>;

  /** Downloads the attachment on first use. */
  getAttachment(attachmentId: string): Promise<AttachmentContent>;
  /**
   * Opens it in the default app. For files that can run programs the engine
   * asks in a native dialog first; resolves to false when the user declines.
   */
  openAttachment(attachmentId: string): Promise<boolean>;
  /** Asks where to save it in a native dialog. Resolves to false when the user cancels. */
  saveAttachment(attachmentId: string): Promise<boolean>;
  /** The whole mail as an .eml file, where the user picks. False when cancelled. */
  saveMessage(messageId: string): Promise<boolean>;

  /**
   * The picture for an address, looked up per address: with a UwUMail server a person's photo
   * first, then a company's brand logo or website icon. Null when there is none.
   */
  getSenderPicture(email: string, lookup?: SenderPictureLookup): Promise<SenderPicture | null>;
  clearSenderPictures(): Promise<void>;
  /** A remote image of a mail, for dark mode to recolor; null where the page has to do without. */
  fetchMailImage(url: string): Promise<Blob | null>;
  /**
   * Where a mail's remote pictures load from, so their senders never see this device: the app
   * fetches them, through the account's UwUMail server or the privacy proxy. Null where there is
   * no app to do that (the demo); the pictures then load directly.
   */
  imageProxy(accountId: string): ImageProxy | null;
  /**
   * Finds out the sizes of a mail's remote pictures before they load, so each waits in its place
   * (see remotePictures.ts): the account's UwUMail server tells them, for other mailboxes the app
   * reads them from the pictures it fetches, and keeps those for the reader. Null where there is
   * nothing to ask; the pictures then load as they come.
   */
  imageSizes(accountId: string): ImageSizeProbe | null;
  /**
   * What the account's UwUMail server says about tracking pixels (its default, whether the admin
   * enforces it, the admin's own patterns). Null for every other account: the built-in list then.
   */
  trackerPolicy(accountId: string): Promise<TrackerPolicy | null>;
  /** The proxy remote pictures, sender pictures and one-click unsubscribes take; empty for none. */
  setPrivacyProxy(proxy: string): Promise<void>;
  /**
   * The text in a mail's pictures, e.g. for dates on a poster: a UwUMail account's server reads
   * them (`Email/imageText`), other mailboxes the system's OCR (macOS, iOS, Windows, Android;
   * `unavailable` on Linux). Remote pictures are only read when `remote` is true, which the reader
   * passes only once they may load.
   */
  imageText(messageId: string, remote: boolean): Promise<ImageTextResult>;
  /**
   * The sign-in codes and links still valid that the servers found in recent mail
   * (`urn:uwumail:jmap:verification`), newest first, across accounts. Empty for mailboxes
   * whose server doesn't find them; the app never looks for codes itself.
   */
  verificationCodes(): Promise<VerificationCode[]>;
  /**
   * The approvals AI assistants wait for, and those of the last 7 days, of every mailbox whose
   * UwUMail server has them (`urn:uwumail:jmap:mcp`), newest first. Empty everywhere else.
   */
  mcpApprovals(): Promise<McpApproval[]>;
  /** One approval, read again from its server. */
  mcpApproval(accountId: string, approvalId: string): Promise<McpApproval>;
  /** Approves (sends, deletes, …) or declines a pending approval; says what became of it. */
  decideMcpApproval(accountId: string, approvalId: string, approve: boolean): Promise<McpApproval>;
  /** Who wrote a draft, when an AI assistant did (`$aiDraft`); null for the person's own. */
  aiDraft(messageId: string): Promise<AiDraft | null>;
  /**
   * Per feature whether the AI assistant can do it now for this mailbox: its UwUMail server's
   * (`urn:uwumail:jmap:assist`) or the providers set up on this device. Null without an assistant,
   * and everything about it stays hidden.
   */
  assistFeatures(accountId: string): Promise<AssistFeatures | null>;
  /**
   * Appointments, deadlines and trips the assistant reads out of a mail, for "add to calendar".
   * With `includeImages` the text in its pictures is read too (where that works).
   */
  extractEvents(messageId: string, includeImages: boolean): Promise<AssistEventsResult>;
  /**
   * Where the assistant's settings live: one scope per UwUMail account whose server has the
   * assistant, and `"device"` (the providers set up on this device) for every other mailbox, when
   * there is one. Empty without mailboxes.
   */
  assistScopes(): Promise<AssistScope[]>;
  /** A server scope: the server's providers the person may use, then their own. The device: its own. */
  assistProviders(scope: string): Promise<AssistProvider[]>;
  /** Adds an own provider. Throws an `AssistError` (`forbidden`, `overQuota`, `invalidProperties`). */
  createAssistProvider(scope: string, input: AssistProviderInput): Promise<AssistProvider>;
  updateAssistProvider(scope: string, id: string, patch: AssistProviderInput): Promise<void>;
  deleteAssistProvider(scope: string, id: string): Promise<void>;
  /** Asks the provider for its models; doubles as a test of the key. */
  assistModels(scope: string, providerId: string): Promise<AssistModels>;
  /** The models at an Ollama or OpenAI-compatible address not saved yet (this device's scope only). */
  assistProbeModels(input: AssistProbeInput): Promise<AssistModels>;
  /** Ollama and LM Studio running on this computer, with their installed models. */
  assistLocalModels(): Promise<LocalModelServer[]>;
  /**
   * What a call to the assistant would take, for the tooltip on its button. `args` are what the
   * call itself gets (the app's ids); `accountId` the draft's or the mail's mailbox. Null when the
   * mailbox's UwUMail server is too old to say. `currency` (ISO 4217, EUR when left out) is what the
   * cost is given in.
   */
  assistEstimate(
    accountId: string,
    method: AssistEstimateMethod,
    args: Record<string, unknown>,
    currency?: string,
  ): Promise<AssistEstimate | null>;
  /** Starts the device-code sign-in of a server scope's `chatgpt` provider (experimental; not on this device). */
  chatgptLogin(scope: string, providerId: string): Promise<ChatgptLogin>;
  /** Whether that sign-in went through; ask every `interval` seconds while `pending`. */
  chatgptPoll(scope: string, providerId: string): Promise<ChatgptPoll>;
  assistSettings(scope: string): Promise<AssistSettings>;
  updateAssistSettings(scope: string, patch: AssistSettingsPatch): Promise<void>;
  /** What was used: per day (UTC) and feature, and today per provider with its limits; costs in `currency`. */
  assistUsage(scope: string, days?: number, currency?: string): Promise<AssistUsage>;
  assistLabels(scope: string): Promise<AssistLabel[]>;
  createAssistLabel(scope: string, input: AssistLabelInput): Promise<AssistLabel>;
  updateAssistLabel(scope: string, id: string, patch: AssistLabelPatch): Promise<void>;
  /** Also takes its keyword off every mail (on the server; on this device off the mail it labelled). */
  deleteAssistLabel(scope: string, id: string): Promise<void>;
  /** Makes a deleted base label again (the existing one when it is there). */
  restoreBaseLabel(scope: string, base: LabelBase, auto?: boolean): Promise<AssistLabel>;
  /**
   * Which labels one called `name` with `description` would overlap with; `id` is the label being
   * changed. Changes nothing; an older server without the check says none.
   */
  checkLabelOverlap(scope: string, name: string, description: string, id?: string): Promise<LabelOverlap[]>;
  /** Labels the model set, newest first: for these mails (message ids), or the latest. */
  assistLabelLog(scope: string, messageIds: string[] | null, limit?: number): Promise<AssistLabelLogEntry[]>;
  /** Takes labels the model set off again, by log entry. */
  undoAssistLabels(scope: string, logIds: string[]): Promise<void>;
  /**
   * "Label again": the model judges every label for one mail (also those on it) and, when none
   * fits, proposes up to two new ones. Changes nothing; the page applies what the person ticks.
   */
  suggestLabels(messageId: string, language?: string, suggestNew?: boolean): Promise<AssistLabelSuggestion>;
  /** Asks the model now for these mails (at most 20); label ids per message id. */
  applyAssistLabels(messageIds: string[]): Promise<Record<string, string[]>>;
  /** The newest mails of the scope's inboxes (for labelling mail that came before auto-labels). */
  recentInboxIds(scope: string, limit: number): Promise<string[]>;
  /**
   * Writes or rewrites a text for a draft of `accountId`; nothing goes into the draft. With
   * handlers the text arrives in pieces while the model writes it; the whole answer at the end.
   * `request.replyToEmailId` is a message id.
   */
  assistCompose(
    accountId: string,
    request: AssistComposeRequest,
    handlers?: AssistStreamHandlers,
  ): Promise<AssistComposeResult>;
  /** Summarizes a mail or a conversation (message or thread id), streaming like `assistCompose`. */
  assistSummarize(request: AssistSummarizeRequest, handlers?: AssistStreamHandlers): Promise<AssistSummary>;
  /** A second opinion on a mail, with what is known about it and its sender. */
  assistSpamCheck(messageId: string, language?: string): Promise<AssistSpamCheck>;
  /**
   * Where `feature` would send mail for a scope (`"device"` or a UwUMail account id) and whether the
   * person agreed already; null while it stays on this device. For asking before something that
   * sends by itself is switched on.
   */
  assistDestination(scope: string, feature: AssistFeature): Promise<AiDestinationState | null>;
  /** Every consent given to send mail to a provider or server, for the settings. */
  assistConsents(): Promise<AiConsent[]>;
  /**
   * The person agreed to send mail to `destination` as the question showed it (`host`). Throws when
   * it changed since; then ask again.
   */
  grantAssistConsent(destination: string, host: string): Promise<void>;
  /** Takes a consent back; nothing more goes there from now on. */
  revokeAssistConsent(destination: string): Promise<void>;
  /**
   * Sets (true) or takes off (false) own keywords, e.g. labels by hand. IMAP servers that don't
   * keep own keywords refuse with `not_supported`.
   */
  setKeywords(messageIds: string[], keywords: Record<string, boolean>): Promise<void>;
  /** Assigns mail to someone (`zugewiesen:<name>`, lib/assignment.ts) or to no one; other assignments come off. */
  setAssignee(messageIds: string[], keyword: string | null): Promise<void>;
  /** Marks mail done (`erledigt`), or open again. */
  setDone(messageIds: string[], done: boolean): Promise<void>;
  /** Per label, how much mail outside trash and junk carries it, and how much of that is unread. */
  labelCounts(labels: LabelRef[]): Promise<LabelCount[]>;
  /** Main domain of a company address (`news.shop.example` → `shop.example`); null for mail providers. */
  companyDomain(email: string): Promise<string | null>;

  /** Whether closing the window keeps UwUMail running in the tray. */
  setRunInBackground(enabled: boolean): Promise<void>;
  /**
   * How new-mail notifications read: sender and subject, or only that new mail came (`newMail`
   * and `hidden` are those texts in the page's language). The app lock hides them too.
   */
  setNotificationPrefs(prefs: {
    showContent: boolean;
    newMail: string;
    hidden: string;
    /** Several unseen mails in one notification, `{n}` for how many. */
    many: string;
    /** Accounts (ids) whose new mail doesn't notify. */
    mutedAccounts: string[];
    /** When nothing notifies; null for never. */
    quietHours: { from: string; to: string; days: number[] } | null;
    /** Mails with a sign-in code: titles (`{sender}` for who sent it) and the copy button. */
    codeTitle?: string;
    linkTitle?: string;
    copyCode?: string;
    /** The lock screen shows the code itself, not only where it is from. */
    codeOnLockScreen?: boolean;
    /** Parcels today, delivered and ready for pickup ring (default on), with these titles. */
    shipments?: boolean;
    outForDelivery?: string;
    delivered?: string;
    readyForPickup?: string;
    /** New items of News sources and collections that notify (default on); `{n}` and `{title}` filled in. */
    news?: boolean;
    newsTitle?: string;
    /** The same without a name (a notification for several sources); `{n}` filled in. */
    newsCount?: string;
    /** An AI assistant's approval request: title, text without content, and the buttons. */
    approvalTitle?: string;
    approvalHidden?: string;
    approvalLook?: string;
    approvalReject?: string;
    /** The title of a Space task's reminder. */
    reminderTitle?: string;
    /** The evening review: its title, and its text with `{done}` and `{left}`. */
    reviewTitle?: string;
    reviewBody?: string;
    /** December's year review offer: its title, and its text with `{year}`. */
    yearReviewTitle?: string;
    yearReviewBody?: string;
  }): Promise<void>;
  /** The mailto: link UwUMail was opened with, handed out once. */
  takeMailto(): Promise<MailtoDraft | null>;

  setUpdateChannel(channel: "stable" | "beta"): Promise<void>;
  /** Whether UwUMail looks for new versions by itself. */
  setUpdateChecks(enabled: boolean): Promise<void>;
  /** A downloaded update waiting for a restart. */
  updateStatus(): Promise<UpdateInfo | null>;
  /** Looks for a new version and downloads it; null when UwUMail is up to date. */
  checkForUpdates(): Promise<UpdateInfo | null>;
  /** Restarts into the waiting update. */
  installUpdate(): Promise<void>;
  /** Where this copy came from: "store" gets new versions from its store, never from UwUMail. */
  distribution(): Promise<Distribution>;
  /** macOS: default mail app and opening at login; null elsewhere. */
  macIntegration(): Promise<MacIntegration | null>;
  macMakeDefaultMail(): Promise<MacIntegration | null>;
  macSetLoginItem(enabled: boolean): Promise<MacIntegration | null>;

  subscribe(listener: (event: BackendEvent) => void): () => void;
}

export type Distribution = "store" | "direct";

export interface MacIntegration {
  /** UwUMail opens mailto: links. */
  defaultMail: boolean;
  /** Opening at login, where UwUMail manages it itself (the App Store build); null otherwise. */
  loginItem: "on" | "off" | "approval" | null;
}

let instance: Backend | null = null;

export function isTauri(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export async function loadBackend(): Promise<Backend> {
  if (instance) return instance;
  if (isTauri()) {
    const { TauriBackend } = await import("./tauri");
    instance = new TauriBackend();
  } else {
    const { DemoBackend } = await import("./demo");
    instance = new DemoBackend();
  }
  return instance;
}

export function backend(): Backend {
  if (!instance) throw new Error("Backend not loaded yet. Call loadBackend() first.");
  return instance;
}
