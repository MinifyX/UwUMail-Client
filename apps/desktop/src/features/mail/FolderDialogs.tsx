import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useState, type FormEvent } from "react";
import { backend } from "@/backend/backend";
import type { Folder } from "@/backend/types";
import { SiaoUScene } from "@/components/siaou/scenes";
import { ArmedButton } from "@/components/ui/ArmedButton";
import { Button, Field, TextInput } from "@uwusuite/design";
import { Dialog } from "@/components/ui/Dialog";
import { useT } from "@/i18n";
import { queryKeys, useAccounts, useFolders } from "@/lib/queries";
import { useFolderEdit, type FolderRequest } from "@/state/folderEdit";
import { useSettings } from "@/state/settings";
import { toast } from "@/state/toasts";
import { useUi } from "@/state/ui";
import { isLocalAccount } from "@/lib/localAccount";
import { folderNameProblem, folderNameRules, type FolderNameProblem } from "./folderName";
import { folderLabel } from "./view";

const message = (error: unknown) => (error instanceof Error ? error.message : String(error));

function useRefreshMail() {
  const client = useQueryClient();
  return () =>
    Promise.all([
      client.invalidateQueries({ queryKey: queryKeys.folders }),
      client.invalidateQueries({ queryKey: queryKeys.threads }),
      client.invalidateQueries({ queryKey: queryKeys.thread }),
    ]);
}

/** New folder, rename, delete and "empty trash", for whichever folder asked. Mount once. */
export function FolderDialogs() {
  const request = useFolderEdit((s) => s.request);
  const close = useFolderEdit((s) => s.close);
  const naming = request?.kind === "create" || request?.kind === "rename";
  return (
    <>
      <Dialog open={naming} onClose={close} width="sm" title={request && <NameTitle request={request} />}>
        {(request?.kind === "create" || request?.kind === "rename") && (
          <NameForm key={requestKey(request)} request={request} onDone={close} />
        )}
      </Dialog>
      <Dialog open={request?.kind === "delete" || request?.kind === "empty"} onClose={close} width="sm">
        {request?.kind === "delete" && <DeleteQuestion folder={request.folder} onDone={close} />}
        {request?.kind === "empty" && <EmptyQuestion folder={request.folder} onDone={close} />}
      </Dialog>
    </>
  );
}

function requestKey(request: FolderRequest) {
  return request.kind === "create" ? `create:${request.accountId}:${request.parent?.id ?? ""}` : request.folder.id;
}

function NameTitle({ request }: { request: FolderRequest }) {
  const { t } = useT();
  if (request.kind === "rename") return <>{t("folders.renameTitle")}</>;
  if (request.kind === "create" && request.parent) {
    return <>{t("folders.newIn", { name: folderLabel(request.parent, t) })}</>;
  }
  return <>{t("folders.new")}</>;
}

function NameForm({ request, onDone }: { request: FolderRequest & { kind: "create" | "rename" }; onDone: () => void }) {
  const { t } = useT();
  const refresh = useRefreshMail();
  const { data: folders = [] } = useFolders();
  const { data: accounts = [] } = useAccounts();
  const [name, setName] = useState(request.kind === "rename" ? request.folder.name : "");
  const [touched, setTouched] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const renaming = request.kind === "rename" ? request.folder : null;
  const accountId = renaming?.accountId ?? (request.kind === "create" ? request.accountId : undefined);
  const parentId = renaming ? renaming.parentId : request.kind === "create" ? (request.parent?.id ?? null) : null;
  const mailbox = folders.filter((folder) => folder.accountId === accountId);
  const siblings = mailbox
    .filter((folder) => folder.parentId === parentId && folder.id !== renaming?.id)
    .map((folder) => folder.name);
  const protocol = accounts.find((account) => account.id === accountId)?.protocol ?? "imap";
  const problem = folderNameProblem(name, siblings, folderNameRules(protocol, mailbox));
  const unchanged = renaming !== null && name.trim() === renaming.name;
  // "Empty" waits for a submit; the rest shows while typing.
  const shownProblem = problem && (problem.kind !== "empty" || touched) ? problem : null;

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    setTouched(true);
    if (problem) return;
    if (unchanged) {
      onDone();
      return;
    }
    const clean = name.trim();
    setBusy(true);
    setError(null);
    try {
      if (request.kind === "create") {
        await backend().createFolder({
          accountId: request.accountId,
          name: clean,
          parentId: request.parent?.id ?? null,
        });
        // The new folder shows right away, even inside a folded parent.
        const parentId = request.parent?.id;
        if (parentId && useSettings.getState().collapsedFolders.includes(parentId)) {
          useSettings.getState().toggleFolder(parentId);
        }
        toast(t("folders.created", { name: clean }), "success");
      } else {
        await backend().renameFolder(request.folder.id, clean);
        toast(t("folders.renamed", { name: clean }), "success");
      }
      await refresh();
      onDone();
    } catch (reason) {
      setError(message(reason));
    } finally {
      setBusy(false);
    }
  };

  return (
    <form onSubmit={(event) => void submit(event)} className="flex flex-col gap-4 px-6 pt-2 pb-6">
      <Field label={t("folders.name")} error={shownProblem ? problemText(shownProblem, t) : error}>
        {(id) => (
          <TextInput
            id={id}
            value={name}
            autoFocus
            maxLength={255}
            placeholder={t("folders.namePlaceholder")}
            onChange={(event) => {
              setName(event.target.value);
              setError(null);
            }}
          />
        )}
      </Field>
      <div className="flex justify-end gap-2">
        <Button variant="ghost" onClick={onDone}>
          {t("common.cancel")}
        </Button>
        <Button type="submit" variant="primary" busy={busy} disabled={shownProblem !== null}>
          {request.kind === "create" ? t("folders.create") : t("folders.renameConfirm")}
        </Button>
      </div>
    </form>
  );
}

function problemText(problem: FolderNameProblem, t: (key: string, options?: Record<string, string>) => string) {
  return problem.kind === "character"
    ? t("folders.problem.character", { character: problem.character })
    : t(`folders.problem.${problem.kind}`);
}

function DeleteQuestion({ folder, onDone }: { folder: Folder; onDone: () => void }) {
  const { t } = useT();
  const refresh = useRefreshMail();
  const { data: folders = [] } = useFolders();
  const [busy, setBusy] = useState(false);
  const name = folderLabel(folder, t);
  // The count as the mailbox has it now, not as it was when the menu opened.
  const current = folders.find((f) => f.id === folder.id) ?? folder;
  // The engine keeps folders that hold folders; say so before asking, not after.
  const hasChildren = folders.some((f) => f.parentId === folder.id);

  if (hasChildren) {
    return (
      <div className="flex flex-col items-center gap-3 px-6 pt-6 pb-6 text-center">
        <h2 className="text-[18px] font-extrabold text-balance">{t("folders.hasChildrenTitle", { name })}</h2>
        <p className="text-[13px] text-muted">{t("folders.hasChildrenBody")}</p>
        <Button autoFocus onClick={onDone}>
          {t("common.close")}
        </Button>
      </div>
    );
  }

  const confirm = async () => {
    setBusy(true);
    try {
      await backend().deleteFolder(folder.id);
      const view = useUi.getState().view;
      if (view.kind === "folder" && view.folderId === folder.id) {
        useUi.getState().setView({ kind: "unified", role: "inbox" });
      }
      toast(t("folders.deleted", { name }), "success");
      onDone();
    } catch (reason) {
      toast(message(reason), "error");
    } finally {
      setBusy(false);
      await refresh();
    }
  };

  return (
    <div className="flex flex-col items-center gap-3 px-6 pt-6 pb-6 text-center">
      <SiaoUScene name="goodbye" className="w-36" />
      <h2 className="text-[18px] font-extrabold text-balance">{t("folders.deleteTitle", { name })}</h2>
      <p className="text-[13px] text-muted">
        {current.total > 0 ? t("folders.deleteBody", { count: current.total }) : t("folders.deleteBodyEmpty")}
      </p>
      <div className="flex flex-wrap justify-center gap-2 pt-1">
        <ArmedButton variant="danger" busy={busy} autoFocus onClick={() => void confirm()}>
          {t("folders.delete")}
        </ArmedButton>
        <Button variant="ghost" onClick={onDone}>
          {t("common.cancel")}
        </Button>
      </div>
    </div>
  );
}

function EmptyQuestion({ folder, onDone }: { folder: Folder; onDone: () => void }) {
  const { t } = useT();
  const refresh = useRefreshMail();
  const { data: folders = [] } = useFolders();
  const [busy, setBusy] = useState(false);
  // Deletion is final here: the local folders keep no server copy to restore from.
  const [secondAsk, setSecondAsk] = useState(false);
  const junk = folder.role === "junk";
  const local = isLocalAccount(folder.accountId);
  const count = (folders.find((f) => f.id === folder.id) ?? folder).total;
  // The list groups mail into conversations, so a person counting rows sees fewer than
  // `count`. Say both when they differ, instead of one number that seems wrong.
  const conversations = useSettings((s) => s.conversations);
  const threadCount = useQuery({
    queryKey: ["folderThreadCount", folder.id, conversations],
    queryFn: async () =>
      (
        await backend().listThreads({
          view: { kind: "folder", accountId: folder.accountId, folderId: folder.id },
          filter: "all",
          conversations,
          limit: 5000,
        })
      ).threads.length,
    staleTime: 30_000,
  }).data;
  const bodyKey = (base: "emptyBody" | "emptyBodyLocal") =>
    threadCount !== undefined && threadCount !== count && count > 0
      ? ((base + "Threads") as "emptyBodyThreads" | "emptyBodyLocalThreads")
      : base;

  const confirm = async () => {
    setBusy(true);
    try {
      const removed = await backend().emptyFolder(folder.id);
      useUi.getState().setCheckedThreadIds([]);
      // The open mail was in there.
      const ui = useUi.getState();
      if (ui.view.kind === "folder" && ui.view.folderId === folder.id) ui.selectThread(null);
      toast(removed > 0 ? t("folders.emptied", { count: removed }) : t("folders.alreadyEmpty"), "success");
      onDone();
    } catch (reason) {
      toast(message(reason), "error");
    } finally {
      setBusy(false);
      await refresh();
    }
  };

  if (secondAsk) {
    return (
      <div className="flex flex-col items-center gap-3 px-6 pt-6 pb-6 text-center">
        <SiaoUScene name="goodbye" className="w-36" />
        <h2 className="text-[18px] font-extrabold text-balance">
          {t(local ? "folders.emptyAgainLocal" : "folders.emptyAgain", { count })}
        </h2>
        <p className="text-[13px] text-muted">
          {t(`folders.${bodyKey(local ? "emptyBodyLocal" : "emptyBody")}`, {
            count,
            threads: threadCount,
            name: folderLabel(folder, t),
          })}
        </p>
        <div className="flex flex-wrap justify-center gap-2 pt-1">
          <ArmedButton variant="danger" busy={busy} autoFocus onClick={() => void confirm()}>
            {t("folders.emptyConfirm")}
          </ArmedButton>
          <Button variant="ghost" onClick={() => setSecondAsk(false)}>
            {t("folders.emptyBack")}
          </Button>
        </div>
      </div>
    );
  }

  return (
    <div className="flex flex-col items-center gap-3 px-6 pt-6 pb-6 text-center">
      <SiaoUScene name="goodbye" className="w-36" />
      <h2 className="text-[18px] font-extrabold text-balance">
        {junk ? t("folders.emptyJunkTitle") : t("folders.emptyTrashTitle")}
      </h2>
      <p className="text-[13px] text-muted">
        {t(`folders.${bodyKey(local ? "emptyBodyLocal" : "emptyBody")}`, {
          count,
          threads: threadCount,
          name: folderLabel(folder, t),
        })}
      </p>
      <div className="flex flex-wrap justify-center gap-2 pt-1">
        <Button variant="danger" busy={busy} autoFocus onClick={() => setSecondAsk(true)} disabled={count === 0}>
          {t("folders.emptyContinue", { count })}
        </Button>
        <Button variant="ghost" onClick={onDone}>
          {t("common.cancel")}
        </Button>
      </div>
    </div>
  );
}
