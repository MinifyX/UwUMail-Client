import { IconButton, type IconProps, ICONS, Menu, type MenuEntry } from "@uwusuite/design";
import { useQueryClient } from "@tanstack/react-query";
import { useState, type ReactNode } from "react";
import { create } from "zustand";
import { backend } from "@/backend/backend";
import { nativeMobile } from "@/backend/mobile";
import type { Message, ThreadDetail } from "@/backend/types";
import { translate, useT } from "@/i18n";
import { isDone } from "@/lib/assignment";
import { closeThread, inTrash, useAccounts, useCompanyDomain, useFolders, useMessageActions } from "@/lib/queries";
import { groupOf } from "@/lib/senderGroups";
import { isReadOnly } from "@/state/sharedMailboxes";
import { useSettings } from "@/state/settings";
import { toast } from "@/state/toasts";
import { useUi } from "@/state/ui";
import { keepsMarks, marksShown, useAssignActions, useAssignDialog } from "../assign/useAssign";
import {
  assistMenuItem,
  type AssistAction,
  useMessageAssistActions,
  useThreadAssistActions,
} from "../assist/ReaderAssist";
import { contactWithEmail, draftFromSender } from "../contacts/format";
import { startNewContact, useContactsUi } from "../contacts/state";
import { useContactsAvailable, useLoadedContacts } from "../contacts/useContactsData";
import { removeFromGroup, useGroupDialog, useSenderGroups } from "../groups/useSenderGroups";
import { useLabelDirectory } from "../labels/useLabels";
import { MailSourceDialog } from "../news/NewsDialogs";
import { useHasNews } from "../news/useNews";
import { useCanRecognize, useRecognize } from "../shipments/RecognizeParcel";
import { sendToUwudocs, useFilingService } from "../uwudocs/useUwudocs";
import { blockSender, requestMove } from "./selection";
import { requestSnooze, someSnoozed, useSnooze } from "./snooze";

/**
 * Whether an open mail's body shows dark (`true`) or light, by message id; only while the app is
 * dark and the look is decided. Its MessageView writes it, so the one menu can offer the switch too.
 */
export const useBodyLook = create<Record<string, boolean | undefined>>()(() => ({}));

/** Light or dark from now on for every mail of this sender (the chip by the date and the menu). */
export function switchLook(email: string, dark: boolean) {
  useSettings.getState().rememberAppearance(email, dark ? "light" : "dark");
  toast(translate("reader.appearanceRemembered", { email }), "info");
}

export interface ReaderAction {
  key: string;
  label: string;
  icon: IconProps["icon"];
  onSelect: () => void;
  /** Throws something away: red, and always last. */
  danger?: boolean;
  /** An assistant call, with its token estimate on the desktop. */
  assist?: AssistAction;
}

export interface ReaderGroup {
  key: "reply" | "mark" | "file" | "parcel" | "ai" | "more" | "delete";
  title: string;
  actions: ReaderAction[];
}

/**
 * Every action of the reader, in one list (Lorin, 23.12.2026: nothing may live in only one of two
 * places). The phone's bottom bar and the desktop toolbar are shortcuts into it. Groups in this
 * order: Antworten · Markieren · Ablegen · Paket · KI · Mehr · Löschen.
 *
 * `message` is the mail the answer, parcel and "more" items are about (the newest one for the
 * whole conversation). Must sit inside `<AssistForAccount>` of its mailbox.
 */
export function useReaderMenu(
  detail: ThreadDetail,
  message: Message,
  onPrint?: () => void,
): { groups: ReaderGroup[]; dialogs: ReactNode } {
  const { t } = useT();
  const client = useQueryClient();
  const { data: accounts = [] } = useAccounts();
  const { data: folders = [] } = useFolders();
  const actions = useMessageActions();
  const assignActions = useAssignActions();
  const { unsnooze } = useSnooze();
  const { loaded: labelsLoaded } = useLabelDirectory();
  const canRecognize = useCanRecognize(message);
  const bodyDark = useBodyLook((looks) => looks[message.id]);
  const all = detail.messages;
  const latest = all[all.length - 1]!;
  const thread = detail.thread;
  const ids = all.map((m) => m.id);
  const leave = () => closeThread(thread.id);
  const readOnly = isReadOnly(accounts, latest.accountId);
  const inJunk = all.every((m) => folders.find((f) => f.id === m.folderId)?.role === "junk");
  const trashed = inTrash(all, folders);
  const account = accounts.find((a) => a.id === latest.accountId);
  const markable = marksShown(account) && keepsMarks(account);
  const done = isDone(thread.keywords);

  const email = message.from.email;
  const own = accounts.some((a) => a.email.toLowerCase() === email.toLowerCase());
  const domain = useCompanyDomain(email);
  const { data: contactsAvailable = false } = useContactsAvailable();
  // Only contacts already loaded: opening a mail never searches for an address book server.
  const { data: contacts = [] } = useLoadedContacts();
  const known = contactsAvailable ? contactWithEmail(contacts, email) : undefined;
  const { data: groups = [] } = useSenderGroups();
  const grouped = email ? groupOf(groups, email) : null;
  const hasNews = useHasNews(message.accountId);
  const [newsSource, setNewsSource] = useState(false);
  const uwudocs = useFilingService(message.accountId);
  const mine = new Set(accounts.map((a) => a.email.toLowerCase()));
  const threadAssist = useThreadAssistActions({ threadId: latest.threadId, messages: all, own: true, mine });
  const messageAssist = useMessageAssistActions(message, true, own);
  // The whole conversation's when the menu is about its newest mail, else that mail's own.
  const assist = message.id === latest.id ? threadAssist : messageAssist;

  const block = (entry: string) => {
    leave();
    void blockSender(entry, message.accountId, [message.id], () => client.invalidateQueries());
  };
  const openCompose = useUi.getState().openCompose;
  const action = (key: string, label: string, icon: IconProps["icon"], onSelect: () => void, danger = false) => ({
    key,
    label,
    icon,
    onSelect,
    danger,
  });

  const list: ReaderGroup[] = [
    {
      key: "reply",
      title: t("readerMenu.reply"),
      actions: [
        action("reply", t("reader.reply"), ICONS.reply, () => openCompose({ mode: "reply", source: message })),
        action("replyAll", t("reader.replyAll"), ICONS.replyAll, () =>
          openCompose({ mode: "replyAll", source: message }),
        ),
        action("forward", t("reader.forward"), ICONS.forward, () => openCompose({ mode: "forward", source: message })),
      ],
    },
    {
      key: "mark",
      title: t("readerMenu.mark"),
      actions: readOnly
        ? []
        : [
            action(
              "unread",
              t("reader.markUnread"),
              ICONS.unread,
              () => void actions.setFlags([latest.id], { seen: false }).then((ok) => ok && leave()),
            ),
            action(
              "flag",
              thread.flagged ? t("reader.unflag") : t("reader.flag"),
              ICONS.favorite,
              () => void actions.setFlags(thread.flagged ? ids : [latest.id], { flagged: !thread.flagged }),
            ),
            ...(labelsLoaded
              ? [
                  action("labels", t("labels.pick"), ICONS.labels, () =>
                    useUi.getState().openLabeling({ threadIds: [thread.id] }),
                  ),
                ]
              : []),
            ...(markable
              ? [
                  action("assign", t("assign.menu"), ICONS.account, () =>
                    useAssignDialog.getState().open([thread.id], latest.accountId),
                  ),
                  action(
                    "done",
                    done ? t("assign.markOpen") : t("assign.markDone"),
                    ICONS.done,
                    () => void assignActions.setDone([thread.id], !done),
                  ),
                ]
              : []),
          ],
    },
    {
      key: "file",
      title: t("readerMenu.file"),
      actions: readOnly
        ? []
        : [
            action(
              "archive",
              t("reader.archive"),
              ICONS.archive,
              () => void actions.archive(ids).then((ok) => ok && leave()),
            ),
            action("move", t("reader.move"), ICONS.move, () => requestMove(all, leave)),
            action("snooze", t("snooze.action"), ICONS.reminder, () => requestSnooze(all, leave)),
            ...(someSnoozed(all, folders)
              ? [
                  action(
                    "unsnooze",
                    t("snooze.unsnooze"),
                    ICONS.inbox,
                    () => void unsnooze(all, [thread.id]).then((ok) => ok && leave()),
                  ),
                ]
              : []),
            action(
              "spam",
              inJunk ? t("reader.notSpam") : t("reader.spam"),
              inJunk ? ICONS.notSpam : ICONS.spam,
              () => void actions.spam(ids, !inJunk).then((ok) => ok && leave()),
            ),
          ],
    },
    {
      key: "parcel",
      title: t("readerMenu.parcel"),
      actions:
        canRecognize && !readOnly && !own
          ? [
              action("recognize", t("shipments.recognize.menu"), ICONS.parcel, () =>
                useRecognize.getState().ask(message, !inJunk),
              ),
            ]
          : [],
    },
    {
      key: "ai",
      title: t("readerMenu.ai"),
      actions: assist.map((each, index) => ({
        ...action(`ai${index}`, each.label, each.icon, each.onSelect),
        assist: each,
      })),
    },
    {
      key: "more",
      title: t("readerMenu.more"),
      actions: [
        // No phone web view prints; the system share sheet will do that later.
        ...(bodyDark === undefined
          ? []
          : [
              action(
                "look",
                bodyDark ? t("readerMenu.showLight") : t("readerMenu.showDark"),
                bodyDark ? ICONS.lightTheme : ICONS.darkTheme,
                () => switchLook(message.from.email, bodyDark),
              ),
            ]),
        ...(onPrint && !nativeMobile ? [action("print", t("reader.print"), ICONS.print, onPrint)] : []),
        action(
          "save",
          t("reader.saveMessage"),
          ICONS.download,
          () =>
            void backend()
              .saveMessage(message.id)
              .then((saved) => saved && toast(t("toast.messageSaved"), "success"))
              .catch((error: unknown) => toast(error instanceof Error ? error.message : String(error), "error")),
        ),
        ...(uwudocs
          ? [
              action(
                "uwudocs",
                t("uwudocs.file", { service: uwudocs }),
                ICONS.document,
                () => void sendToUwudocs(client, uwudocs, message.id),
              ),
            ]
          : []),
        ...(own || !email
          ? []
          : [
              ...(known
                ? [
                    action("contact", t("contacts.showContact"), ICONS.contact, () => {
                      useUi.getState().setSection("contacts");
                      useContactsUi.getState().select(known.id);
                    }),
                  ]
                : contactsAvailable
                  ? [
                      action("addContact", t("contacts.addSender"), ICONS.addContact, () =>
                        startNewContact(draftFromSender(message.from.name, email)),
                      ),
                    ]
                  : []),
              grouped
                ? action(
                    "group",
                    t("groups.takeOutOf", { name: grouped.group.name }),
                    ICONS.collection,
                    () => void removeFromGroup(grouped.group, [email]),
                  )
                : action("group", t("groups.assign.action"), ICONS.collection, () =>
                    useGroupDialog.getState().open({ kind: "assign", senders: [message.from] }),
                  ),
              action("block", t("reader.blockSender", { email }), ICONS.block, () => block(email)),
              ...(domain
                ? [action("blockDomain", t("reader.blockDomain", { domain }), ICONS.block, () => block(`@${domain}`))]
                : []),
              ...(hasNews ? [action("news", t("news.fromMail.action"), ICONS.feed, () => setNewsSource(true))] : []),
            ]),
      ],
    },
    {
      key: "delete",
      title: t("readerMenu.delete"),
      actions: readOnly
        ? []
        : [
            action(
              "trash",
              trashed ? t("reader.deleteForever") : t("reader.trash"),
              ICONS.delete,
              () => void actions.trash(all, { threadIds: [thread.id] }).then((gone) => gone && leave()),
              true,
            ),
          ],
    },
  ];

  return {
    groups: list.filter((group) => group.actions.length > 0),
    dialogs: newsSource && (
      // The app's message id; the app turns it into its server's mail id on the way out.
      <MailSourceDialog accountId={message.accountId} emailId={message.id} onClose={() => setNewsSource(false)} />
    ),
  };
}

/** The groups as a desktop menu: a line between groups, assistant items with their estimate. */
export function menuEntries(groups: ReaderGroup[]): MenuEntry[] {
  return groups.flatMap((group, index) => [
    ...(index > 0 ? ["separator" as const] : []),
    ...group.actions.map((each) =>
      each.assist
        ? assistMenuItem(each.assist)
        : { label: each.label, icon: each.icon, onSelect: each.onSelect, danger: each.danger },
    ),
  ]);
}

/** "…" on the desktop: every action of the reader for `message`. */
export function ReaderMenu({
  detail,
  message,
  onPrint,
  size,
}: {
  detail: ThreadDetail;
  message: Message;
  onPrint?: () => void;
  size?: "sm";
}) {
  const { t } = useT();
  const { groups, dialogs } = useReaderMenu(detail, message, onPrint);
  return (
    <>
      {dialogs}
      <Menu
        align="end"
        label={t("readerMenu.label")}
        items={menuEntries(groups)}
        trigger={(menu) => (
          <IconButton
            icon={ICONS.more}
            size={size}
            label={t("reader.more")}
            onClick={menu.toggle}
            aria-haspopup={menu["aria-haspopup"]}
            aria-expanded={menu["aria-expanded"]}
            aria-controls={menu["aria-controls"]}
          />
        )}
      />
    </>
  );
}
