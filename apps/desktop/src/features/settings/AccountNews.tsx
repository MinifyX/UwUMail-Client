import { useQueryClient } from "@tanstack/react-query";
import { Button, ICONS, Select } from "@uwusuite/design";
import { useRef, useState } from "react";
import { backend } from "@/backend/backend";
import type { Account } from "@/backend/types";
import { useT } from "@/i18n";
import { queryKeys } from "@/lib/queries";
import { toast } from "@/state/toasts";
import { newsErrorText, saveNewsRetention, useHasNews, useNewsRetention } from "../news/useNews";

const RETENTION = [7, 14, 30, 60, 90, 180, 365];
/** The server takes OPML files up to this size. */
const MAX_OPML = 2 * 1024 * 1024;

/** A picked file's bytes as base64, as the app takes them. */
async function base64Of(file: File): Promise<string> {
  const bytes = new Uint8Array(await file.arrayBuffer());
  let binary = "";
  for (let at = 0; at < bytes.length; at += 0x8000) binary += String.fromCharCode(...bytes.subarray(at, at + 0x8000));
  return btoa(binary);
}

/** Settings → Mailboxes, per mailbox with News: how long items stay, and OPML in and out. */
export function AccountNews({ account }: { account: Account }) {
  const has = useHasNews(account.id);
  return has ? <NewsSettings account={account} /> : null;
}

function NewsSettings({ account }: { account: Account }) {
  const { t } = useT();
  const client = useQueryClient();
  const { data: retention } = useNewsRetention(account.id);
  const chooser = useRef<HTMLInputElement>(null);
  const [busy, setBusy] = useState(false);
  const retentionId = `news-retention-${account.id}`;

  const changeRetention = async (days: number) => {
    try {
      await saveNewsRetention(client, account.id, days);
    } catch (error) {
      toast(newsErrorText(error), "error");
    }
  };
  const importFile = async (file: File | undefined) => {
    if (!file) return;
    if (file.size > MAX_OPML) {
      toast(t("news.opml.tooBig"), "error");
      return;
    }
    setBusy(true);
    try {
      const { created, failed } = await backend().newsOpmlImport(account.id, await base64Of(file));
      toast(t("news.opml.imported", { created, failed }), failed > 0 && created === 0 ? "error" : "success");
      void client.invalidateQueries({ queryKey: queryKeys.news });
    } catch (error) {
      toast(newsErrorText(error), "error");
    } finally {
      setBusy(false);
      if (chooser.current) chooser.current.value = "";
    }
  };
  const exportFile = async () => {
    try {
      if (await backend().newsOpmlExport(account.id)) toast(t("news.opml.exported"), "success");
    } catch (error) {
      toast(newsErrorText(error), "error");
    }
  };

  return (
    <div className="flex basis-full flex-col gap-2.5 border-t border-hairline pt-2.5">
      <p className="text-[13.5px] font-semibold">{t("nav.section.news")}</p>
      <div className="flex flex-wrap items-center gap-2">
        <label htmlFor={retentionId} className="min-w-0 flex-1 text-[13px]">
          {t("news.retention.label")}
          <span className="block text-[12px] text-muted">{t("news.retention.hint")}</span>
        </label>
        <Select
          id={retentionId}
          value={retention ?? 90}
          disabled={retention === undefined}
          onChange={(event) => void changeRetention(Number(event.target.value))}
        >
          {RETENTION.map((days) => (
            <option key={days} value={days}>
              {t("news.retention.days", { count: days })}
            </option>
          ))}
        </Select>
      </div>
      <div className="flex flex-wrap gap-2">
        <Button size="sm" icon={ICONS.import} busy={busy} onClick={() => chooser.current?.click()}>
          {t("news.opml.import")}
        </Button>
        <Button size="sm" icon={ICONS.export} onClick={() => void exportFile()}>
          {t("news.opml.export")}
        </Button>
        <input
          ref={chooser}
          type="file"
          accept=".opml,.xml,text/x-opml,text/xml,application/xml"
          hidden
          onChange={(event) => void importFile(event.target.files?.[0])}
        />
      </div>
    </div>
  );
}
