import clsx from "clsx";
import { Button, Icon, IconButton, ICONS, Menu, NavButton, Sheet } from "@uwusuite/design";
import { useCallback, useEffect, useRef, useState } from "react";
import { backend } from "@/backend/backend";
import { playNyu } from "@/components/nyu/cameo";
import type { Identity, OutgoingAttachment, Signature } from "@/backend/types";
import { defaultSignature, withSignature, withoutSignatureMarker } from "@/lib/signatures";
import { useBackLayer } from "@/lib/backStack";
import { isIos, useIsPhone } from "@/lib/device";
import { insertDroppedHtml } from "./droppedHtml";
import { clearLocalDraft, markLocalDraftSaved, saveLocalDraft } from "./localDraft";
import { AccountDot } from "@/components/ui/Avatar";
import { useT } from "@/i18n";
import { formatSize } from "@/lib/format";
import { shortcutHint } from "@/lib/platform";
import { onQuit } from "@/lib/quit";
import { foreignHtml, htmlToPlainText, isSafeLinkTarget, quotableHtml } from "@/lib/safeHtml";
import { useAccounts, useDomainSignatures, useIdentities, useMessageActions, useSenderSignatures } from "@/lib/queries";
import { companyFooterForSender } from "@/lib/localSignatures";
import { activeFirst, sendersByWorkspace } from "@/lib/workspaces";
import { toast } from "@/state/toasts";
import { useSettings } from "@/state/settings";
import { useUi, type ComposeRequest } from "@/state/ui";
import { useWorkspaceName } from "../workspaces/workspaces";
import { initialDraft, replyFrom, type DraftState } from "./draft";
import { RecipientInput } from "./RecipientInput";
import { useInternalDomains } from "./internalOnly";
import { isInternal, undeliverableRecipients } from "@/lib/internalOnly";
import { undoSend } from "./undoSend";
import { SendLaterDialog } from "./SendLater";
import { announceScheduled, useSendLaterInfo } from "./scheduled";
import { ComposeAssistButton, ComposeAssistPanel } from "../assist/ComposeAssist";
import { needsAttachmentReminder } from "./attachmentReminder";
import { useForwardedFiles } from "./forwardFiles";
import { AttachmentReminderDialog } from "./AttachmentReminderDialog";
import { SaveTemplateDialog, TemplatesMenu } from "./TemplatesMenu";
import { fillText, templateHtml, templateValues } from "@/lib/templates";
import type { MailTemplate } from "@/state/settings";
import { AssistForAccount } from "../assist/useAssist";
import { ComposeAiDraftNote } from "../approvals/AiDraftNote";
import { useComposeAssist } from "../assist/useComposeAssist";

/** Quiet for this long after the last change, then the draft goes to the server. */
const DRAFT_SAVE_DELAY = 2500;
/** While someone keeps typing, it still goes at least this often. */
const DRAFT_SAVE_MAX_WAIT = 15_000;

type SaveState = { kind: "idle" } | { kind: "saving" } | { kind: "saved"; at: string } | { kind: "local" };

function readAsBase64(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result).split(",")[1] ?? "");
    reader.onerror = () => reject(reader.error);
    reader.readAsDataURL(file);
  });
}

export function Composer() {
  const request = useUi((s) => s.compose);
  if (!request) return null;
  return <ComposerWindow key={request.key} request={request} />;
}

function ComposerWindow({ request }: { request: ComposeRequest }) {
  const { t, i18n } = useT();
  const { data: allAccounts = [] } = useAccounts();
  const workspaces = useSettings((s) => s.workspaces);
  const activeWorkspace = useSettings((s) => s.activeWorkspace);
  const businessAccounts = useSettings((s) => s.businessAccounts);
  const workspaceName = useWorkspaceName();
  // New mail starts from the first mailbox of the workspace that's open.
  const accounts = workspaces ? activeFirst(allAccounts, activeWorkspace, businessAccounts) : allAccounts;
  const { data: identities } = useIdentities();
  const closeCompose = useUi((s) => s.closeCompose);
  const minimized = useUi((s) => s.composeMinimized);
  const setMinimized = useUi((s) => s.setComposeMinimized);
  const { refresh } = useMessageActions();

  // The draft is created once per compose request (the component is keyed by it).
  const [initial] = useState(() => initialDraft(request, accounts, identities ?? [], t, i18n.language));
  const [draft, setDraft] = useState<DraftState>(initial);
  const accountId = draft.accountId || accounts[0]?.id || "";
  const { data: sendLaterInfo } = useSendLaterInfo(accountId);
  // A mailbox its UwUMail server lets send only to its own domains: outside recipients are marked
  // and the mail isn't sent while they're in it (the engine refuses it too).
  const internalDomains = useInternalDomains(accountId);
  const undeliverable = undeliverableRecipients([...draft.to, ...draft.cc, ...draft.bcc], internalDomains);
  const undeliverableList = undeliverable.map((a) => a.email).join(", ");
  const isUndeliverable = internalDomains
    ? (address: { email: string }) => !isInternal(address.email, internalDomains)
    : undefined;
  /** Why the mail can't go out as addressed: no recipients, or some it can't reach. */
  const recipientProblem =
    draft.to.length + draft.cc.length + draft.bcc.length === 0
      ? t("compose.noRecipients")
      : undeliverable.length > 0
        ? t("compose.internalOnly.blocked", { count: undeliverable.length, list: undeliverableList })
        : null;
  // Show the Cc/Bcc rows when either is set, so a Bcc that arrived (e.g. from a mailto link) is
  // never present but invisible (webmail security audit W-1).
  const [showCc, setShowCc] = useState(initial.cc.length > 0 || initial.bcc.length > 0);
  const [large, setLarge] = useState(false);
  const [attachments, setAttachments] = useState<OutgoingAttachment[]>(request.attachments ?? []);
  const loadingFiles = useForwardedFiles(request, (files) => setAttachments((current) => [...files, ...current]));
  const [sending, setSending] = useState(false);
  const [pickingTime, setPickingTime] = useState(false);
  /** Sending waits for an answer: the text speaks of an attachment, and there is none. */
  const [reminding, setReminding] = useState<{ sendAt?: string } | null>(null);
  /** The template menu, opened from the toolbar or by typing "/" in the text. */
  const [templatesOpen, setTemplatesOpen] = useState<"toolbar" | "slash" | null>(null);
  const [savingTemplate, setSavingTemplate] = useState(false);
  /** The last cursor in the editor, kept while a menu has the focus. */
  const cursor = useRef<Range | null>(null);
  const templatePicked = useRef(false);
  const [error, setError] = useState<string | null>(null);
  const editor = useRef<HTMLDivElement | null>(null);
  /** A drag that started in the editor itself: moving text, not markup from elsewhere. */
  const draggingInside = useRef(false);
  const fileInput = useRef<HTMLInputElement>(null);
  // Signatures: the address's default goes in when the draft starts, or once they've loaded.
  // Own device signatures, else the server's or the domain's (lib/localSignatures).
  const signatures = useSenderSignatures();
  const signatureKind = request.mode === "new" ? "new" : "reply";
  const placement = request.mode === "new" ? "end" : "beforeQuote";
  const emailOf = (account: string, from: string) => from || accounts.find((a) => a.id === account)?.email || "";
  // The servers' signatures per domain; the composer may have stopped waiting for them (queries.ts).
  const { data: domainSignatures, isPending: serversPending } = useDomainSignatures();
  const [signedAtStart] = useState(() => !request.restore && signatures !== undefined && identities !== undefined);
  const [{ html: initialBody, signed: settledAtStart }] = useState(() => {
    if (!signedAtStart || !signatures) return { html: initial.html, signed: false };
    const from = initial.fromEmail ?? (request.source ? replyFrom(request.source, identities ?? []) : "");
    const signature = defaultSignature(
      signatures,
      emailOf(initial.accountId || accounts[0]?.id || "", from),
      signatureKind,
    );
    // Without one yet, a server's may still come: only then is the signature settled.
    return signature
      ? { html: withSignature(initial.html, signature, placement), signed: true }
      : { html: initial.html, signed: !serversPending };
  });
  const signatureAdded = useRef(settledAtStart);
  /** Still the automatic signature, so changing the sender changes it too. */
  const autoSignature = useRef(true);
  // The body lives outside React, so it survives minimizing (the editor unmounts meanwhile).
  const body = useRef(initialBody);
  const [edits, setEdits] = useState(0);
  const phone = useIsPhone();
  /** iPhone: an iOS sheet with Abbrechen | title | Senden, as in iOS Mail. */
  const iosSheet = phone && isIos;
  // On the phone the back gesture shrinks the draft to a bar instead of losing it.
  useBackLayer(phone && !minimized, () => setMinimized(true));

  const inReplyTo = request.mode === "forward" ? undefined : (request.restore?.inReplyTo ?? request.source?.id);
  /** This draft's copy on the device (localDraft). */
  const localId = request.restore?.localId ?? String(request.key);
  // Drafts: changed since the last save, the key of the server copy and where it lives.
  const dirty = useRef(request.restore?.savedToServer === false);
  const draftKey = useRef(request.restore?.draftKey);
  const savedAccount = useRef(request.restore?.draftKey ? request.restore.accountId : undefined);
  const lastSave = useRef(0);
  const saving = useRef<Promise<void>>(Promise.resolve());
  /** Sent or thrown away: nothing may save the draft again. */
  const finished = useRef(false);
  const [saveState, setSaveState] = useState<SaveState>({ kind: "idle" });

  /** Puts `signature` in place of the current one (null removes it). Only touches the editor, not React state. */
  const applySignature = useCallback(
    (signature: Signature | null) => {
      const next = withSignature(editor.current?.innerHTML ?? body.current, signature, placement);
      body.current = next;
      if (editor.current) editor.current.innerHTML = next;
    },
    [placement],
  );
  // Until someone picks a sender, a reply comes from the address it was sent to (also once the addresses load).
  const fromEmail = draft.fromEmail ?? (request.source ? replyFrom(request.source, identities ?? []) : "");
  const senderEmail = emailOf(accountId, fromEmail);
  // The server appends the domain's mandatory company footer on sending; the composer only says so.
  const companyFooter = companyFooterForSender(domainSignatures, accountId, senderEmail);
  useEffect(() => {
    if (signatureAdded.current || request.restore || !signatures || !identities || dirty.current) return;
    const signature = defaultSignature(signatures, senderEmail, signatureKind);
    // Nothing yet while a server's signatures are still on their way: they may bring one, and it
    // goes in as long as the draft is untouched.
    if (!signature && serversPending) return;
    signatureAdded.current = true;
    if (signature) applySignature(signature);
  }, [signatures, identities, senderEmail, signatureKind, request.restore, applySignature, serversPending]);
  useEffect(() => {
    const remember = () => {
      const selection = window.getSelection();
      if (!selection?.rangeCount || !editor.current) return;
      const range = selection.getRangeAt(0);
      if (editor.current.contains(range.commonAncestorContainer)) cursor.current = range.cloneRange();
    };
    document.addEventListener("selectionchange", remember);
    return () => document.removeEventListener("selectionchange", remember);
  }, []);
  const latest = useRef({ draft, accountId, attachments, fromEmail });
  useEffect(() => {
    latest.current = { draft, accountId, attachments, fromEmail };
  });

  const localCopy = useCallback(
    (savedToServer: boolean) => {
      const { draft: current } = latest.current;
      saveLocalDraft({
        localId,
        mode: request.mode,
        accountId: latest.current.accountId,
        fromEmail: latest.current.fromEmail || undefined,
        to: current.to,
        cc: current.cc,
        bcc: current.bcc,
        subject: current.subject,
        html: body.current,
        inReplyTo,
        draftKey: draftKey.current,
        savedToServer,
      });
    },
    [request.mode, inReplyTo, localId],
  );

  /** Saves the draft into the Drafts folder, one save after the other. */
  const saveDraft = useCallback(() => {
    const run = async () => {
      if (!dirty.current || finished.current) return;
      dirty.current = false;
      lastSave.current = Date.now();
      const { draft: current, accountId: account, attachments: files } = latest.current;
      const html = quotableHtml(editor.current?.innerHTML ?? body.current);
      setSaveState({ kind: "saving" });
      try {
        const saved = await backend().saveDraft({
          accountId: account,
          fromEmail: latest.current.fromEmail || undefined,
          to: current.to,
          cc: current.cc,
          bcc: current.bcc,
          subject: current.subject,
          html,
          text: htmlToPlainText(html),
          inReplyTo,
          attachments: files,
          draftKey: draftKey.current,
        });
        // Written from another mailbox now: the old copy goes.
        const previous = savedAccount.current;
        if (previous && previous !== account)
          void backend()
            .deleteDraft(previous, saved.draftKey)
            .catch(() => {});
        draftKey.current = saved.draftKey;
        savedAccount.current = account;
        if (!dirty.current) markLocalDraftSaved(localId, saved.draftKey, saved.messageId ?? undefined);
        setSaveState({ kind: "saved", at: saved.savedAt });
      } catch {
        // Kept on this device; the next change or closing tries again.
        dirty.current = true;
        setSaveState({ kind: "local" });
      }
    };
    saving.current = saving.current.then(run);
    return saving.current;
  }, [inReplyTo, localId]);

  const changed = () => {
    dirty.current = true;
  };

  // The AI assistant: its answer goes into the draft only on a click.
  const assist = useComposeAssist({
    accountId,
    editor,
    body,
    subject: draft.subject,
    replyToEmailId: inReplyTo ?? null,
    onChanged: (html) => {
      body.current = html;
      setError(null);
      changed();
      setEdits((count) => count + 1);
    },
  });

  useEffect(() => {
    if (!dirty.current || finished.current) return;
    const local = window.setTimeout(() => localCopy(false), 500);
    const sinceSave = Date.now() - lastSave.current;
    const server = window.setTimeout(
      () => void saveDraft(),
      Math.max(0, Math.min(DRAFT_SAVE_DELAY, DRAFT_SAVE_MAX_WAIT - sinceSave)),
    );
    return () => {
      window.clearTimeout(local);
      window.clearTimeout(server);
    };
  }, [draft, edits, attachments, localCopy, saveDraft]);

  // Replaced by another compose window or closed from elsewhere: nothing typed gets lost.
  useEffect(
    () => () => {
      if (dirty.current && !finished.current) {
        localCopy(false);
        void saveDraft();
      }
    },
    [localCopy, saveDraft],
  );

  // UwUMail is quitting (⌘Q, the Dock, logging out): what was typed since the last save goes to the
  // Drafts folder first, and stays on this device in case that fails.
  useEffect(
    () =>
      onQuit(async () => {
        if (!dirty.current || finished.current) return;
        localCopy(false);
        await saveDraft();
      }),
    [localCopy, saveDraft],
  );

  /** Closes the window; the draft stays in the Drafts folder. */
  const close = () => {
    // While it is being sent the window stays: a failure has to show up in it.
    if (finished.current) return;
    const worthKeeping = dirty.current || draftKey.current !== undefined;
    closeCompose();
    if (!worthKeeping) {
      clearLocalDraft(localId);
      return;
    }
    if (dirty.current) localCopy(false);
    void saveDraft().then(() => {
      if (dirty.current) {
        toast(t("toast.draftLocal"), "error");
      } else {
        clearLocalDraft(localId);
        toast(t("toast.draftSaved"), "success");
      }
    });
  };

  /** Throws the draft away, also from the Drafts folder. */
  const discard = () => {
    if (finished.current) return;
    const hadDraft = draftKey.current !== undefined || dirty.current;
    finished.current = true;
    clearLocalDraft(localId);
    closeCompose();
    // After a save that may still be on its way, so it can't bring the draft back.
    void saving.current.then(async () => {
      const key = draftKey.current;
      const account = savedAccount.current;
      if (key && account)
        await backend()
          .deleteDraft(account, key)
          .catch(() => {});
    });
    if (hadDraft) toast(t("toast.draftDiscarded"));
  };

  useEffect(() => {
    if (request.mode !== "new") {
      editor.current?.focus();
      const selection = window.getSelection();
      if (editor.current && selection) {
        selection.selectAllChildren(editor.current);
        selection.collapseToStart();
      }
    }
  }, [initial, request.mode]);

  // Every address to send from; before they load, each mailbox's own.
  const senders =
    identities ??
    accounts.map((a) => ({
      id: a.id,
      accountId: a.id,
      email: a.email,
      name: a.displayName,
      primary: true,
      fromServer: false,
    }));
  const senderOption = (s: Identity) => (
    <option key={s.id} value={senderKey(s.accountId, s.primary ? "" : s.email)}>
      {s.name || accounts.find((a) => a.id === s.accountId)?.displayName} &lt;{s.email}&gt;
    </option>
  );

  const pickSignature = (signature: Signature | null) => {
    autoSignature.current = false;
    applySignature(signature);
    changed();
    setEdits((count) => count + 1);
  };

  const update = (patch: Partial<DraftState>) => {
    setError(null);
    changed();
    setDraft((current) => ({ ...current, ...patch }));
  };

  const format = (command: "bold" | "italic" | "insertUnorderedList" | "createLink") => {
    editor.current?.focus();
    if (command === "createLink") {
      const url = window.prompt(t("compose.linkPrompt"), "https://");
      if (url && isSafeLinkTarget(url)) document.execCommand("createLink", false, url.trim());
      return;
    }
    document.execCommand(command);
  };

  /** Puts a template in at the cursor (in place of the "/" that opened the menu); the subject only when empty. */
  const insertTemplate = (template: MailTemplate, fromSlash: boolean) => {
    const node = editor.current;
    if (!node) return;
    const sender = senders.find(
      (s) => s.accountId === accountId && s.email.toLowerCase() === senderEmail.toLowerCase(),
    );
    const values = templateValues({
      to: draft.to,
      myName: sender?.name || accounts.find((a) => a.id === accountId)?.displayName || "",
      language: i18n.language,
    });
    const html = templateHtml(template.html, values);
    const range =
      cursor.current && node.contains(cursor.current.startContainer) && node.contains(cursor.current.endContainer)
        ? cursor.current
        : null;
    const selection = window.getSelection();
    node.focus();
    if (range && selection) {
      const { startContainer, startOffset } = range;
      if (
        fromSlash &&
        range.collapsed &&
        startContainer.nodeType === Node.TEXT_NODE &&
        startOffset > 0 &&
        startContainer.textContent?.[startOffset - 1] === "/"
      ) {
        range.setStart(startContainer, startOffset - 1);
      }
      selection.removeAllRanges();
      selection.addRange(range);
      document.execCommand("insertHTML", false, html);
    } else {
      // No cursor in the text yet: at the top, above the signature and any quote.
      node.innerHTML = html + node.innerHTML;
    }
    body.current = node.innerHTML;
    setEdits((count) => count + 1);
    if (!draft.subject.trim() && template.subject.trim()) update({ subject: fillText(template.subject, values) });
    else {
      setError(null);
      changed();
    }
  };

  /** Sends now (after the undo window), or at `sendAt`: on the UwUMail server or from this device's outbox. */
  const send = async (sendAt?: string, remindedAlready = false) => {
    // Already on its way (a second Ctrl+Enter): one mail, not two.
    if (finished.current) return;
    if (loadingFiles) return;
    if (recipientProblem) {
      setError(recipientProblem);
      return;
    }
    // Before the undo window too: undoing is for second thoughts, this is for a forgotten file.
    if (
      !remindedAlready &&
      needsAttachmentReminder(
        editor.current?.innerHTML ?? body.current,
        attachments.length,
        useSettings.getState().attachmentReminder,
      )
    ) {
      setReminding({ sendAt });
      return;
    }
    // What people paste can carry forms or remote content; send only the safe part.
    const html = withoutSignatureMarker(quotableHtml(editor.current?.innerHTML ?? body.current));
    setSending(true);
    finished.current = true;
    /** Another mail was opened in the composer while this one was being sent. */
    const replaced = () => useUi.getState().compose?.key !== request.key;
    try {
      await saving.current;
      const message = {
        accountId,
        fromEmail: fromEmail || undefined,
        to: draft.to,
        cc: draft.cc,
        bcc: draft.bcc,
        subject: draft.subject,
        html,
        text: htmlToPlainText(html),
        inReplyTo,
        attachments,
        draftKey: savedAccount.current === accountId ? draftKey.current : undefined,
      };
      const scheduled = sendAt ? await backend().sendLater(message, sendAt) : null;
      const delay = scheduled ? 0 : useSettings.getState().undoSendSeconds;
      const queued = delay > 0 ? await backend().queueSend(message, delay) : null;
      if (!queued && !scheduled) await backend().send(message);
      // Written in another mailbox before: sending there doesn't remove that copy.
      if (draftKey.current && savedAccount.current && savedAccount.current !== accountId) {
        void backend()
          .deleteDraft(savedAccount.current, draftKey.current)
          .catch(() => {});
      }
      clearLocalDraft(localId);
      if (!replaced()) closeCompose();
      // Off it goes: Nyu waves the letter goodbye right away, also while it can still be taken back.
      playNyu("sent");
      if (scheduled) {
        announceScheduled(scheduled, accountId);
      } else if (queued) {
        // It goes out when the toast does; "sent" follows from the engine (send:done).
        toast(t("toast.sending"), "info", undefined, {
          duration: delay * 1000,
          countdownTo: new Date(Date.now() + delay * 1000).toISOString(),
          action: { label: t("toast.undo"), run: () => void undoSend(queued.id) },
        });
      } else {
        toast(t("toast.sent"), "success", "sent");
        void refresh();
      }
    } catch (reason) {
      finished.current = false;
      const failed = t("toast.sendFailed", { reason: reason instanceof Error ? reason.message : String(reason) });
      setError(failed);
      if (replaced()) {
        // Its window is gone, so the mail goes back to the drafts.
        dirty.current = true;
        localCopy(false);
        void saveDraft();
        toast(failed, "error");
      } else if (useUi.getState().composeMinimized) toast(failed, "error");
    } finally {
      setSending(false);
    }
  };

  // The button that minimised or reopened the draft is gone by then: the focus goes along.
  const bar = useRef<HTMLButtonElement>(null);
  const frameRef = useRef<HTMLElement>(null);
  const wasMinimized = useRef(minimized);
  useEffect(() => {
    if (wasMinimized.current === minimized) return;
    wasMinimized.current = minimized;
    if (document.activeElement === document.body) (minimized ? bar : frameRef).current?.focus();
  }, [minimized]);

  const title =
    draft.subject ||
    t(request.mode === "forward" ? "compose.forward" : request.mode === "new" ? "compose.new" : "compose.reply");
  const account = accounts.find((a) => a.id === accountId);

  if (minimized && phone) {
    const names = [...draft.to, ...draft.cc, ...draft.bcc].map((a) => a.name || a.email).join(", ");
    return (
      <div className="fixed inset-x-3 bottom-[84px] z-30 flex animate-slide-up items-center gap-2 rounded-2xl bg-toast py-1.5 pr-1.5 pl-4 text-toast-ink shadow-float dark:bg-elevated dark:text-ink">
        <Icon icon={ICONS.compose} className="shrink-0 text-toast-accent dark:text-accent" />
        <button ref={bar} type="button" onClick={() => setMinimized(false)} className="min-w-0 flex-1 py-1 text-left">
          <span className="block truncate text-[13.5px] font-bold">
            {names ? t("mobile.draft.to", { names }) : title}
            {names && draft.subject ? `: ${draft.subject}` : ""}
          </span>
          <span className="block text-[12px] opacity-70">{t("mobile.draft.continue")}</span>
        </button>
        <button
          type="button"
          onClick={discard}
          aria-label={t("compose.discard")}
          title={t("compose.discard")}
          className="grid size-10 shrink-0 place-items-center rounded-full hover:bg-current/10"
        >
          <Icon icon={ICONS.close} />
        </button>
      </div>
    );
  }

  if (minimized) {
    return (
      <button
        ref={bar}
        type="button"
        onClick={() => setMinimized(false)}
        className="fixed right-6 bottom-0 z-40 flex h-12 w-80 items-center gap-3 rounded-t-2xl bg-toast px-4 text-left text-[13.5px] font-semibold text-toast-ink shadow-float dark:bg-elevated dark:text-ink"
      >
        <Icon icon={ICONS.compose} className="text-toast-accent dark:text-accent" />
        <span className="min-w-0 flex-1 truncate">{title}</span>
        <Icon icon={ICONS.expand} className="rotate-180" />
      </button>
    );
  }

  const frame = (
    <section
      ref={frameRef}
      tabIndex={-1}
      role={iosSheet ? undefined : "dialog"}
      aria-label={iosSheet ? undefined : title}
      onKeyDown={(event) => {
        if ((event.metaKey || event.ctrlKey) && event.key === "Enter") {
          event.preventDefault();
          void send();
        }
        if ((event.metaKey || event.ctrlKey) && event.shiftKey && event.key.toLowerCase() === "d") {
          event.preventDefault();
          discard();
        }
        if (event.key === "Escape") setMinimized(true);
      }}
      className={clsx(
        "flex flex-col overflow-hidden outline-none",
        !iosSheet && "fixed z-40 animate-slide-up bg-surface",
        iosSheet
          ? "h-full"
          : phone
            ? "inset-0"
            : large
              ? "inset-x-[max(24px,calc(50vw-460px))] top-10 bottom-10 rounded-[22px] border border-line shadow-float"
              : "right-6 bottom-6 h-[min(620px,calc(100vh-48px))] w-[min(580px,calc(100vw-48px))] rounded-[22px] border border-line shadow-float",
      )}
    >
      {!iosSheet && (
        <header
          className={clsx(
            "flex items-center gap-1 bg-toast pr-2 text-toast-ink dark:bg-elevated dark:text-ink",
            phone ? "py-1.5 pl-1.5" : "py-2 pl-5",
          )}
        >
          {phone && (
            <button
              type="button"
              onClick={() => setMinimized(true)}
              aria-label={t("compose.minimize")}
              title={t("compose.minimize")}
              className="grid size-10 place-items-center rounded-full hover:bg-current/10"
            >
              <Icon icon={ICONS.back} size="lg" />
            </button>
          )}
          <h2 className="min-w-0 flex-1 truncate text-[14px] font-bold">{title}</h2>
          {!phone && (
            <>
              <button
                type="button"
                onClick={() => setMinimized(true)}
                aria-label={t("compose.minimize")}
                title={t("compose.minimize")}
                className="grid size-8 place-items-center rounded-full hover:bg-current/10"
              >
                <Icon icon={ICONS.expand} />
              </button>
              <button
                type="button"
                onClick={() => setLarge(!large)}
                aria-label={t(large ? "compose.minimize" : "compose.expand")}
                title={t(large ? "compose.minimize" : "compose.expand")}
                className="grid size-8 place-items-center rounded-full hover:bg-current/10"
              >
                {large ? <Icon icon={ICONS.exitFullscreen} /> : <Icon icon={ICONS.fullscreen} />}
              </button>
            </>
          )}
          <button
            type="button"
            onClick={close}
            aria-label={t("compose.close")}
            title={t("compose.close")}
            className="grid size-8 place-items-center rounded-full hover:bg-current/10"
          >
            <Icon icon={ICONS.close} />
          </button>
        </header>
      )}

      {senders.length > 1 && (
        <div className="flex h-11 items-center gap-2 border-b border-hairline px-4">
          <label htmlFor="compose-from" className="w-14 shrink-0 text-[13px] font-semibold text-muted">
            {t("compose.from")}
          </label>
          {account && <AccountDot color={account.color} />}
          <select
            id="compose-from"
            value={senderKey(accountId, fromEmail)}
            onChange={(event) => {
              const sender = senders.find(
                (s) => senderKey(s.accountId, s.primary ? "" : s.email) === event.target.value,
              );
              if (!sender) return;
              if (autoSignature.current && signatures) {
                applySignature(defaultSignature(signatures, sender.email, signatureKind) ?? null);
              }
              update({ accountId: sender.accountId, fromEmail: sender.primary ? "" : sender.email });
            }}
            className="h-9 min-w-0 flex-1 bg-transparent text-[14px] outline-none"
          >
            {workspaces
              ? sendersByWorkspace(senders, activeWorkspace, businessAccounts).map((group) => (
                  <optgroup key={group.workspace} label={workspaceName(group.workspace)}>
                    {group.senders.map(senderOption)}
                  </optgroup>
                ))
              : senders.map(senderOption)}
          </select>
        </div>
      )}

      {companyFooter && (
        <p className="border-b border-hairline px-4 py-1.5 text-[12px] text-muted" data-testid="company-footer-note">
          {t("compose.companyFooter")}
        </p>
      )}

      {request.restore?.aiDraft && <ComposeAiDraftNote draft={request.restore.aiDraft} />}

      {internalDomains && (
        <div
          aria-live="polite"
          data-testid="internal-only-note"
          className="flex items-start gap-2 border-b border-hairline px-4 py-1.5 text-[12px] text-muted"
        >
          <Icon icon={ICONS.server} size="xs" className="mt-0.5 shrink-0" />
          <div className="min-w-0">
            <p>
              {t("compose.internalOnly.note")}
              {internalDomains.length > 0 && internalDomains.length <= 3 && (
                <> {t("compose.internalOnly.domains", { list: internalDomains.join(", ") })}</>
              )}
            </p>
            {undeliverable.length > 0 && (
              <p className="font-medium text-danger-ink">
                {t("compose.internalOnly.blocked", { count: undeliverable.length, list: undeliverableList })}
              </p>
            )}
          </div>
        </div>
      )}

      <div className="relative">
        <RecipientInput
          label={t("compose.to")}
          value={draft.to}
          onChange={(to) => update({ to })}
          autoFocus={request.mode !== "reply" && request.mode !== "replyAll"}
          isUndeliverable={isUndeliverable}
        />
        {!showCc && (
          <button
            type="button"
            onClick={() => setShowCc(true)}
            className="absolute top-2.5 right-4 rounded-full px-2 py-1 text-[12px] font-semibold text-muted hover:bg-accent-tint hover:text-accent-ink"
          >
            {t("compose.showCcBcc")}
          </button>
        )}
      </div>
      {showCc && (
        <>
          <RecipientInput
            label={t("compose.cc")}
            value={draft.cc}
            onChange={(cc) => update({ cc })}
            isUndeliverable={isUndeliverable}
          />
          <RecipientInput
            label={t("compose.bcc")}
            value={draft.bcc}
            onChange={(bcc) => update({ bcc })}
            isUndeliverable={isUndeliverable}
          />
        </>
      )}
      <div className="uwu-bare-field flex h-11 items-center gap-2 border-b border-hairline px-4">
        <label htmlFor="compose-subject" className="w-14 shrink-0 text-[13px] font-semibold text-muted">
          {t("compose.subject")}
        </label>
        <input
          id="compose-subject"
          value={draft.subject}
          onChange={(event) => update({ subject: event.target.value })}
          className="h-9 min-w-0 flex-1 bg-transparent text-[14px] font-semibold outline-none"
        />
      </div>

      <div className="relative min-h-0 flex-1 overflow-y-auto">
        <div
          ref={(node) => {
            editor.current = node;
            // Clean the restored body too, so nothing remote survives a re-mount (webmail security audit W-2).
            if (node && node.innerHTML === "") node.innerHTML = quotableHtml(body.current);
          }}
          contentEditable
          role="textbox"
          aria-multiline
          aria-label={t("compose.placeholder")}
          data-placeholder={t("compose.placeholder")}
          onKeyDown={(event) => {
            // "/" at the start of a line or after a space offers the templates; the "/" stays
            // unless one is picked.
            if (event.key !== "/" || event.metaKey || event.ctrlKey || event.altKey) return;
            if (Object.keys(useSettings.getState().templates).length === 0) return;
            const selection = window.getSelection();
            const range = selection?.rangeCount ? selection.getRangeAt(0) : null;
            if (!range?.collapsed) return;
            const before =
              range.startContainer.nodeType === Node.TEXT_NODE
                ? (range.startContainer.textContent ?? "").slice(0, range.startOffset)
                : "";
            if (before !== "" && !/\s$/.test(before)) return;
            // After the browser typed it, so the cursor sits behind the "/".
            requestAnimationFrame(() => {
              const typed = window.getSelection();
              if (typed?.rangeCount) cursor.current = typed.getRangeAt(0).cloneRange();
              templatePicked.current = false;
              setTemplatesOpen("slash");
            });
          }}
          onPaste={(event) => {
            // Pasted mail HTML goes through the same cleaner as saving and sending, so a remote
            // image (a tracking pixel) copied out of a message does not load from the app page
            // (webmail security audit W-2). Files/images with no markup are left to the browser.
            const html = event.clipboardData.getData("text/html");
            const text = event.clipboardData.getData("text/plain");
            if (!html && !text) return;
            event.preventDefault();
            const cleaned = html
              ? quotableHtml(html, { foreign: true })
              : text
                  .replace(/[&<>]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;" })[c]!)
                  .replace(/\r?\n/g, "<br>");
            document.execCommand("insertHTML", false, cleaned);
            setError(null);
            changed();
            body.current = event.currentTarget.innerHTML;
            setEdits((count) => count + 1);
          }}
          onDragStart={() => {
            draggingInside.current = true;
          }}
          onDragEnd={() => {
            draggingInside.current = false;
          }}
          onDrop={(event) => {
            // Moving text inside the draft stays the browser's job; markup from elsewhere is cleaned.
            if (draggingInside.current || !insertDroppedHtml(event, foreignHtml)) return;
            setError(null);
            changed();
            body.current = event.currentTarget.innerHTML;
            setEdits((count) => count + 1);
          }}
          onInput={(event) => {
            setError(null);
            changed();
            body.current = event.currentTarget.innerHTML;
            setEdits((count) => count + 1);
          }}
          className="min-h-full px-5 py-4 text-[14.5px] leading-relaxed outline-none empty:before:pointer-events-none empty:before:text-faint empty:before:content-[attr(data-placeholder)] [&_a]:text-accent-ink [&_a]:underline [&_blockquote]:my-2 [&_blockquote]:border-l-[3px] [&_blockquote]:border-accent-tint-strong [&_blockquote]:pl-3 [&_blockquote]:text-muted [&_p]:min-h-[1.4em] [&_ul]:list-disc [&_ul]:pl-6"
        />
      </div>

      {assist.open && (
        <AssistForAccount accountId={accountId}>
          <ComposeAssistPanel
            key={assist.open.key}
            start={assist.open.start}
            context={assist.open.context}
            subjectEmpty={!draft.subject.trim()}
            onInsert={(text) => assist.apply("insert", text)}
            onReplace={(text) => assist.apply("replace", text)}
            onSubject={(subject) => update({ subject })}
            onClose={assist.close}
          />
        </AssistForAccount>
      )}

      {attachments.length > 0 && (
        <ul className="flex flex-wrap gap-2 border-t border-hairline px-4 py-2">
          {attachments.map((attachment, index) => (
            <li
              key={`${attachment.filename}-${index}`}
              className="flex h-8 items-center gap-2 rounded-full bg-canvas pr-1 pl-3 text-[12.5px]"
            >
              <Icon icon={ICONS.attachment} size="xs" className="text-muted" />
              <span className="max-w-[180px] truncate font-semibold">{attachment.filename}</span>
              <span className="text-muted">{formatSize(attachment.size, i18n.language)}</span>
              <button
                type="button"
                aria-label={t("compose.removeAttachment", { name: attachment.filename })}
                onClick={() => {
                  changed();
                  setAttachments(attachments.filter((_, i) => i !== index));
                }}
                className="grid size-6 place-items-center rounded-full hover:bg-accent-tint"
              >
                <Icon icon={ICONS.close} size="xs" />
              </button>
            </li>
          ))}
        </ul>
      )}

      {error && (
        <p
          role="alert"
          className="mx-4 mb-2 rounded-xl bg-danger-tint px-3 py-2 text-[13px] font-medium text-danger-ink"
        >
          {error}
        </p>
      )}

      {/* A phone has no room for everything in one row: the formatting tools get their own below. */}
      <footer className="flex flex-wrap items-center gap-1 border-t border-hairline px-3 py-2.5">
        {!iosSheet && (
          <Button
            variant="primary"
            icon={ICONS.send}
            busy={sending || loadingFiles}
            onClick={() => void send()}
            title={shortcutHint(t("compose.send"), "CmdOrCtrl+Enter", i18n.language)}
          >
            {sending ? t("compose.sending") : t("compose.send")}
          </Button>
        )}
        <IconButton
          icon={ICONS.sendLater}
          size="sm"
          label={t("compose.later.open")}
          disabled={sending || loadingFiles || !sendLaterInfo}
          onClick={() => {
            if (recipientProblem) {
              setError(recipientProblem);
              return;
            }
            setPickingTime(true);
          }}
        />
        <div onKeyDown={(event) => event.stopPropagation()}>
          <AttachmentReminderDialog
            open={reminding !== null}
            onClose={() => setReminding(null)}
            onAttach={() => {
              setReminding(null);
              fileInput.current?.click();
            }}
            onSend={() => {
              const sendAt = reminding?.sendAt;
              setReminding(null);
              void send(sendAt, true);
            }}
          />
          <SaveTemplateDialog
            open={savingTemplate}
            subject={draft.subject}
            html={() => editor.current?.innerHTML ?? body.current}
            onClose={() => setSavingTemplate(false)}
          />
        </div>
        {sendLaterInfo && (
          // Keys in the dialog are its own: Escape must not shrink the composer behind it.
          <div onKeyDown={(event) => event.stopPropagation()}>
            <SendLaterDialog
              open={pickingTime}
              info={sendLaterInfo}
              onClose={() => setPickingTime(false)}
              onPick={(sendAt) => {
                setPickingTime(false);
                void send(sendAt);
              }}
            />
          </div>
        )}
        <span className="mx-1.5 h-5 w-px bg-line phone:hidden" aria-hidden />
        <div className="flex items-center gap-1 phone:order-last phone:w-full phone:justify-between phone:pt-1">
          <IconButton
            icon={ICONS.bold}
            size="sm"
            label={t("compose.bold")}
            onMouseDown={(e) => e.preventDefault()}
            onClick={() => format("bold")}
          />
          <IconButton
            icon={ICONS.italic}
            size="sm"
            label={t("compose.italic")}
            onMouseDown={(e) => e.preventDefault()}
            onClick={() => format("italic")}
          />
          <IconButton
            icon={ICONS.bulletList}
            size="sm"
            label={t("compose.list")}
            onMouseDown={(e) => e.preventDefault()}
            onClick={() => format("insertUnorderedList")}
          />
          <IconButton
            icon={ICONS.link}
            size="sm"
            label={t("compose.link")}
            onMouseDown={(e) => e.preventDefault()}
            onClick={() => format("createLink")}
          />
          <IconButton
            icon={ICONS.attachment}
            size="sm"
            label={t("compose.attach")}
            onClick={() => fileInput.current?.click()}
          />
          <Menu
            side="above"
            items={[
              ...(signatures ?? [])
                .filter((signature) => signature.email.toLowerCase() === senderEmail.toLowerCase())
                .map((signature) => ({ label: signature.name, onSelect: () => pickSignature(signature) })),
              { label: t("compose.noSignature"), onSelect: () => pickSignature(null) },
              { label: t("compose.editSignatures"), onSelect: () => useUi.getState().openSettings("signaturesAway") },
            ]}
            trigger={(menu) => (
              <IconButton
                icon={ICONS.signature}
                size="sm"
                label={t("compose.signature")}
                onMouseDown={(e) => e.preventDefault()}
                onClick={menu.toggle}
                aria-haspopup={menu["aria-haspopup"]}
                aria-expanded={menu["aria-expanded"]}
                aria-controls={menu["aria-controls"]}
              />
            )}
          />
          <TemplatesMenu
            open={templatesOpen !== null}
            onOpenChange={(open) => {
              const fromSlash = templatesOpen === "slash";
              setTemplatesOpen(open ? (templatesOpen ?? "toolbar") : null);
              // Closed without a pick after "/": back to typing where it was.
              if (!open && fromSlash) {
                requestAnimationFrame(() => {
                  if (templatePicked.current) return;
                  const range = cursor.current;
                  const selection = window.getSelection();
                  editor.current?.focus();
                  if (range && selection && editor.current?.contains(range.startContainer)) {
                    selection.removeAllRanges();
                    selection.addRange(range);
                  }
                });
              }
            }}
            onPick={(template) => {
              templatePicked.current = true;
              insertTemplate(template, templatesOpen === "slash");
            }}
            onSaveDraft={() => setSavingTemplate(true)}
          />
          {assist.available && <ComposeAssistButton onPick={assist.start} estimate={assist.estimateFor} />}
        </div>
        <input
          ref={fileInput}
          type="file"
          multiple
          hidden
          onChange={async (event) => {
            const files = [...(event.target.files ?? [])];
            event.target.value = "";
            const read = await Promise.allSettled(
              files.map(async (file) => ({
                filename: file.name,
                mimeType: file.type || "application/octet-stream",
                size: file.size,
                source: { kind: "base64" as const, data: await readAsBase64(file) },
              })),
            );
            const added = read.flatMap((file) => (file.status === "fulfilled" ? [file.value] : []));
            const failed = files.filter((_, index) => read[index]!.status === "rejected");
            // Deleted meanwhile, a folder, no permission: the mail must not go out without them unnoticed.
            if (failed.length > 0)
              toast(t("compose.attachFailed", { names: failed.map((file) => file.name).join(", ") }), "error");
            if (added.length === 0) return;
            changed();
            setAttachments((current) => [...current, ...added]);
          }}
        />
        <span className="flex-1" />
        <DraftStatus state={saveState} />
        <IconButton icon={ICONS.delete} size="sm" label={t("compose.discard")} onClick={discard} />
      </footer>
    </section>
  );
  if (!iosSheet) return frame;
  return (
    <Sheet
      open
      onClose={close}
      title={title}
      leading={<NavButton label={t("common.cancel")} text platform="ios" onClick={close} />}
      trailing={
        <NavButton
          label={sending ? t("compose.sending") : t("compose.send")}
          text
          tint
          platform="ios"
          disabled={sending || loadingFiles}
          onClick={() => void send()}
        />
      }
      // The draft is saved on close, but a stray swipe shouldn't end the writing.
      dismissible={false}
      platform="ios"
      // Landscape: keep Abbrechen and Senden clear of the notch side.
      className="[&_.uwu-sheet-body]:pb-[var(--uwu-safe-bottom)] [&_.uwu-sheet-header]:pr-[max(14px,var(--uwu-safe-right))] [&_.uwu-sheet-header]:pl-[max(14px,var(--uwu-safe-left))]"
    >
      {frame}
    </Sheet>
  );
}

function DraftStatus({ state }: { state: SaveState }) {
  const { t, i18n } = useT();
  if (state.kind === "idle") return null;
  const text =
    state.kind === "saving"
      ? t("compose.draftSaving")
      : state.kind === "local"
        ? t("compose.draftLocal")
        : t("compose.draftSaved", {
            time: new Date(state.at).toLocaleTimeString(i18n.language, { hour: "2-digit", minute: "2-digit" }),
          });
  return (
    <span
      role="status"
      className={clsx(
        "mr-1 flex min-w-0 items-center gap-1 text-[12px]",
        state.kind === "local" ? "font-semibold text-danger-ink" : "text-muted",
      )}
    >
      {state.kind === "saved" && <Icon icon={ICONS.done} size="xs" className="shrink-0" />}
      <span className="truncate">{text}</span>
    </span>
  );
}

function senderKey(accountId: string, fromEmail: string) {
  return `${accountId}|${fromEmail.toLowerCase()}`;
}
