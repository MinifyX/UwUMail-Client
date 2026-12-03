import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { Button, Field, TextArea, TextInput } from "@uwusuite/design";
import { backend } from "@/backend/backend";
import { useT } from "@/i18n";
import { nativeMobile } from "@/backend/mobile";
import { toast } from "@/state/toasts";

/** PC-only local folders. Free plain store by default; encryption is an enterprise upgrade. */
export function LocalFoldersSettings() {
  const { t, i18n } = useT();
  const client = useQueryClient();
  const cn = i18n.language.startsWith("zh");
  const [password, setPassword] = useState("");
  const [license, setLicense] = useState("");
  const [manifest, setManifest] = useState("");
  const [busy, setBusy] = useState(false);

  const state = useQuery({
    queryKey: ["localVault", "state"],
    queryFn: async () => ({
      ready: await backend().localFoldersReady(),
      vault: await backend().localVaultReady(),
      path: await backend().localVaultPath(),
    }),
    retry: false,
  });
  const folders = useQuery({
    queryKey: ["localVault", "folders"],
    queryFn: () => backend().listLocalFolders(),
    enabled: state.data?.ready === true,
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

  // Local folders are a computer feature; never offer them on a phone.
  if (nativeMobile) {
    return (
      <p className="text-sm text-muted">
        {cn ? "本地文件夹仅在电脑端可用。" : "Local folders are only available on the computer."}
      </p>
    );
  }

  const ready = state.data?.ready === true;
  const vault = state.data?.vault === true;

  return (
    <div className="flex flex-col gap-5">
      <p className="text-sm text-muted">
        {cn
          ? "本地文件夹只存在这台电脑上，不上传服务器。免费版以普通文件保存，升级加密后需密码与许可。"
          : "Local folders stay on this computer and never upload. Free storage is plain files; encryption is an enterprise upgrade."}
      </p>

      <div className="rounded-2xl border border-hairline px-4 py-3 text-sm">
        <div className="flex items-center justify-between gap-3">
          <span className="font-semibold">{cn ? "状态" : "Status"}</span>
          <span className={ready ? "text-success-ink" : "text-muted"}>
            {!ready
              ? cn
                ? "未启用"
                : "Not enabled"
              : vault
                ? cn
                  ? "加密（已解锁）"
                  : "Encrypted (unlocked)"
                : cn
                  ? "免费本地文件夹"
                  : "Free local folders"}
          </span>
        </div>
        {state.data?.path && <p className="mt-1 font-mono text-xs break-all text-muted">{state.data.path}</p>}
      </div>

      {!ready && (
        <Button
          variant="secondary"
          busy={busy}
          onClick={() =>
            void run(() => backend().setupPlainLocalFolders(), cn ? "本地文件夹已启用" : "Local folders enabled")
          }
        >
          {cn ? "启用本地文件夹（免费）" : "Enable local folders (free)"}
        </Button>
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
        </>
      )}

      {!vault && (
        <div className="flex flex-col gap-3 border-t border-hairline pt-4">
          <h3 className="text-sm font-semibold">
            {cn ? "升级到加密本地文件夹（企业版）" : "Upgrade to encrypted local folders (enterprise)"}
          </h3>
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
            disabled={busy || !password || !license.trim()}
            onClick={() =>
              void run(
                () => backend().setupLocalVault(password, license.trim()),
                cn ? "加密本地文件夹已启用" : "Encrypted local folders enabled",
              )
            }
          >
            {cn ? "启用加密" : "Enable encryption"}
          </Button>
        </div>
      )}

      {vault && (
        <Button
          variant="ghost"
          busy={busy}
          onClick={() => void run(() => backend().lockLocalVault(), cn ? "已锁定" : "Locked")}
        >
          {cn ? "锁定加密文件夹" : "Lock encrypted folders"}
        </Button>
      )}
    </div>
  );
}
