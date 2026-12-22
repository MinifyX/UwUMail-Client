import { useInfiniteQuery, useQuery, useQueryClient, type Query, type QueryClient } from "@tanstack/react-query";
import { useEffect, useMemo, useState } from "react";
import { backend } from "@/backend/backend";
import { playNyu, type CameoName } from "@/components/nyu/cameo";
import type {
  Account,
  AccountStatus,
  Signature,
  LabelRef,
  FlagChange,
  Folder,
  ListFilter,
  MailboxView,
  Message,
  MovedMessage,
  ThreadSummary,
  ContactRecord,
  SenderPicture,
} from "@/backend/types";
import { translate, useT } from "@/i18n";
import { inWorkspace, sharedFollowAccounts } from "@/lib/workspaces";
import { accountAddress, isUnified, scopeFor, type ListScope } from "@/lib/arrangement";
import { senderSignatures } from "@/lib/localSignatures";
import { useAccountSync } from "@/state/accountSync";
import { confirmDeleteForever } from "@/state/deleteForever";
import { useSettings } from "@/state/settings";
import { toast } from "@/state/toasts";
import { announceMove } from "@/state/undo";
import { useUi } from "@/state/ui";
import { useUpdates } from "@/state/updates";
import { composeAgain } from "@/features/compose/undoSend";
import { applyFlags, countOut, hideMessages, hideThreads } from "@/lib/optimistic";

export const queryKeys = {
  accounts: ["accounts"] as const,
  folders: ["folders"] as const,
  threads: ["threads"] as const,
  thread: ["thread"] as const,
  identities: ["identities"] as const,
  signatures: ["signatures"] as const,
  domainSignatures: ["domainSignatures"] as const,
  vacations: ["vacations"] as const,
  calendars: ["calendars"] as const,
  calendarEvents: ["calendarEvents"] as const,
  calendarAccounts: ["calendarAccounts"] as const,
  addressBooks: ["addressBooks"] as const,
  contacts: ["contacts"] as const,
  contactsAccounts: ["contactsAccounts"] as const,
  // Under `contacts`, so a change of the contacts reloads them too.
  contactEntries: ["contacts", "entries"] as const,
  contactMails: ["contacts", "mails"] as const,
  prmSettings: ["prmSettings"] as const,
  /** The AI assistant: where its settings live, and per scope (a UwUMail account or "device"). */
  assistScopes: ["assistScopes"] as const,
  assistFeatures: ["assistFeatures"] as const,
  assistProviders: ["assistProviders"] as const,
  assistSettings: ["assistSettings"] as const,
  assistLabels: ["assistLabels"] as const,
  assistLabelLog: ["assistLabelLog"] as const,
  assistUsage: ["assistUsage"] as const,
  /** Where the person allowed the assistant to send mail (App Review 5.1.2(i)). */
  assistConsents: ["assistConsents"] as const,
  /** What a call would take, per call and arguments (features/assist/estimate.tsx). */
  assistEstimate: ["assistEstimate"] as const,
  /** Ollama and LM Studio found on this computer. */
  assistLocalModels: ["assistLocalModels"] as const,
  /** Per mailbox on a UwUMail server: masked addresses and profile picture. */
  serverAccountFeatures: ["serverAccountFeatures"] as const,
  shipments: ["shipments"] as const,
  /** Everything News; sources, collections, items and lists below it. */
  news: ["news"] as const,
  /** Everything Space: the mailboxes, notes, journal and tasks below it. */
  space: ["space"] as const,
  hiddenShipments: ["shipments", "hidden"] as const,
  /** Per mailbox whether it has parcels; under "shipments", so a change of those refreshes it too. */
  shipmentAccounts: ["shipments", "accounts"] as const,
  /** Mailboxes with receipts; under "shipments", as they come and go with the parcel switch. */
  receiptAccounts: ["shipments", "receiptAccounts"] as const,
  /** Every receipt list and the card above a mail, so one invalidation reloads them all. */
  receipts: ["receipts"] as const,
  /** Per mailbox whether its DMARC/TLS reports go to the report overview. */
  reportAccounts: ["reports", "accounts"] as const,
  /** The sender groups with their unread counts. */
  senderGroups: ["senderGroups"] as const,
  /** Under "reports", so new report mail refreshes the overview too. */
  reportOverview: (days: number) => ["reports", "overview", days] as const,
  maskedAddresses: (accountId: string) => ["maskedAddresses", accountId] as const,
  /** Per mailbox what its UwUMail server says about tracking pixels. */
  trackerPolicy: (accountId: string) => ["trackerPolicy", accountId] as const,
  profilePicture: (accountId: string) => ["profilePicture", accountId] as const,
  /** The mailbox's link with UwUDocs. */
  uwudocs: (accountId: string) => ["uwudocs", accountId] as const,
  /** The documents of every mailbox linked with UwUDocs, and what each filed there. */
  uwudocsLibraries: ["uwudocsLibraries"] as const,
  /** The people of a mailbox's server, to share calendars with. */
  calendarPeople: (accountId: string) => ["calendarPeople", accountId] as const,
  /** The photo Microsoft or Google keep for a contact. */
  contactPhoto: (id: string) => ["contactPhoto", id] as const,
  /** Sign-in codes the servers found in recent mail (features/verification). */
  verificationCodes: ["verificationCodes"] as const,
  /** Approvals AI assistants wait for (features/approvals). */
  mcpApprovals: ["mcpApprovals"] as const,
  /** One approval, read again; under `mcpApprovals` so a change refreshes it too. */
  mcpApproval: (accountId: string, approvalId: string) => ["mcpApprovals", accountId, approvalId] as const,
  /** Who wrote a draft, when an AI assistant did. */
  aiDraft: (messageId: string) => ["aiDraft", messageId] as const,
};

/** What a mailbox back online asks again: lists asked while it was away came back without it. */
const ASKED_WITHOUT_IT = [
  ["spaceAccounts"],
  queryKeys.shipments, // with the parcel and receipt mailboxes
  queryKeys.receipts,
  queryKeys.contacts,
  queryKeys.addressBooks,
  ["contactsAvailable"],
  ["calendarsAvailable"],
];

/** Key roots of the lists a phone reloads (when stale) on coming back: the ones above, the space too. */
const RELOADED_ON_RETURN = new Set(["spaceAccounts", "space", "shipments", "receipts", "contacts", "addressBooks"]);
export const reloadOnReturn = (query: Query) => RELOADED_ON_RETURN.has(String(query.queryKey[0]));

const down = (status: AccountStatus | undefined) => status?.state === "offline" || status?.state === "error";
/** Mailboxes offline (or failing) since they were last idle; "syncing" in between doesn't count as back. */
const wereDown = new Set<string>();
/** Mailboxes idle at least once since the start; before that, lists came back without them too. */
const idleSince = new Set<string>();

/** A mailbox's sync state changed. Once it is idle (signed in, synced), lists that failed meanwhile load
 * again; after it was offline, those it was left out of too (iPhone: views opened right after the start). */
export function accountStatusChanged(client: QueryClient, accountId: string, status: AccountStatus) {
  const cached = client.getQueryData<Account[]>(queryKeys.accounts)?.find((a) => a.id === accountId)?.status;
  if (down(status) || down(cached)) wereDown.add(accountId);
  void client.invalidateQueries({ queryKey: queryKeys.accounts });
  if (status.state !== "idle") return;
  const first = !idleSince.has(accountId);
  idleSince.add(accountId);
  // Only when it is back (or there for the first time): every sync ends idle, and lists failing for
  // good (a wrong password) shouldn't be asked again each time.
  if (!wereDown.delete(accountId) && !first) return;
  void client.invalidateQueries({ predicate: (query) => query.state.status === "error" });
  for (const queryKey of ASKED_WITHOUT_IT) void client.invalidateQueries({ queryKey });
}

export function useAccounts() {
  return useQuery({ queryKey: queryKeys.accounts, queryFn: () => backend().listAccounts() });
}

/** The mailboxes on screen: all of them, or the active workspace's while private and business are apart. */
export function useVisibleAccounts() {
  const { data: accounts = [], isSuccess: loaded } = useAccounts();
  const workspaces = useSettings((s) => s.workspaces);
  const active = useSettings((s) => s.activeWorkspace);
  const businessAccounts = useSettings((s) => s.businessAccounts);
  const visible = workspaces ? inWorkspace(accounts, active, businessAccounts) : accounts;
  return {
    accounts: visible,
    loaded,
    /** For thread queries: left out while every mailbox shows, null until the mailboxes have loaded. */
    accountIds: !workspaces ? undefined : loaded ? visible.map((account) => account.id) : null,
  };
}

/**
 * What a list of `view` takes in: the mailboxes (as `useVisibleAccounts`, but the unified views
 * leave out the mailboxes hidden from them) and, for the unified inbox, the extra folders. The
 * mailboxes are null until they have loaded, when it matters.
 */
export function useListScope(view: MailboxView): {
  accountIds: string[] | undefined | null;
  includeFolderIds: string[] | undefined;
} {
  const { data: accounts = [], isSuccess: loaded } = useAccounts();
  const { accounts: visible } = useVisibleAccounts();
  const { data: folders = [] } = useFolders();
  const workspaces = useSettings((s) => s.workspaces);
  const hidden = useSettings((s) => s.unifiedHidden);
  const extra = useSettings((s) => s.unifiedFolders);
  return useMemo(() => {
    const scope = scopeFor(view, { accounts, visible, filtered: workspaces, folders, hidden, extra });
    const waits = workspaces || (isUnified(view) && hidden.length > 0);
    return { ...scope, accountIds: waits && !loaded ? null : scope.accountIds };
  }, [view, accounts, visible, workspaces, folders, hidden, extra, loaded]);
}

/** The same, right now, from what is cached (for commands, which run outside components). */
export function listScopeNow(client: QueryClient, view: MailboxView): ListScope {
  const accounts = client.getQueryData<Account[]>(queryKeys.accounts) ?? [];
  const folders = client.getQueryData<Folder[]>(queryKeys.folders) ?? [];
  const { workspaces, activeWorkspace, businessAccounts, unifiedHidden, unifiedFolders } = useSettings.getState();
  const visible = workspaces ? inWorkspace(accounts, activeWorkspace, businessAccounts) : accounts;
  return scopeFor(view, {
    accounts,
    visible,
    filtered: workspaces,
    folders,
    hidden: unifiedHidden,
    extra: unifiedFolders,
  });
}

/** Every address the mailboxes can send from. */
export function useIdentities() {
  return useQuery({ queryKey: queryKeys.identities, queryFn: () => backend().listIdentities() });
}

export function useSignatures() {
  return useQuery({ queryKey: queryKeys.signatures, queryFn: () => backend().listSignatures() });
}

/** Signatures per domain of the accounts whose UwUMail server has them (lib/localSignatures). */
export function useDomainSignatures() {
  return useQuery({ queryKey: queryKeys.domainSignatures, queryFn: () => backend().domainSignatures() });
}

/**
 * The out-of-office reply of every mailbox (lib/vacation). Asked again now and then, since the
 * webmail, Outlook or an AI assistant may switch it too.
 */
export function useVacations() {
  return useQuery({
    queryKey: queryKeys.vacations,
    queryFn: () => backend().vacations(),
    staleTime: 5 * 60_000,
    refetchInterval: 15 * 60_000,
  });
}

/** How long the composer waits for the servers' signatures before it goes with the device's. */
export const SERVER_SIGNATURES_WAIT_MS = 2000;

/**
 * What the composer offers per sender address: own device signatures, else the server's, the
 * domain's or every domain's (lib/localSignatures). Undefined until the device's have loaded and
 * the servers' have too, or for at most SERVER_SIGNATURES_WAIT_MS (the shell asks early): a slow
 * server must not keep the default signature out of a draft the person starts typing in.
 * A server that can't be reached is left out; while a refresh runs, the last answer stands.
 */
export function useSenderSignatures(): Signature[] | undefined {
  const { t } = useT();
  const { data: signatures } = useSignatures();
  const { data: identities } = useIdentities();
  const { data: servers, isPending } = useDomainSignatures();
  const [gaveUp, setGaveUp] = useState(false);
  useEffect(() => {
    if (!isPending) return;
    const timer = setTimeout(() => setGaveUp(true), SERVER_SIGNATURES_WAIT_MS);
    return () => clearTimeout(timer);
  }, [isPending]);
  const ready = !isPending || gaveUp;
  return useMemo(
    () =>
      signatures && ready
        ? senderSignatures(identities ?? [], signatures, servers, {
            domain: (domain) => t("compose.signatureForDomain", { domain }),
            allDomains: t("compose.signatureForAllDomains"),
          })
        : undefined,
    [signatures, identities, servers, ready, t],
  );
}

export function useFolders() {
  return useQuery({ queryKey: queryKeys.folders, queryFn: () => backend().listFolders() });
}

const PAGE_SIZE = 50;

/** `labels`: label filters (chips, `label:` in the search) that must all hold. */
export function useThreads(
  view: MailboxView,
  filter: ListFilter,
  search: string,
  labels: LabelRef[][] = [],
  enabled = true,
) {
  const conversations = useSettings((s) => s.conversations);
  const { accountIds, includeFolderIds } = useListScope(view);
  const showReports = useUi((s) => s.showReports);
  return useInfiniteQuery({
    queryKey: [
      ...queryKeys.threads,
      view,
      filter,
      search,
      conversations,
      accountIds,
      includeFolderIds,
      labels,
      showReports,
    ],
    initialPageParam: undefined as string | undefined,
    queryFn: ({ pageParam }) =>
      backend().listThreads({
        view,
        filter,
        search,
        conversations,
        accountIds: accountIds ?? undefined,
        includeFolderIds,
        cursor: pageParam,
        limit: PAGE_SIZE,
        labels: labels.length > 0 ? labels : undefined,
        showReports: showReports || undefined,
      }),
    getNextPageParam: (page) => page.nextCursor,
    placeholderData: (previous) => previous,
    // With workspaces on, the list waits for the mailboxes instead of briefly showing none.
    enabled: enabled && accountIds !== null,
  });
}

/** A downloaded attachment. Files stay cached for the whole session. */
export function useAttachment(attachmentId: string | null) {
  return useQuery({
    queryKey: ["attachment", attachmentId],
    queryFn: () => backend().getAttachment(attachmentId!),
    enabled: attachmentId !== null,
    staleTime: Infinity,
    retry: false,
  });
}

/**
 * The query key of an address's picture: one per address, whatever its case, and one per kind of
 * lookup (everything, or only what is known without asking another server).
 */
export function senderPictureKey(email: string, local: boolean, message?: string) {
  return ["senderPicture", email.trim().toLowerCase(), local ? "local" : "all", message ?? ""] as const;
}

/** How often pictures changed this session; after a change the engine asks again past its memory. */
let pictureRound = 0;

/** Every avatar asks again, e.g. after a contact's photo changed. */
export function refreshSenderPictures(client: QueryClient) {
  pictureRound += 1;
  return client.invalidateQueries({ queryKey: ["senderPicture"] });
}

/** Photos inside a contact card that an avatar may show: pictures as data, not too big. */
const CONTACT_PHOTO = /^data:image\/(png|jpeg|gif|webp|avif|bmp|svg\+xml)[;,]/i;
const MAX_CONTACT_PHOTO = 3 * 1024 * 1024;

/** The contacts' own photos by lowercase address, worked out once per loaded list. */
const contactPhotos = new WeakMap<readonly ContactRecord[], Map<string, string>>();

/**
 * The own photo of the contact with this address, from the contacts already loaded. Linked
 * (https:) photos are left out: the server or the contact view fetches those, never an avatar.
 */
export function contactPhotoFor(contacts: readonly ContactRecord[] | undefined, address: string): string | null {
  if (!contacts) return null;
  let photos = contactPhotos.get(contacts);
  if (!photos) {
    photos = new Map();
    for (const contact of contacts) {
      const photo = contact.photo;
      if (contact.isGroup || !photo || photo.length > MAX_CONTACT_PHOTO || !CONTACT_PHOTO.test(photo)) continue;
      for (const entry of contact.emails) {
        const key = entry.address.trim().toLowerCase();
        if (key && !photos.has(key)) photos.set(key, photo);
      }
    }
    contactPhotos.set(contacts, photos);
  }
  return photos.get(address.trim().toLowerCase()) ?? null;
}

/**
 * The picture for an address, asked once per address per session however many avatars show it:
 * the photo of a contact already loaded (no address book is loaded just for this), else what the
 * engine finds (with a UwUMail server a person's own picture first, then a company's logo). With
 * pictures for company senders off, only people's pictures that need no other server.
 */
export function useSenderPicture(email: string, message?: string): SenderPicture | null {
  const everywhere = useSettings((s) => s.senderPictures);
  const address = email.trim().toLowerCase();
  const at = address.lastIndexOf("@");
  const valid = at > 0 && at < address.length - 1 && address.length <= 320;
  // The contacts as far as they are loaded, like useLoadedContacts: never loaded for an avatar.
  const { data: contacts } = useQuery({
    queryKey: queryKeys.contacts,
    queryFn: () => backend().contacts(),
    enabled: false,
  });
  const own = valid ? contactPhotoFor(contacts, address) : null;
  const { data } = useQuery({
    queryKey: senderPictureKey(address, !everywhere, message),
    queryFn: () =>
      backend().getSenderPicture(address, {
        local: !everywhere,
        fresh: pictureRound > 0,
        ...(message ? { message } : {}),
      }),
    enabled: valid && own === null,
    staleTime: Infinity,
    gcTime: 60 * 60 * 1000,
    retry: false,
  });
  if (own) return { url: own, kind: "photo" };
  if (!data) return null;
  // Logos and website icons only while pictures for company senders are on.
  return everywhere || data.kind === "photo" ? data : null;
}

/**
 * What the mailbox's UwUMail server says about tracking pixels: null for other mailboxes (and when
 * asking failed), undefined while it is not known yet.
 */
export function useTrackerPolicy(accountId: string | null) {
  const { data, isPending } = useQuery({
    queryKey: queryKeys.trackerPolicy(accountId ?? ""),
    queryFn: () => backend().trackerPolicy(accountId!),
    enabled: accountId !== null,
    staleTime: Infinity,
  });
  return isPending ? undefined : (data ?? null);
}

/** Main domain of a company address; null for people at mail providers. */
export function useCompanyDomain(email: string) {
  const { data } = useQuery({
    queryKey: ["companyDomain", email.toLowerCase()],
    queryFn: () => backend().companyDomain(email),
    staleTime: Infinity,
    retry: false,
  });
  return data ?? null;
}

export function useThread(threadId: string | null) {
  const conversations = useSettings((s) => s.conversations);
  return useQuery({
    queryKey: [...queryKeys.thread, threadId, conversations],
    queryFn: () => backend().getThread(threadId!, conversations),
    enabled: threadId !== null,
  });
}

/** Lists, conversations and folder counts load again after mail changed. */
function invalidateMail(client: QueryClient) {
  return Promise.all([
    client.invalidateQueries({ queryKey: queryKeys.threads }),
    client.invalidateQueries({ queryKey: queryKeys.thread }),
    client.invalidateQueries({ queryKey: queryKeys.folders }),
  ]);
}

/** Whether all these messages lie in their mailbox's trash, where deleting means for good. */
export function inTrash(messages: Pick<Message, "folderId">[], folders: Folder[]) {
  return (
    messages.length > 0 &&
    messages.every((message) => folders.find((folder) => folder.id === message.folderId)?.role === "trash")
  );
}

/** A conversation that goes away hands the selection to the next one, or closes if it was the last. */
export function leaveThread(threadId: string) {
  const ui = useUi.getState();
  if (ui.selectedThreadId === threadId) ui.selectRelative(1);
  if (useUi.getState().selectedThreadId === threadId) ui.selectThread(null);
}

/** Whether trashing from the list on screen may mean deleting for good, which asks first: in the trash, or in a search. */
function listMayDeleteForever(client: QueryClient) {
  const { view, search } = useUi.getState();
  if (search.trim() !== "") return true;
  if (view.kind !== "folder") return false;
  const folder = client.getQueryData<Folder[]>(queryKeys.folders)?.find((each) => each.id === view.folderId);
  return !folder || folder.role === "trash";
}

/**
 * Moves mail into the trash, with undo. Mail that already lies there goes for good, but only
 * after Nyu asked. The mail leaves the screen at once and Nyu plays while the server works;
 * should the server refuse, it comes back with an error. `leave` runs right before it leaves;
 * `threadIds` are the list's rows that go with it, kept out until the server answered.
 * Resolves whether the mail left, without waiting for the server.
 */
export async function trashMail(
  client: QueryClient,
  messages: Message[] | Promise<Message[]>,
  { leave, threadIds = [] }: { leave?: () => void; threadIds?: string[] } = {},
) {
  const refresh = () => invalidateMail(client);
  let gone = false;
  const go = () => {
    if (gone) return;
    gone = true;
    leave?.();
    useUi.getState().holdThreads(threadIds);
  };
  const fail = (error: unknown) => {
    toast(error instanceof Error ? error.message : String(error), "error");
    useUi.getState().releaseThreads(threadIds);
    void refresh();
    return false;
  };
  // Rows leave before their messages are loaded, unless Nyu might have to ask first.
  if (threadIds.length > 0 && !listMayDeleteForever(client)) go();
  let list: Message[];
  let forever: boolean;
  try {
    list = await messages;
    const folders = await client.ensureQueryData({
      queryKey: queryKeys.folders,
      queryFn: () => backend().listFolders(),
    });
    forever = inTrash(list, folders);
  } catch (error) {
    return fail(error);
  }
  const ids = list.map((message) => message.id);
  if (forever && !(await confirmDeleteForever(ids.length))) {
    useUi.getState().releaseThreads(threadIds);
    return false;
  }
  go();
  hideMessages(client, ids);
  countOut(client, list);
  playNyu(forever ? "deleted" : "trashed");
  void (async () => {
    try {
      if (forever) {
        const count = await backend().deleteForever(ids);
        toast(translate("toast.deletedForever", { count }), "success");
      } else {
        announceMove(await backend().trash(ids), translate("toast.trashed"), refresh);
      }
      // The rows stay out until the lists loaded without them.
      await refresh();
      useUi.getState().releaseThreads(threadIds);
    } catch (error) {
      fail(error);
    }
  })();
  return true;
}

/** Actions on messages with cache invalidation and friendly feedback. */
export function useMessageActions() {
  const { t } = useT();
  const client = useQueryClient();
  const invalidate = () => invalidateMail(client);

  const run = async (action: () => Promise<void>, success?: string) => {
    try {
      await action();
      if (success) toast(success, "success");
    } catch (error) {
      toast(error instanceof Error ? error.message : String(error), "error");
    } finally {
      await invalidate();
    }
  };

  /**
   * Moves mail and offers to put it back (also with "z"). `restore` runs when the move failed or
   * is undone, e.g. to show the rows the list hid right away.
   */
  const moveWithUndo = async (
    ids: string[],
    move: () => Promise<MovedMessage[]>,
    success: string,
    cameo?: CameoName,
    restore?: () => void,
  ) => {
    hideMessages(client, ids);
    try {
      announceMove(await move(), success, invalidate, restore);
      if (cameo) playNyu(cameo);
    } catch (error) {
      restore?.();
      toast(error instanceof Error ? error.message : String(error), "error");
    } finally {
      await invalidate();
    }
  };

  return {
    setFlags: (ids: string[], change: FlagChange) => {
      applyFlags(client, ids, change);
      return run(() => backend().setFlags(ids, change));
    },
    archive: (ids: string[]) => moveWithUndo(ids, () => backend().archive(ids), t("toast.archived"), "archived"),
    /** Into the trash, or out of it for good after asking; see `trashMail`. */
    trash: (messages: Message[] | Promise<Message[]>, options?: Parameters<typeof trashMail>[2]) =>
      trashMail(client, messages, options),
    /** `folder.name` is the path as the sidebar shows it; `count` what the toast counts (default: the messages). */
    move: (
      ids: string[],
      folder: { id: string; name: string },
      options: { count?: number; restore?: () => void } = {},
    ) =>
      moveWithUndo(
        ids,
        () => backend().moveMessages(ids, folder.id),
        t("toast.movedCount", { count: options.count ?? ids.length, folder: folder.name }),
        undefined,
        options.restore,
      ),
    spam: (ids: string[], spam: boolean) =>
      moveWithUndo(ids, () => backend().markSpam(ids, spam), t(spam ? "toast.markedSpam" : "toast.markedNotSpam")),
    refresh: () => run(() => backend().syncNow()),
  };
}

/** Actions on a whole thread straight from the list, without opening it first. */
export function useThreadActions() {
  const client = useQueryClient();
  const actions = useMessageActions();

  const messagesOf = async (thread: ThreadSummary) => {
    const { conversations } = useSettings.getState();
    const detail = await client.fetchQuery({
      queryKey: [...queryKeys.thread, thread.id, conversations],
      queryFn: () => backend().getThread(thread.id, conversations),
    });
    return detail.messages;
  };
  const withMessages = async (thread: ThreadSummary, act: (messages: Message[]) => Promise<unknown>) => {
    try {
      await act(await messagesOf(thread));
    } catch (error) {
      toast(error instanceof Error ? error.message : String(error), "error");
      void invalidateMail(client); // brings back a row hidden for nothing
    }
  };
  const ids = (messages: Message[]) => messages.map((message) => message.id);

  return {
    archive: (thread: ThreadSummary) => {
      hideThreads(client, [thread.id]);
      return withMessages(thread, (messages) => {
        leaveThread(thread.id);
        return actions.archive(ids(messages));
      });
    },
    /** Into junk (and the filter learns where the server does), or back out of it with `spam` false. */
    spam: (thread: ThreadSummary, spam: boolean) => {
      hideThreads(client, [thread.id]);
      return withMessages(thread, (messages) => {
        leaveThread(thread.id);
        return actions.spam(ids(messages), spam);
      });
    },
    trash: (thread: ThreadSummary) =>
      actions.trash(messagesOf(thread), { leave: () => leaveThread(thread.id), threadIds: [thread.id] }),
    toggleRead: (thread: ThreadSummary) =>
      withMessages(thread, (messages) => {
        if (thread.unreadCount > 0) return actions.setFlags(ids(messages), { seen: true });
        // An open thread would mark itself as read again right away.
        if (useUi.getState().selectedThreadId === thread.id) useUi.getState().selectThread(null);
        return actions.setFlags(ids(messages.slice(-1)), { seen: false });
      }),
    toggleFlag: (thread: ThreadSummary) =>
      withMessages(thread, (messages) => actions.setFlags(ids(messages), { flagged: !thread.flagged })),
  };
}

/**
 * Tells the app shell how to look for updates. Mount once, at the root: the shell waits for this
 * before its first automatic check, and it has to come before setup is finished too, or an app that
 * never got past setup would never hear of the version that fixes it.
 */
export function useUpdateSettings() {
  const updateChannel = useSettings((s) => s.updateChannel);
  const updateChecks = useSettings((s) => s.updateChecks);

  useEffect(() => {
    void backend().setUpdateChannel(updateChannel);
  }, [updateChannel]);

  useEffect(() => {
    void backend().setUpdateChecks(updateChecks);
  }, [updateChecks]);
}

/** Keeps queries fresh when the engine reports changes. Mount once. */
export function useBackendEvents() {
  const client = useQueryClient();
  const { t } = useT();
  const runInBackground = useSettings((s) => s.runInBackground);
  const privacyProxy = useSettings((s) => s.privacyProxy);
  const { data: accounts } = useAccounts();
  const businessAccounts = useSettings((s) => s.businessAccounts);

  // Shared mailboxes, found ones too, show in their account's workspace.
  useEffect(() => {
    if (!accounts) return;
    const following = sharedFollowAccounts(accounts, businessAccounts);
    if (following !== businessAccounts) useSettings.setState({ businessAccounts: [...following] });
  }, [accounts, businessAccounts]);

  useEffect(() => {
    void backend().setRunInBackground(runInBackground);
  }, [runInBackground]);

  const notifyShowContent = useSettings((s) => s.notifyShowContent);
  const notifyMuted = useSettings((s) => s.notifyMuted);
  const codeOnLockScreen = useSettings((s) => s.notifyCodeOnLockScreen);
  const notifyShipments = useSettings((s) => s.notifyShipments);
  const notifyNews = useSettings((s) => s.notifyNews);
  const quietHours = useSettings((s) => s.quietHours);
  // Muted mailboxes are named by address in the settings and by id where the shell rings.
  const mutedAccounts = useMemo(() => {
    const muted = new Set(notifyMuted);
    return (accounts ?? []).filter((account) => muted.has(accountAddress(account))).map((account) => account.id);
  }, [accounts, notifyMuted]);
  const mutedKey = mutedAccounts.join("\n");
  useEffect(() => {
    void backend()
      .setNotificationPrefs({
        showContent: notifyShowContent,
        newMail: t("push.notification.newMail"),
        hidden: t("push.notification.hidden"),
        many: t("push.notification.many", { n: "{n}" }),
        mutedAccounts: mutedKey ? mutedKey.split("\n") : [],
        quietHours: quietHours.enabled ? { from: quietHours.from, to: quietHours.to, days: quietHours.days } : null,
        codeTitle: t("codes.notification.title"),
        linkTitle: t("codes.notification.linkTitle"),
        copyCode: t("codes.notification.copy"),
        codeOnLockScreen,
        shipments: notifyShipments,
        outForDelivery: t("shipments.notification.outForDelivery"),
        delivered: t("shipments.notification.delivered"),
        readyForPickup: t("shipments.notification.readyForPickup"),
        news: notifyNews,
        newsTitle: t("news.notification.title", { n: "{n}", title: "{title}" }),
        newsCount: t("news.notification.count", { n: "{n}" }),
        approvalTitle: t("approvals.notification.title"),
        approvalHidden: t("approvals.notification.hidden"),
        approvalLook: t("approvals.notification.look"),
        approvalReject: t("approvals.notification.reject"),
        reminderTitle: t("space.reminder.title"),
        reviewTitle: t("space.review.title"),
        reviewBody: t("space.review.notification", { done: "{done}", left: "{left}" }),
        yearReviewTitle: t("space.yearReview.offer"),
        yearReviewBody: t("space.yearReview.notification", { year: "{year}" }),
      })
      .catch(() => {});
  }, [notifyShowContent, t, mutedKey, quietHours, codeOnLockScreen, notifyShipments, notifyNews]);

  // Remote pictures wait for this before they go anywhere. A kept address was checked when it was
  // saved; should the app still turn it down, they stay away rather than leave without it.
  useEffect(() => {
    void backend()
      .setPrivacyProxy(privacyProxy)
      .catch(() => {});
  }, [privacyProxy]);

  // Signatures that came from another device through the settings sync.
  useEffect(
    () =>
      useAccountSync.subscribe((state, previous) => {
        if (state.signaturesTaken !== previous.signaturesTaken) {
          void client.invalidateQueries({ queryKey: queryKeys.signatures });
        }
      }),
    [client],
  );

  useEffect(() => {
    void backend()
      .updateStatus()
      .then((update) => update && useUpdates.getState().setReady(update));
  }, []);

  useEffect(() => {
    // A mailto: link opened UwUMail, now or while it was already running.
    const openMailto = async () => {
      const draft = await backend().takeMailto();
      if (draft) useUi.getState().openCompose({ mode: "new", ...draft });
    };
    void openMailto();
    return backend().subscribe((event) => {
      switch (event.type) {
        case "compose:mailto":
          void openMailto();
          break;
        case "update:ready":
          useUpdates.getState().setReady({ version: event.version, notes: event.notes });
          break;
        case "mail:changed":
          void client.invalidateQueries({ queryKey: queryKeys.threads });
          // The open conversation too: a reply or a draft may have joined it. Unchanged data keeps its objects.
          void client.invalidateQueries({ queryKey: queryKeys.thread });
          void client.invalidateQueries({ queryKey: queryKeys.folders });
          void client.invalidateQueries({ queryKey: queryKeys.verificationCodes });
          // New report mail, or a mailbox's reports now go to the overview.
          void client.invalidateQueries({ queryKey: ["reports"] });
          // New grouped mail, or the groups changed.
          void client.invalidateQueries({ queryKey: queryKeys.senderGroups });
          break;
        case "send:done":
          toast(t("toast.sent"), "success", "sent");
          void client.invalidateQueries({ queryKey: queryKeys.threads });
          break;
        case "send:failed":
          toast(
            t(event.held ? "toast.sendFailedHeld" : "toast.sendFailedKept", { reason: event.reason }),
            "error",
            undefined,
            {
              duration: 15_000,
              action: { label: t("toast.open"), run: () => composeAgain(event.message) },
            },
          );
          void client.invalidateQueries({ queryKey: queryKeys.threads });
          break;
        case "mail:received":
          toast(t("toast.newMail", { count: event.messageIds.length }), "info");
          // The engine asked for the new mail's codes before it said the mail came.
          void client.invalidateQueries({ queryKey: queryKeys.verificationCodes });
          break;
        case "account:status":
          accountStatusChanged(client, event.accountId, event.status);
          break;
        case "accounts:changed":
          void client.invalidateQueries({ queryKey: queryKeys.accounts });
          // Space and the spam filter come and go with the mailboxes.
          void client.invalidateQueries({ queryKey: ["spaceAccounts"] });
          void client.invalidateQueries({ queryKey: ["spam", "accounts"] });
          void client.invalidateQueries({ queryKey: queryKeys.folders });
          void client.invalidateQueries({ queryKey: queryKeys.identities });
          void client.invalidateQueries({ queryKey: queryKeys.serverAccountFeatures });
          void client.invalidateQueries({ queryKey: ["trackerPolicy"] });
          void client.invalidateQueries({ queryKey: queryKeys.verificationCodes });
          void client.invalidateQueries({ queryKey: queryKeys.shipmentAccounts });
          void client.invalidateQueries({ queryKey: queryKeys.receiptAccounts });
          void client.invalidateQueries({ queryKey: [...queryKeys.news, "accounts"] });
          void client.invalidateQueries({ queryKey: ["reports"] });
          void client.invalidateQueries({ queryKey: queryKeys.mcpApprovals });
          break;
        case "calendar:changed":
          void client.invalidateQueries({ queryKey: queryKeys.calendars });
          void client.invalidateQueries({ queryKey: queryKeys.calendarEvents });
          void client.invalidateQueries({ queryKey: queryKeys.calendarAccounts });
          void client.invalidateQueries({ queryKey: ["calendarsAvailable"] });
          void client.invalidateQueries({ queryKey: ["birthdayFeatures"] });
          break;
        case "contacts:changed":
          void client.invalidateQueries({ queryKey: queryKeys.addressBooks });
          void client.invalidateQueries({ queryKey: queryKeys.contacts });
          void client.invalidateQueries({ queryKey: queryKeys.contactsAccounts });
          void client.invalidateQueries({ queryKey: ["contactsAvailable"] });
          void client.invalidateQueries({ queryKey: ["contactPhoto"] });
          // A contact's photo comes first among the pictures for their addresses.
          void refreshSenderPictures(client);
          // Birthdays calendars are made from the contacts.
          void client.invalidateQueries({ queryKey: queryKeys.calendars });
          void client.invalidateQueries({ queryKey: queryKeys.calendarEvents });
          break;
        case "shipments:changed":
          void client.invalidateQueries({ queryKey: queryKeys.shipments });
          break;
        case "receipts:changed":
          void client.invalidateQueries({ queryKey: queryKeys.receipts });
          // The parcels list their receipts in short.
          void client.invalidateQueries({ queryKey: queryKeys.shipments });
          break;
        case "space:changed":
          void client.invalidateQueries({ queryKey: queryKeys.space });
          break;
        case "space:capture":
          useUi.getState().setCaptureOpen(true);
          break;
        case "news:changed":
          // Not the pictures: they never change under their address.
          void client.invalidateQueries({ queryKey: queryKeys.news, predicate: (q) => q.queryKey[1] !== "image" });
          break;
        case "approvals:changed":
          void client.invalidateQueries({ queryKey: queryKeys.mcpApprovals });
          break;
        case "assist:changed":
          for (const key of [
            queryKeys.assistScopes,
            queryKeys.assistFeatures,
            queryKeys.assistProviders,
            queryKeys.assistSettings,
            queryKeys.assistLabels,
            queryKeys.assistLabelLog,
            queryKeys.assistUsage,
            queryKeys.assistConsents,
            // Another provider or model changes what a call would take.
            queryKeys.assistEstimate,
            queryKeys.assistLocalModels,
          ]) {
            void client.invalidateQueries({ queryKey: key });
          }
          // Labels set on new mail show in the list.
          if (event.accountId) void client.invalidateQueries({ queryKey: queryKeys.threads });
          break;
      }
    });
  }, [client, t]);
}

export function flattenThreads(pages: { threads: ThreadSummary[] }[] | undefined): ThreadSummary[] {
  return pages?.flatMap((page) => page.threads) ?? [];
}
