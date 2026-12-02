import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { Button, Field, TextArea, TextInput } from "@uwusuite/design";
import { backend } from "@/backend/backend";
import { useT } from "@/i18n";
import { toast } from "@/state/toasts";
import { isMac } from "@/lib/platform";

/** PC-only encrypted local folders. Hidden where the backend has no vault commands. */
export function LocalFoldersSettings() {
  const { t, i18n } = useT();
  const client = useQueryClient();
  const cn = i18n.language.startsWith("zh");
  const [password, setPassword] = useState("");
  const [license, setLicense] = useState("");
  const [manifest, setManifest] = useState("");
  const [busy, setBusy] = useState(false);

  const status = useQuery({
    queryKey: ["localVault", "ready"],
    queryFn: async () => ({ ready: await backend().localVaultReady(), path: await backend().localVaultPath() }),
    retry: false,
  });
  const folders = useQuery({
    queryKey: ["localVault", "folders"],
    queryFn: () => backend().listLocalFolders(),
    enabled: status.data?.ready === true,
    retry: false,
  });

  const refresh = async () => {
    await client.invalidateQueries({ queryKey: ["localVault"] });
    await client.invalidateQueries({ queryKey: ["accounts"] });
    await client.invalidateQueries({ queryKey: ["folders"] });
    await client.invalidateQueries({ queryKey: ["threads"] });
  };

  const run = async (action: () => Promise<void>, ok: string) => {
    setBusy(true);
    try {
      await action();
      await refresh();
      toast(ok, "success");
    } catch (error) {
      toast(t("link.failed", { reason: error instanceof Error ? error.message : String(error) }), "error");
    } finally {
      setBusy(false);
      setPassword("");
    }
  };

  const ready = status.data?.ready === true;

  return (
    <div className="flex flex-col gap-5">
      <p className="text-sm text-muted">
        {cn
          ? "本地文件夹只存在这台电脑上，内容加密保存。手机上不会同步，也不需要联网。"
          : "Local folders live only on this computer, encrypted at rest. They never sync to your phone."}
      </p>

      <div className="rounded-2xl border border-hairline px-4 py-3 text-sm">
        <div className="flex items-center justify-between gap-3">
          <span className="font-semibold">{cn ? "状态" : "Status"}</span>
          <span className={ready ? "text-success-ink" : "text-muted"}>
            {ready ? (cn ? "已解锁" : "Unlocked") : cn ? "未设置或已锁定" : "Not set up / locked"}
          </span>
        </div>
        {status.data?.path && <p className="mt-1 font-mono text-xs break-all text-muted">{status.data.path}</p>}
      </div>

      {!ready && (
        <>
          <Field label={cn ? "许可文件" : "License file"}>
            {(id) => (
              <TextArea
                id={id}
                value={license}
                onChange={(event) => setLicense(event.target.value)}
                placeholder={cn ? "粘贴 license.uumail 的内容" : "Paste the contents of license.uumail"}
                rows={4}
              />
            )}
          </Field>
          <Field label={cn ? "设置密码" : "Choose a password"}>
            {(id) => (
              <TextInput
                id={id}
                type="password"
                value={password}
                onChange={(event) => setPassword(event.target.value)}
              />
            )}
          </Field>
          <Button
            variant="secondary"
            busy={busy}
            disabled={busy || !password || !license.trim()}
            onClick={() =>
              void run(
                () => backend().setupLocalVault(password, license.trim()),
                cn ? "本地文件夹已创建" : "Local folders created",
              )
            }
          >
            {cn ? "创建加密本地文件夹" : "Create encrypted local folders"}
          </Button>

          <Field label={cn ? "密码" : "Password"}>
            {(id) => (
              <TextInput
                id={id}
                type="password"
                value={password}
                onChange={(event) => setPassword(event.target.value)}
              />
            )}
          </Field>
          <Button
            variant="secondary"
            busy={busy}
            disabled={busy || !password}
            onClick={() => void run(() => backend().unlockLocalVault(password), cn ? "已解锁" : "Unlocked")}
          >
            {cn ? "解锁" : "Unlock"}
          </Button>
        </>
      )}

      {ready && (
        <>
          <div>
            <h3 className="mb-2 text-sm font-semibold">{cn ? "文件夹" : "Folders"}</h3>
            <ul className="flex flex-col gap-1 text-sm">
              {(folders.data ?? []).map((folder) => (
                <li key={folder.id} className="rounded-lg bg-canvas px-3 py-1.5">
                  {folder.name}
                </li>
              ))}
            </ul>
          </div>

          <Field label={cn ? "迁移清单 (JSONL)" : "Migration manifest (JSONL)"}>
            {(id) => (
              <TextInput
                id={id}
                value={manifest}
                onChange={(event) => setManifest(event.target.value)}
                placeholder="/path/to/manifest.jsonl"
              />
            )}
          </Field>
          <Button
            variant="secondary"
            busy={busy}
            disabled={busy || !manifest.trim()}
            onClick={() =>
              void run(
                async () => {
                  const n = await backend().importMigrationManifest(manifest.trim());
                  toast(cn ? `已导入 ${n} 封` : `Imported ${n} messages`, "success");
                },
                cn ? "导入完成" : "Import done",
              )
            }
          >
            {cn ? "导入迁移清单" : "Import migration manifest"}
          </Button>

          <Button
            variant="ghost"
            busy={busy}
            onClick={() => void run(() => backend().lockLocalVault(), cn ? "已锁定" : "Locked")}
          >
            {cn ? "锁定" : "Lock"}
          </Button>
        </>
      )}

      {isMac && (
        <p className="text-xs text-muted">
          {cn ? "注：macOS 上本地文件夹同样可用。" : "Note: local folders work on macOS too."}
        </p>
      )}
    </div>
  );
}
