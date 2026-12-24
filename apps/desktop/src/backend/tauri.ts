import { Channel, convertFileSrc, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { i18n } from "@/i18n";
import {
  AssistError,
  BackendError,
  type Backend,
  type BackendErrorCode,
  type Distribution,
  type MacIntegration,
} from "./backend";
import {
  answerOf,
  assistSettingsUpdate,
  baseLabelCreate,
  labelCreate,
  labelUpdate,
  providerCreate,
  providerUpdate,
  toAppliedLabels,
  toLabelSuggestion,
  toAssistFeaturesOrNull,
  toAssistLabel,
  toAssistLabels,
  toAssistEstimate,
  toAssistModels,
  toAssistProvider,
  toAssistProviders,
  toAssistScopes,
  toAssistSettings,
  toChatgptLogin,
  toChatgptPoll,
  toComposeText,
  toEvents,
  toLabelLog,
  toLabelOverlaps,
  OVERLAP_LIMITS,
  toSpamCheck,
  toSummaryText,
  toUsage,
  type Raw,
  toLocalModelServers,
} from "./assistConvert";
import type {
  VerificationCode,
  AiDraft,
  McpApproval,
  AccountDomainSignatures,
  AccountVacation,
  Vacation,
  LabelCount,
  LabelRef,
  BlockedSender,
  Account,
  SharedSearchResult,
  AddressBookInfo,
  AiConsent,
  AiDestination,
  AiDestinationState,
  AssistFeature,
  AssistComposeRequest,
  AssistComposeResult,
  AssistEstimateMethod,
  AssistProbeInput,
  AssistEventsResult,
  AssistLabelInput,
  AssistLabelPatch,
  LabelBase,
  AssistProviderInput,
  AssistSettingsPatch,
  AssistStreamEvent,
  AssistStreamHandlers,
  AssistSummarizeRequest,
  AssistSummary,
  AttachmentContent,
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
  ContactMail,
  ContactPrivate,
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
  RemoteImageSize,
  MailtoDraft,
  MaskedAddress,
  MaskedAddressInput,
  MaskedAddressPatch,
  Person,
  ProfilePicture,
  ProfilePicturePatch,
  UwuDocsDocument,
  UwuDocsLibrary,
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
  MovedMessage,
  SnoozedMessage,
  UnsnoozeOutcome,
  NewAccount,
  OutgoingMessage,
  Protocol,
  QueuedSend,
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
  UnsubscribeOutcome,
  UpdateInfo,
  NewsAccount,
  SpaceAccount,
  SpamAccount,
  NewsInvocation,
} from "./types";
import type { ImageProxy } from "@/lib/remoteImages";
import type { TrackerPolicy } from "@/features/mail/trackers";
import { cardFromInput, patchFromInput, toContactRecord, type JmapCard } from "./contacts";
import { entryCreate, entryPatch, toContactEntry } from "./prm";
import type { SaveOutcome } from "@/lib/settingsSyncQueue";
import type { DomainSignatureChange, SignatureText } from "@/lib/domainSignatures";
import { foreignHtml } from "@/lib/safeHtml";
import { overviewFrom } from "./jmap/domainSignatures";
import { blobToDataUrl, companyLogoFrom } from "./pictureBlobs";

/** Where the app hands out a mail's remote pictures (`uwuimg:` in Rust), spelled for this platform. */
let picturesBase: string | null = null;
function pictures(): string {
  picturesBase ??= convertFileSrc("picture", "uwuimg");
  return picturesBase;
}

/** Numbers the page's picture size probes, so one can be stopped. */
let nextProbe = 0;

interface EngineError {
  code: BackendErrorCode;
  message: string;
  /** A refusal of the AI assistant, with the type its server (or this device) gave it. */
  assist?: { type?: unknown; retryAfter?: unknown; properties?: unknown; consent?: unknown } | null;
}

/** A destination of the assistant as the engine names it, checked field by field; null when it isn't one. */
export function toAiDestination(raw: unknown): AiDestination | null {
  if (typeof raw !== "object" || raw === null) return null;
  const value = raw as Record<string, unknown>;
  const { destination, kind, name, host } = value;
  if (typeof destination !== "string" || typeof kind !== "string" || typeof name !== "string") return null;
  if (typeof host !== "string") return null;
  return { destination, kind, name, host };
}

function isEngineError(value: unknown): value is EngineError {
  return typeof value === "object" && value !== null && "code" in value && "message" in value;
}

/** The engine's error as the page's: an `AssistError` where the assistant refused, else a `BackendError`. */
export function engineError(error: unknown): BackendError {
  if (!isEngineError(error)) return new BackendError("internal", String(error));
  const assist = error.assist;
  if (assist && typeof assist.type === "string") {
    const retryAfter =
      typeof assist.retryAfter === "number" && Number.isFinite(assist.retryAfter) ? assist.retryAfter : null;
    const properties = Array.isArray(assist.properties)
      ? assist.properties.filter((property): property is string => typeof property === "string")
      : [];
    const consent = toAiDestination(assist.consent);
    return new AssistError(assist.type, error.message || null, { retryAfter, properties, consent });
  }
  return new BackendError(error.code, error.message);
}

/** An account's signatures per domain as the engine hands them on, checked field by field. */
function accountSignaturesFrom(raw: { accountId: string; overview: unknown }): AccountDomainSignatures {
  const overview =
    raw.overview && typeof raw.overview === "object" && !Array.isArray(raw.overview)
      ? (raw.overview as Record<string, unknown>)
      : {};
  return { accountId: String(raw.accountId), overview: overviewFrom(overview) };
}
/** The app's language, for the names of base labels this device makes. */
const uiLanguage = (): "de" | "en" => (i18n.language?.toLowerCase().startsWith("de") ? "de" : "en");

/** Only what names a scheduled mail goes to the engine, not the whole list entry. */
function scheduledRef({ id, accountId, kind }: ScheduledRef): ScheduledRef {
  return { id, accountId, kind };
}

async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(command, args);
  } catch (error) {
    throw engineError(error);
  }
}

function aborted(): DOMException {
  return new DOMException("Aborted", "AbortError");
}

/**
 * A command of the assistant that can stream (`assist_compose`, `assist_summarize`): with handlers
 * the text comes in pieces through a Tauri channel while the model writes, and aborting asks the
 * engine to stop it (`assist_cancel`) and rejects at once with an `AbortError`, as a fetch does.
 * Without handlers the channel stays quiet and only the whole answer comes.
 */
export async function streamCall(
  command: string,
  args: Record<string, unknown>,
  handlers?: AssistStreamHandlers,
): Promise<unknown> {
  const signal = handlers?.signal;
  if (signal?.aborted) throw aborted();
  const streaming = handlers !== undefined && (handlers.onDelta !== undefined || handlers.onSubject !== undefined);
  const streamId = streaming ? crypto.randomUUID() : null;
  let done = false;
  const onEvent = new Channel<AssistStreamEvent>();
  onEvent.onmessage = (event) => {
    if (done || signal?.aborted) return;
    if (event.kind === "subject" && typeof event.subject === "string") handlers?.onSubject?.(event.subject);
    else if (event.kind === "delta" && typeof event.text === "string") handlers?.onDelta?.(event.text);
  };
  const answer = call<unknown>(command, { ...args, streamId, onEvent });
  if (!signal) return answer;
  return new Promise((resolve, reject) => {
    const onAbort = () => {
      if (done) return;
      done = true;
      if (streamId) void call<void>("assist_cancel", { streamId }).catch(() => undefined);
      reject(aborted());
    };
    signal.addEventListener("abort", onAbort, { once: true });
    answer.then(
      (value) => {
        signal.removeEventListener("abort", onAbort);
        if (done) return;
        done = true;
        resolve(value);
      },
      (error: unknown) => {
        signal.removeEventListener("abort", onAbort);
        if (done) return;
        done = true;
        reject(error);
      },
    );
  });
}

const EVENT_NAMES = [
  "mail:changed",
  "mail:received",
  "account:status",
  "accounts:changed",
  "send:done",
  "send:failed",
  "scheduled:changed",
  "compose:mailto",
  "settings:changed",
  "calendar:changed",
  "contacts:changed",
  "update:ready",
  "assist:changed",
  "shipments:changed",
  "news:changed",
  "space:changed",
  "space:capture",
  "receipts:changed",
  "approvals:changed",
] as const;

export class TauriBackend implements Backend {
  readonly kind = "tauri";
  /** One question to the servers at a time, however many parts of the page ask. */
  private askingRuleAccounts: Promise<string[]> | null = null;

  listAccounts() {
    return call<Account[]>("list_accounts");
  }

  listIdentities() {
    return call<Identity[]>("list_identities");
  }

  addIdentity(accountId: string, email: string, name: string) {
    return call<Identity>("add_identity", { accountId, email, name });
  }

  renameIdentity(identityId: string, name: string) {
    return call<void>("rename_identity", { identityId, name });
  }

  removeIdentity(identityId: string) {
    return call<void>("remove_identity", { identityId });
  }

  listSignatures() {
    return call<Signature[]>("list_signatures");
  }

  saveSignature(signature: Signature) {
    return call<Signature>("save_signature", { signature });
  }

  deleteSignature(signatureId: string) {
    return call<void>("delete_signature", { signatureId });
  }

  putSyncedSignature(signature: Signature) {
    return call<Signature>("put_synced_signature", { signature });
  }

  async domainSignatures() {
    const found = await call<{ accountId: string; overview: unknown }[]>("domain_signatures");
    return found.map(accountSignaturesFrom);
  }

  vacations() {
    return call<AccountVacation[]>("vacations");
  }

  saveVacation(accountId: string, vacation: Vacation) {
    return call<AccountVacation>("save_vacation", { accountId, vacation });
  }

  async saveDomainSignatures(accountId: string, change: DomainSignatureChange) {
    const clean = (signature: SignatureText | null) =>
      signature && { text: signature.text, html: signature.html.trim() ? foreignHtml(signature.html) : "" };
    const mapped = (entries: Record<string, SignatureText | null> | undefined) =>
      Object.fromEntries(Object.entries(entries ?? {}).map(([key, signature]) => [key, clean(signature)]));
    const saved = await call<{ accountId: string; overview: unknown }>("save_domain_signatures", {
      accountId,
      change: {
        domains: mapped(change.domains),
        identities: mapped(change.identities),
        // Two devices must not overwrite each other unseen (webmail review WF-3).
        ...(change.ifInState !== undefined ? { ifInState: change.ifInState } : {}),
      },
    });
    return accountSignaturesFrom(saved);
  }

  settingsSyncAccounts() {
    return call<string[]>("settings_sync_accounts");
  }

  loadUserSettings(accountId: string) {
    return call<{ state: string; values: Record<string, unknown> }>("load_user_settings", { accountId });
  }

  async saveUserSettings(accountId: string, patch: Record<string, unknown>, ifInState?: string) {
    const saved = await call<{ ok: boolean; state?: string; type?: string; properties?: string[] }>(
      "save_user_settings",
      { accountId, changes: patch, ifInState: ifInState ?? null },
    );
    const outcome: SaveOutcome = saved.ok
      ? { ok: true, ...(saved.state ? { state: saved.state } : {}) }
      : { ok: false, type: saved.type ?? "serverFail", ...(saved.properties ? { properties: saved.properties } : {}) };
    return outcome;
  }

  ruleAccounts() {
    this.askingRuleAccounts ??= call<string[]>("rule_accounts").finally(() => {
      this.askingRuleAccounts = null;
    });
    return this.askingRuleAccounts;
  }

  async mailRulesAvailable(accountId?: string) {
    const accounts = await this.ruleAccounts();
    return accountId ? accounts.includes(accountId) : accounts.length > 0;
  }

  mailRules(accountId?: string) {
    return call<{ script: string | null; active: boolean; otherActive?: string | null }>("mail_rules", {
      accountId: accountId ?? null,
    });
  }

  saveMailRules(script: string, accountId?: string) {
    return call<void>("save_mail_rules", { script, accountId: accountId ?? null });
  }

  validateMailRules(script: string, accountId?: string) {
    return call<string | null>("validate_mail_rules", { script, accountId: accountId ?? null });
  }

  discoverSettings(email: string) {
    return call<DiscoveredSettings>("discover_settings", { email });
  }

  microsoftAdminConsentUrl(email: string) {
    return call<string>("microsoft_admin_consent_url", { email });
  }

  addAccount(account: NewAccount) {
    return call<Account>("add_account", { account });
  }

  removeAccount(accountId: string, options?: { keepShared?: boolean }) {
    return call<void>("remove_account", { accountId, keepShared: options?.keepShared ?? false });
  }

  findSharedMailboxes(accountId: string) {
    return call<SharedSearchResult>("find_shared_mailboxes", { accountId });
  }

  addSharedMailbox(accountId: string, email: string, displayName?: string) {
    return call<Account>("add_shared_mailbox", { accountId, email, displayName: displayName ?? null });
  }

  signInAgain(accountId: string) {
    return call<Account>("sign_in_again", { accountId });
  }

  setAccountProtocol(accountId: string, protocol: Protocol) {
    return call<Account>("set_account_protocol", { accountId, protocol });
  }

  renameAccount(accountId: string, name: string) {
    return call<void>("rename_account", { accountId, name });
  }

  deviceName() {
    return call<string | null>("device_name");
  }

  uwumailLoginAvailable(accountId: string) {
    return call<boolean>("uwumail_login_available", { accountId });
  }

  uwumailSignInAgain(accountId: string, name: string) {
    return call<Account>("uwumail_sign_in_again", { accountId, name });
  }

  syncNow(accountId?: string) {
    return call<void>("sync_now", { accountId: accountId ?? null });
  }

  listFolders(accountId?: string) {
    return call<Folder[]>("list_folders", { accountId: accountId ?? null });
  }

  /**
   * Without searching for CalDAV servers, which asks the mail domain's website: an account only that
   * search could answer for counts until the calendar is opened and it runs.
   */
  async calendarsAvailable() {
    const accounts = await call<CalendarAccount[]>("calendar_accounts", { look: false });
    return (
      accounts.some((account) => account.source !== null || !account.checked || account.needsSignIn === true) ||
      // Invitations answered in a mailbox without a calendar are kept on this device.
      (await call<boolean>("has_local_invitations"))
    );
  }

  calendars() {
    return call<CalendarInfo[]>("list_calendars");
  }

  calendarAccounts() {
    return call<CalendarAccount[]>("calendar_accounts", { look: true });
  }

  setCalDavUrl(accountId: string, url: string | null) {
    return call<void>("set_caldav_url", { accountId, url });
  }

  createCalendar(input: { accountId?: string; name: string; color: string | null }) {
    return call<CalendarInfo>("create_calendar", {
      input: { accountId: input.accountId ?? null, name: input.name, color: input.color },
    });
  }

  updateCalendar(id: string, patch: { name?: string; color?: string | null; isVisible?: boolean }) {
    return call<void>("update_calendar", { calendarId: id, patch });
  }

  deleteCalendar(id: string) {
    return call<void>("delete_calendar", { calendarId: id });
  }

  setDefaultCalendar(id: string) {
    return call<void>("set_default_calendar", { calendarId: id });
  }

  calendarPeople(accountId: string) {
    return call<Person[]>("calendar_people", { accountId });
  }

  shareCalendar(calendarId: string, personId: string, level: ShareLevel | null) {
    return call<void>("share_calendar", { calendarId, personId, level });
  }

  calendarEvents(from: string, to: string, timeZone: string) {
    return call<CalendarOccurrence[]>("calendar_events", { from, to, timeZone });
  }

  createEvent(input: EventInput) {
    return call<string>("create_event", { input });
  }

  updateEvent(eventId: string, input: EventInput, occurrenceStart?: string) {
    return call<void>("update_event", { eventId, input, occurrenceStart: occurrenceStart ?? null });
  }

  deleteEvent(occurrenceId: string, scope: EventDeleteScope) {
    return call<void>("delete_event", { occurrenceId, scope });
  }

  mailInvitation(messageId: string) {
    return call<MailScheduling | null>("mail_invitation", { messageId });
  }

  respondToInvitation(
    messageId: string,
    status: Exclude<ParticipationStatus, "needs-action">,
    comment?: string,
    language?: string,
  ) {
    return call<void>("respond_to_invitation", {
      messageId,
      status,
      comment: comment ?? null,
      language: language ?? null,
    });
  }

  removeCancelledEvent(messageId: string) {
    return call<void>("remove_cancelled_event", { messageId });
  }

  birthdayFeatures() {
    return call<BirthdayFeatures[]>("birthday_features");
  }

  scanBirthdays(accountId: string) {
    return call<BirthdayScan>("scan_birthdays", { accountId });
  }

  importBirthdays(accountId: string, entries: BirthdayImportEntry[]) {
    return call<BirthdayImportResult>("import_birthdays", { accountId, entries });
  }

  /**
   * Without searching for CardDAV servers, which asks the mail domain's website: an account only that
   * search could answer for counts until the contacts are opened and it runs.
   */
  async contactsAvailable() {
    const accounts = await call<ContactsAccount[]>("contacts_accounts", { look: false });
    return accounts.some((account) => account.source !== null || !account.checked || account.needsSignIn === true);
  }

  contactsAccounts() {
    return call<ContactsAccount[]>("contacts_accounts", { look: true });
  }

  setCardDavUrl(accountId: string, url: string | null) {
    return call<void>("set_carddav_url", { accountId, url });
  }

  addressBooks() {
    return call<AddressBookInfo[]>("list_address_books");
  }

  createAddressBook(name: string, accountId?: string) {
    return call<AddressBookInfo>("create_address_book", { accountId: accountId ?? null, name });
  }

  renameAddressBook(id: string, name: string) {
    return call<void>("rename_address_book", { addressBookId: id, name });
  }

  deleteAddressBook(id: string) {
    return call<void>("delete_address_book", { addressBookId: id });
  }

  setDefaultAddressBook(id: string) {
    return call<void>("set_default_address_book", { addressBookId: id });
  }

  async contacts() {
    const entries = await call<{ accountId: string; card: JmapCard }[]>("list_contact_cards");
    return entries.map((entry) => toContactRecord(entry.card, entry.accountId));
  }

  async knownContacts() {
    const entries = await call<{ accountId: string; card: JmapCard }[]>("list_contact_cards", { look: false });
    return entries.map((entry) => toContactRecord(entry.card, entry.accountId));
  }

  createContact(input: ContactInput) {
    return call<string>("create_contact_card", { addressBookId: input.addressBookId, card: cardFromInput(input) });
  }

  // The card as the server has it now, so only what the editor changed goes back.
  async updateContact(id: string, input: ContactInput) {
    const card = await call<JmapCard>("get_contact_card", { cardId: id });
    const patch = patchFromInput(card, input);
    if (Object.keys(patch).length === 0) return;
    await call<void>("update_contact_card", { cardId: id, patch });
  }

  deleteContact(id: string) {
    return call<void>("delete_contact_card", { cardId: id });
  }

  contactPhoto(id: string) {
    return call<string | null>("contact_photo", { cardId: id });
  }

  async updateContactPrivate(
    id: string,
    patch: Partial<Pick<ContactPrivate, "favorite" | "archived" | "stayInTouchDays">>,
  ) {
    const update: Record<string, unknown> = {};
    if (patch.favorite !== undefined) update.uwuFavorite = patch.favorite;
    if (patch.archived !== undefined) update.uwuArchived = patch.archived;
    if (patch.stayInTouchDays !== undefined) update.uwuStayInTouchDays = patch.stayInTouchDays;
    if (Object.keys(update).length > 0) await call<void>("update_contact_card", { cardId: id, patch: update });
  }

  async contactEntries(contactId: string) {
    const raw = await call<Record<string, unknown>[]>("contact_entries", { cardId: contactId });
    return raw.map(toContactEntry).filter((entry): entry is ContactEntry => entry !== null);
  }

  createContactEntry(input: ContactEntryInput) {
    return call<string>("create_contact_entry", { entry: entryCreate(input) });
  }

  async updateContactEntry(before: ContactEntry, input: ContactEntryInput) {
    const patch = entryPatch(before, input);
    if (Object.keys(patch).length > 0) await call<void>("update_contact_entry", { entryId: before.id, patch });
  }

  deleteContactEntry(id: string) {
    return call<void>("destroy_contact_entry", { entryId: id });
  }

  async contactMails(contactId: string, position: number) {
    const page = await call<{ mails: ContactMail[]; hasMore: boolean }>("contact_mails", {
      cardId: contactId,
      position,
    });
    return { mails: page.mails, next: page.hasMore ? position + page.mails.length : null };
  }

  exportContactVcard(id: string) {
    return call<boolean>("export_contact_vcard", { cardId: id });
  }

  prmSettings(accountId: string) {
    return call<PrmSettings>("prm_settings", { accountId });
  }

  setPrmSettings(accountId: string, settings: PrmSettings) {
    return call<void>("set_prm_settings", { accountId, settings });
  }

  prmCall(accountId: string, calls: NewsInvocation[]) {
    return call<[string, Record<string, unknown>][]>("prm_call", { accountId, calls });
  }

  prmUpload(accountId: string, base64: string, mimeType: string) {
    return call<string>("prm_upload", { accountId, data: base64, mimeType });
  }

  // The engine's app ids are `<account>:<server id>` (uwumail-core calendar::app_id).
  prmContactPrefix(accountId: string) {
    return `${accountId}:`;
  }

  async companyLogo(email: string) {
    return companyLogoFrom(await this.getSenderPicture(email, { logo: true }));
  }

  serverAccountFeatures() {
    return call<ServerAccountFeatures[]>("server_account_features");
  }

  spamAccounts() {
    return call<SpamAccount[]>("spam_accounts");
  }

  spamCall(accountId: string, calls: NewsInvocation[]) {
    return call<[string, Record<string, unknown>][]>("spam_call", { accountId, calls });
  }

  newsAccounts() {
    return call<NewsAccount[]>("news_accounts");
  }

  newsCall(accountId: string, calls: NewsInvocation[]) {
    return call<[string, Record<string, unknown>][]>("news_call", { accountId, calls });
  }

  newsImage(accountId: string, url: string) {
    return call<string>("news_image", { accountId, url });
  }

  newsOpmlImport(accountId: string, data: string) {
    return call<{ created: number; failed: number }>("news_opml_import", { accountId, data });
  }

  newsOpmlExport(accountId: string) {
    return call<boolean>("news_opml_export", { accountId });
  }

  newsRetention(accountId: string) {
    return call<number>("news_retention", { accountId });
  }

  setNewsRetention(accountId: string, days: number) {
    return call<void>("set_news_retention", { accountId, days });
  }

  newsEmail(accountId: string, emailId: string) {
    return call<{ threadId: string; messageId: string } | null>("news_email", { accountId, emailId });
  }

  shipmentAccounts() {
    return call<ShipmentAccount[]>("shipment_accounts");
  }

  shipments(hidden = false) {
    return call<Shipment[]>("shipments", { hidden });
  }

  reportAccounts() {
    return call<ReportAccount[]>("report_accounts");
  }

  setReportsSeparate(accountId: string, separate: boolean) {
    return call<void>("set_reports_separate", { accountId, separate });
  }

  reportOverview(days: number) {
    return call<ReportOverview>("report_overview", { days });
  }

  showReportDigest(title: string, body: string) {
    return call<boolean>("show_report_digest", { title, body });
  }

  senderGroups() {
    return call<SenderGroup[]>("sender_groups");
  }

  saveSenderGroup(group: SenderGroup) {
    return call<SenderGroup>("save_sender_group", { group });
  }

  deleteSenderGroup(id: string) {
    return call<void>("delete_sender_group", { id });
  }

  addGroupRule(groupId: string, rule: string) {
    return call<void>("add_group_rule", { groupId, rule });
  }

  removeGroupRule(groupId: string, rule: string) {
    return call<void>("remove_group_rule", { groupId, rule });
  }

  createShipment({ accountId, carrier, number, title, messageId }: ShipmentInput) {
    return call<string>("create_shipment", {
      accountId,
      carrier,
      number,
      title: title || null,
      messageId: messageId ?? null,
    });
  }

  updateShipment(accountId: string, id: string, patch: ShipmentPatch) {
    // An empty title goes back to the shop's name; no title leaves it as it is.
    const title = patch.title === undefined ? null : (patch.title ?? "");
    return call<void>("update_shipment", { accountId, id, title, hidden: patch.hidden ?? null });
  }

  markShipment(accountId: string, id: string, at: string, status: ShipmentStatus, undo: boolean) {
    return call<void>("mark_shipment", { accountId, id, at, status, undo });
  }

  refreshShipment(accountId: string, id: string) {
    return call<ShipmentRefusal | null>("refresh_shipment", { accountId, id });
  }

  mergeShipment(accountId: string, id: string, other: string, undo: boolean) {
    return call<void>("merge_shipment", { accountId, id, other, undo });
  }

  deleteShipment(accountId: string, id: string, ignoreSenders = false) {
    return call<void>("delete_shipment", { accountId, id, ignoreSenders });
  }

  shipmentIgnored(accountId: string, remove: string[] = []) {
    return call<IgnoredSender[]>("shipment_ignored", { accountId, remove });
  }

  recognizeShipment(accountId: string, messageId: string, learnSender: boolean) {
    return call<ShipmentRecognition>("recognize_shipment", { accountId, messageId, learnSender });
  }

  undoRecognizeShipment(accountId: string, messageId: string, forgetSender: boolean) {
    return call<void>("undo_recognize_shipment", { accountId, messageId, forgetSender });
  }

  shipmentLearned(accountId: string, remove: string[] = []) {
    return call<IgnoredSender[]>("shipment_learned", { accountId, remove });
  }

  receiptAccounts() {
    return call<ReceiptAccount[]>("receipt_accounts");
  }

  receipts(filter: ReceiptFilter, accountId?: string) {
    return call<ReceiptList>("receipts", { filter, accountId: accountId ?? null });
  }

  updateReceipt(accountId: string, id: string, patch: ReceiptPatch) {
    return call<void>("update_receipt", { accountId, id, patch });
  }

  deleteReceipt(accountId: string, id: string) {
    return call<string | null>("delete_receipt", { accountId, id });
  }

  saveReceiptDocument(accountId: string, document: ReceiptDocument) {
    return call<boolean>("save_receipt_document", { accountId, blobId: document.blobId, name: document.name });
  }

  async receiptDocument(accountId: string, document: ReceiptDocument): Promise<AttachmentContent> {
    const file = await call<{ path: string; filename: string; mimeType: string; size: number; dangerous: boolean }>(
      "receipt_document_file",
      { accountId, blobId: document.blobId, name: document.name },
    );
    return { ...file, url: convertFileSrc(file.path) };
  }

  exportReceipts(accountId: string, input: ReceiptExportInput) {
    return call<boolean>("export_receipts", { accountId, input });
  }

  maskedAddresses(accountId: string) {
    return call<MaskedAddress[]>("masked_addresses", { accountId });
  }

  createMaskedAddress(accountId: string, input: MaskedAddressInput) {
    return call<MaskedAddress>("create_masked_address", { accountId, input });
  }

  updateMaskedAddress(accountId: string, id: string, patch: MaskedAddressPatch) {
    return call<void>("update_masked_address", { accountId, id, patch });
  }

  profilePicture(accountId: string) {
    return call<ProfilePicture>("profile_picture", { accountId });
  }

  async setProfilePicture(accountId: string, picture: Blob | null) {
    const data = picture ? await blobToDataUrl(picture) : null;
    return call<ProfilePicture>("set_profile_picture", { accountId, picture: data });
  }

  updateProfilePicture(accountId: string, patch: ProfilePicturePatch) {
    return call<void>("update_profile_picture", { accountId, patch });
  }

  uwudocsStatus(accountId: string) {
    return call<UwuDocsStatus>("uwudocs_status", { accountId });
  }

  setUwudocs(accountId: string, patch: UwuDocsPatch) {
    return call<UwuDocsStatus>("set_uwudocs", { accountId, patch });
  }

  sendToUwudocs(messageId: string, attachmentId?: string, options: { blobId?: string; again?: boolean } = {}) {
    return call<void>("send_to_uwudocs", {
      messageId,
      attachmentId: attachmentId ?? null,
      blobId: options.blobId ?? null,
      again: options.again ?? false,
    });
  }

  uwudocsLibraries() {
    return call<UwuDocsLibrary[]>("uwudocs_libraries");
  }

  uwudocsLogin(accountId: string, name: string, password: string) {
    return call<void>("uwudocs_login", { accountId, name, password });
  }

  uwudocsLogout(accountId: string) {
    return call<void>("uwudocs_logout", { accountId });
  }

  async uwudocsDocument(accountId: string, document: UwuDocsDocument): Promise<AttachmentContent> {
    const file = await call<{ path: string; filename: string; mimeType: string; size: number; dangerous: boolean }>(
      "uwudocs_document_file",
      { accountId, id: document.id, name: document.filename },
    );
    return { ...file, url: convertFileSrc(file.path) };
  }

  saveUwudocsDocument(accountId: string, document: UwuDocsDocument) {
    return call<boolean>("save_uwudocs_document", { accountId, id: document.id, name: document.filename });
  }

  deleteUwudocsDocument(accountId: string, id: string) {
    return call<void>("delete_uwudocs_document", { accountId, id });
  }

  setUwudocsArea(accountId: string, id: string, areas: string[] | null) {
    return call<void>("set_uwudocs_area", { accountId, id, areas });
  }

  searchBackups(accountId: string, filter: BackupFilter) {
    return call<BackupSearch>("search_backups", { accountId, filter });
  }

  previewBackupMail(accountId: string, ids: string[]) {
    return call<BackupPreview[]>("preview_backup_mail", { accountId, ids });
  }

  restoreBackupMail(accountId: string, ids: string[]) {
    return call<BackupRestoreOutcome>("restore_backup_mail", { accountId, ids });
  }

  createFolder(input: { accountId?: string; name: string; parentId: string | null }) {
    return call<string>("create_folder", {
      accountId: input.accountId ?? null,
      name: input.name,
      parentId: input.parentId,
    });
  }

  renameFolder(folderId: string, name: string) {
    return call<void>("rename_folder", { folderId, name });
  }

  deleteFolder(folderId: string) {
    return call<void>("delete_folder", { folderId });
  }

  emptyFolder(folderId: string) {
    return call<number>("empty_folder", { folderId });
  }

  listThreads(query: ThreadQuery) {
    return call<ThreadPage>("list_threads", { query });
  }

  getThread(threadId: string, conversations: boolean) {
    return call<ThreadDetail>("get_thread", { threadId, conversations });
  }

  setFlags(messageIds: string[], change: FlagChange) {
    return call<void>("set_flags", { messageIds, change });
  }

  markAllRead(scope: MarkReadScope) {
    return call<string[]>("mark_all_read", { scope });
  }

  archive(messageIds: string[]) {
    return call<MovedMessage[]>("archive_messages", { messageIds });
  }

  trash(messageIds: string[]) {
    return call<MovedMessage[]>("trash_messages", { messageIds });
  }

  deleteForever(messageIds: string[]) {
    return call<number>("delete_messages_forever", { messageIds });
  }

  moveMessages(messageIds: string[], folderId: string) {
    return call<MovedMessage[]>("move_messages", { messageIds, folderId });
  }

  snoozeMessages(messageIds: string[]) {
    return call<SnoozedMessage[]>("snooze_messages", { messageIds });
  }

  unsnooze(accountId: string, headerId: string, folderId: string | null) {
    return call<UnsnoozeOutcome>("unsnooze_message", { accountId, headerId, folderId });
  }

  folderHeaderIds(folderId: string) {
    return call<[string, string][]>("folder_header_ids", { folderId });
  }

  markSpam(messageIds: string[], spam: boolean) {
    return call<MovedMessage[]>("mark_spam", { messageIds, spam });
  }

  unsubscribe(messageId: string, options?: { oneClick?: boolean }) {
    return call<UnsubscribeOutcome>("unsubscribe", { messageId, oneClick: options?.oneClick ?? true });
  }

  inboxMessagesFrom(email: string) {
    return call<string[]>("inbox_messages_from", { email });
  }

  blockedSenders() {
    return call<BlockedSender[]>("blocked_senders");
  }

  blockSender(entry: string, accountId?: string) {
    return call<BlockedSender>("block_sender", { entry, accountId: accountId ?? null });
  }

  unblockSender(sender: BlockedSender) {
    return call<void>("unblock_sender", { sender });
  }

  send(message: OutgoingMessage) {
    return call<void>("send_message", { message });
  }

  queueSend(message: OutgoingMessage, delaySeconds: number) {
    return call<QueuedSend>("queue_send", { message, delaySeconds });
  }

  cancelSend(sendId: string) {
    return call<OutgoingMessage>("cancel_send", { sendId });
  }

  sendLaterInfo(accountId: string) {
    return call<SendLaterInfo>("send_later_info", { accountId });
  }

  sendLater(message: OutgoingMessage, sendAt: string) {
    return call<ScheduledReceipt>("send_later", { message, sendAt });
  }

  scheduledSends() {
    return call<ScheduledSend[]>("scheduled_sends");
  }

  rescheduleSend(scheduled: ScheduledRef, sendAt: string) {
    return call<void>("reschedule_send", { scheduled: scheduledRef(scheduled), sendAt });
  }

  sendScheduledNow(scheduled: ScheduledRef) {
    return call<void>("send_scheduled_now", { scheduled: scheduledRef(scheduled) });
  }

  stopScheduled(scheduled: ScheduledRef) {
    return call<void>("stop_scheduled", { scheduled: scheduledRef(scheduled) });
  }

  editScheduled(scheduled: ScheduledRef) {
    return call<OutgoingMessage>("edit_scheduled", { scheduled: scheduledRef(scheduled) });
  }

  saveDraft(draft: OutgoingMessage) {
    return call<DraftSaveResult>("save_draft", { draft });
  }

  deleteDraft(accountId: string, draftKey: string) {
    return call<void>("delete_draft", { accountId, draftKey });
  }

  openDraft(messageId: string) {
    return call<DraftContent>("open_draft", { messageId });
  }

  messageAttachments(messageId: string) {
    return call<OutgoingAttachment[]>("message_attachments", { messageId });
  }

  async getAttachment(attachmentId: string): Promise<AttachmentContent> {
    const file = await call<{ path: string; filename: string; mimeType: string; size: number; dangerous: boolean }>(
      "get_attachment",
      { attachmentId },
    );
    return {
      url: convertFileSrc(file.path),
      filename: file.filename,
      mimeType: file.mimeType,
      size: file.size,
      dangerous: file.dangerous,
    };
  }

  openAttachment(attachmentId: string) {
    return call<boolean>("open_attachment", { attachmentId });
  }

  // On Android this saves to Downloads/UwUMail, elsewhere a native dialog asks where.
  saveMessage(messageId: string) {
    return call<boolean>("save_message", { messageId });
  }

  saveAttachment(attachmentId: string) {
    return call<boolean>("save_attachment", { attachmentId });
  }

  async getSenderPicture(email: string, lookup: SenderPictureLookup = {}): Promise<SenderPicture | null> {
    const picture = await call<{ path: string | null; dataUrl: string | null; kind: SenderPicture["kind"] } | null>(
      "get_sender_picture",
      { email, lookup: { local: lookup.local, logo: lookup.logo, fresh: lookup.fresh }, message: lookup.message },
    );
    // SVGs and the server's pictures come as data, never as a file of the app's own origin (W-35).
    const url = picture?.dataUrl ?? (picture?.path ? convertFileSrc(picture.path) : null);
    return picture && url ? { url, kind: picture.kind } : null;
  }

  clearSenderPictures() {
    return call<void>("clear_sender_pictures");
  }

  async fetchMailImage(url: string): Promise<Blob | null> {
    // A picture the reader already has from the app names its account and address.
    const base = `${pictures()}?`;
    const request = url.startsWith(base) ? new URLSearchParams(url.slice(base.length)) : null;
    const args = request
      ? { accountId: request.get("account"), url: request.get("url") ?? "" }
      : { accountId: null, url };
    const bytes = await call<ArrayBuffer>("fetch_mail_image", args);
    if (bytes.byteLength === 0) return null;
    // Raster formats are recognized by their bytes, SVG only by its type.
    const svg = /^\s*</.test(new TextDecoder().decode(bytes.slice(0, 64)));
    return new Blob([bytes], svg ? { type: "image/svg+xml" } : {});
  }

  companyDomain(email: string) {
    return call<string | null>("get_company_domain", { email });
  }

  imageText(messageId: string, remote: boolean) {
    return call<ImageTextResult>("image_text", { messageId, remote });
  }

  verificationCodes() {
    return call<VerificationCode[]>("verification_codes");
  }

  mcpApprovals() {
    return call<McpApproval[]>("mcp_approvals");
  }

  mcpApproval(accountId: string, approvalId: string) {
    return call<McpApproval>("mcp_approval", { accountId, approvalId });
  }

  decideMcpApproval(accountId: string, approvalId: string, approve: boolean) {
    return call<McpApproval>("mcp_decide", { accountId, approvalId, approve });
  }

  aiDraft(messageId: string) {
    return call<AiDraft | null>("ai_draft", { messageId });
  }

  async assistFeatures(accountId: string) {
    return toAssistFeaturesOrNull(await call<unknown>("assist_features", { accountId }));
  }

  async extractEvents(messageId: string, includeImages: boolean): Promise<AssistEventsResult> {
    const raw = await call<Raw | null>("assist_extract_events", { messageId, includeImages });
    const answer = raw && typeof raw.answer === "object" && raw.answer !== null ? answerOf(raw.answer) : null;
    return { events: toEvents(raw), answer };
  }

  async assistScopes() {
    return toAssistScopes(await call<unknown>("assist_scopes"));
  }

  async assistProviders(scope: string) {
    return toAssistProviders(await call<unknown>("assist_providers", { scope }));
  }

  async createAssistProvider(scope: string, input: AssistProviderInput) {
    return toAssistProvider(await call<Raw>("assist_create_provider", { scope, input: providerCreate(input) }));
  }

  async updateAssistProvider(scope: string, id: string, patch: AssistProviderInput) {
    await call<void>("assist_update_provider", { scope, providerId: id, patch: providerUpdate(patch) });
  }

  async deleteAssistProvider(scope: string, id: string) {
    await call<void>("assist_delete_provider", { scope, providerId: id });
  }

  async assistModels(scope: string, providerId: string) {
    return toAssistModels(await call<unknown>("assist_models", { scope, providerId }));
  }

  async assistProbeModels(input: AssistProbeInput) {
    return toAssistModels(
      await call<unknown>("assist_probe_models", {
        input: { kind: input.kind, baseUrl: input.baseUrl, apiKey: input.apiKey ?? null },
      }),
    );
  }

  async assistLocalModels() {
    return toLocalModelServers(await call<unknown>("assist_local_models"));
  }

  async assistEstimate(
    accountId: string,
    method: AssistEstimateMethod,
    args: Record<string, unknown>,
    currency?: string,
  ) {
    return toAssistEstimate(
      await call<unknown>("assist_estimate", { accountId, method, arguments: args, currency: currency ?? null }),
      method,
    );
  }

  async chatgptLogin(scope: string, providerId: string) {
    return toChatgptLogin(await call<unknown>("assist_chatgpt_login", { scope, providerId }));
  }

  async chatgptPoll(scope: string, providerId: string) {
    return toChatgptPoll(await call<unknown>("assist_chatgpt_poll", { scope, providerId }));
  }

  async assistSettings(scope: string) {
    return toAssistSettings(await call<unknown>("assist_settings", { scope }));
  }

  async updateAssistSettings(scope: string, patch: AssistSettingsPatch) {
    await call<void>("assist_update_settings", { scope, patch: assistSettingsUpdate(patch) });
  }

  async assistUsage(scope: string, days?: number, currency?: string) {
    return toUsage(await call<unknown>("assist_usage", { scope, days: days ?? null, currency: currency ?? null }));
  }

  async assistLabels(scope: string) {
    return toAssistLabels(await call<unknown>("assist_labels", { scope, language: uiLanguage() }));
  }

  async createAssistLabel(scope: string, input: AssistLabelInput) {
    return toAssistLabel(
      await call<Raw>("assist_create_label", { scope, input: labelCreate(input), language: uiLanguage() }),
    );
  }

  async updateAssistLabel(scope: string, id: string, patch: AssistLabelPatch) {
    await call<void>("assist_update_label", { scope, labelId: id, patch: labelUpdate(patch) });
  }

  async deleteAssistLabel(scope: string, id: string) {
    await call<void>("assist_delete_label", { scope, labelId: id });
  }

  async restoreBaseLabel(scope: string, base: LabelBase, auto?: boolean) {
    return toAssistLabel(
      await call<Raw>("assist_create_label", {
        scope,
        input: baseLabelCreate(base, auto),
        language: uiLanguage(),
      }),
    );
  }

  async checkLabelOverlap(scope: string, name: string, description: string, id?: string) {
    const trimmed = name.trim();
    if (!trimmed || [...trimmed].length > OVERLAP_LIMITS.name || [...description].length > OVERLAP_LIMITS.description) {
      return [];
    }
    return toLabelOverlaps(
      await call<unknown>("assist_check_overlap", {
        scope,
        name: trimmed,
        description: description.trim(),
        labelId: id ?? null,
      }),
    );
  }

  async assistLabelLog(scope: string, messageIds: string[] | null, limit?: number) {
    return toLabelLog(await call<unknown>("assist_label_log", { scope, messageIds, limit: limit ?? null }));
  }

  async undoAssistLabels(scope: string, logIds: string[]) {
    await call<void>("assist_undo_labels", { scope, logIds });
  }

  async suggestLabels(messageId: string, language?: string, suggestNew = true) {
    return toLabelSuggestion(
      await call<unknown>("assist_suggest_labels", { messageId, language: language ?? null, suggestNew }),
      messageId,
    );
  }

  async applyAssistLabels(messageIds: string[]) {
    return toAppliedLabels(await call<unknown>("assist_apply_labels", { messageIds }));
  }

  async recentInboxIds(scope: string, limit: number) {
    const ids = await call<unknown>("assist_recent_inbox", { scope, limit });
    return Array.isArray(ids) ? ids.filter((id): id is string => typeof id === "string") : [];
  }

  async assistCompose(
    accountId: string,
    request: AssistComposeRequest,
    handlers?: AssistStreamHandlers,
  ): Promise<AssistComposeResult> {
    const raw = await streamCall("assist_compose", { accountId, request }, handlers);
    return { ...answerOf(raw), ...toComposeText(raw) };
  }

  async assistSummarize(request: AssistSummarizeRequest, handlers?: AssistStreamHandlers): Promise<AssistSummary> {
    const wanted = {
      emailId: request.emailId ?? null,
      threadId: request.threadId ?? null,
      language: request.language ?? null,
    };
    const raw = await streamCall("assist_summarize", { request: wanted }, handlers);
    const summary = toSummaryText(raw);
    return {
      ...answerOf(raw),
      emailId: summary.emailId ?? wanted.emailId,
      threadId: summary.threadId ?? wanted.threadId,
      summary: summary.summary,
    };
  }

  async assistSpamCheck(messageId: string, language?: string) {
    return toSpamCheck(await call<unknown>("assist_spam_check", { messageId, language: language ?? null }), messageId);
  }

  async assistDestination(scope: string, feature: AssistFeature): Promise<AiDestinationState | null> {
    const raw = await call<unknown>("assist_destination", { scope, feature });
    const destination = toAiDestination(raw);
    if (!destination) return null;
    return { ...destination, granted: (raw as { granted?: unknown }).granted === true };
  }

  async assistConsents(): Promise<AiConsent[]> {
    const raw = await call<unknown>("assist_consents");
    if (!Array.isArray(raw)) return [];
    return raw.flatMap((entry: unknown) => {
      const destination = toAiDestination(entry);
      const grantedAt = (entry as { grantedAt?: unknown } | null)?.grantedAt;
      return destination ? [{ ...destination, grantedAt: typeof grantedAt === "number" ? grantedAt : 0 }] : [];
    });
  }

  async grantAssistConsent(destination: string, host: string) {
    await call<void>("assist_grant_consent", { destination, host });
  }

  async revokeAssistConsent(destination: string) {
    await call<void>("assist_revoke_consent", { destination });
  }

  setKeywords(messageIds: string[], keywords: Record<string, boolean>) {
    return call<void>("set_keywords", { messageIds, keywords });
  }

  setAssignee(messageIds: string[], keyword: string | null) {
    return call<void>("set_assignee", { messageIds, keyword });
  }

  setDone(messageIds: string[], done: boolean) {
    return call<void>("set_done", { messageIds, done });
  }

  labelCounts(labels: LabelRef[]) {
    return call<LabelCount[]>("label_counts", { labels });
  }

  searchContacts(query: string) {
    return call<Contact[]>("search_contacts", { query });
  }

  spaceAccounts() {
    return call<SpaceAccount[]>("space_accounts");
  }

  spaceCall(accountId: string, calls: NewsInvocation[]) {
    return call<[string, Record<string, unknown>][]>("space_call", { accountId, calls });
  }

  spaceUpload(accountId: string, base64: string, mimeType: string) {
    return call<string>("space_upload", { accountId, data: base64, mimeType });
  }

  spacePhoto(accountId: string, blobId: string) {
    return call<string>("space_photo", { accountId, blobId });
  }

  spaceEmailId(accountId: string, messageId: string) {
    return call<string | null>("space_email_id", { accountId, messageId });
  }

  setCaptureShortcut(shortcut: string | null) {
    return call<void>("set_capture_shortcut", { shortcut });
  }

  setRunInBackground(enabled: boolean) {
    return call<void>("set_run_in_background", { enabled });
  }

  setNotificationPrefs(prefs: {
    showContent: boolean;
    newMail: string;
    hidden: string;
    many: string;
    mutedAccounts: string[];
    quietHours: { from: string; to: string; days: number[] } | null;
    /** Mails with a sign-in code: titles (`{sender}` for who sent it) and the copy button. */
    codeTitle?: string;
    linkTitle?: string;
    copyCode?: string;
    /** The lock screen shows the code itself, not only where it is from. */
    codeOnLockScreen?: boolean;
    shipments?: boolean;
    outForDelivery?: string;
    delivered?: string;
    readyForPickup?: string;
    approvalTitle?: string;
    approvalHidden?: string;
    approvalLook?: string;
    approvalReject?: string;
    reminderTitle?: string;
    reviewTitle?: string;
    reviewBody?: string;
    yearReviewTitle?: string;
    yearReviewBody?: string;
  }) {
    return call<void>("set_notification_prefs", prefs);
  }

  takeMailto() {
    return call<MailtoDraft | null>("take_mailto");
  }

  setUpdateChannel(channel: "stable" | "beta") {
    return call<void>("set_update_channel", { channel });
  }

  setUpdateChecks(enabled: boolean) {
    return call<void>("set_update_checks", { enabled });
  }

  imageProxy(accountId: string): ImageProxy {
    const base = pictures();
    return (url) => `${base}?account=${encodeURIComponent(accountId)}&url=${encodeURIComponent(url)}`;
  }

  trackerPolicy(accountId: string) {
    return call<TrackerPolicy | null>("tracker_policy", { accountId });
  }

  imageSizes(accountId: string): ImageSizeProbe {
    return async (urls, onSize, signal) => {
      if (signal.aborted || urls.length === 0) return;
      const probe = (nextProbe = (nextProbe + 1) % 0x7fffffff);
      const channel = new Channel<RemoteImageSize>();
      channel.onmessage = (size) => {
        if (!signal.aborted) onSize(size);
      };
      // Stops the fetching too, not only the listening: the mail was closed or waited long enough.
      const stop = () => void call<void>("cancel_image_sizes", { probe }).catch(() => {});
      signal.addEventListener("abort", stop, { once: true });
      try {
        await call<void>("image_sizes", { accountId, urls, probe, onSize: channel });
      } finally {
        signal.removeEventListener("abort", stop);
      }
    };
  }

  setPrivacyProxy(proxy: string) {
    return call<void>("set_privacy_proxy", { proxy });
  }

  updateStatus() {
    return call<UpdateInfo | null>("update_status");
  }

  checkForUpdates() {
    return call<UpdateInfo | null>("check_for_updates");
  }

  installUpdate() {
    return call<void>("install_update");
  }

  distribution() {
    return call<Distribution>("distribution");
  }

  macIntegration() {
    return call<MacIntegration | null>("mac_integration");
  }

  macMakeDefaultMail() {
    return call<MacIntegration | null>("mac_make_default_mail");
  }

  macSetLoginItem(enabled: boolean) {
    return call<MacIntegration | null>("mac_set_login_item", { enabled });
  }

  subscribe(listener: (event: BackendEvent) => void) {
    const unlisteners = EVENT_NAMES.map((name) =>
      listen<Omit<BackendEvent, "type">>(name, (event) => {
        listener({ type: name, ...event.payload } as BackendEvent);
      }),
    );
    return () => {
      for (const pending of unlisteners) void pending.then((unlisten) => unlisten());
    };
  }
}
