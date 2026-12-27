import { useQueryClient } from "@tanstack/react-query";
import { Button, EmptyState, Icon, IconButton, ICONS } from "@uwusuite/design";
import { useState } from "react";
import { backend } from "@/backend/backend";
import { nativeAndroid, nativeIos } from "@/backend/mobile";
import type { Address, Attachment } from "@/backend/types";
import { Dialog } from "@/components/ui/Dialog";
import { NyuScene } from "@/components/nyu/scenes";
import { useT } from "@/i18n";
import { attachmentKind, isAppPackage, isDangerous, isIosInstallable } from "@/lib/attachments";
import { keepFocus } from "@/lib/focus";
import { displayName, formatSize } from "@/lib/format";
import { useAttachment } from "@/lib/queries";
import { toast } from "@/state/toasts";
import { sendToUwudocs, useFilingService, useUwudocsFiled } from "../uwudocs/useUwudocs";
import { AttachmentPreview } from "./previews";

interface AttachmentViewerProps {
  attachments: Attachment[];
  index: number | null;
  sender: Address;
  accountId?: string;
  messageId?: string;
  onIndexChange: (index: number | null) => void;
}

export function AttachmentViewer({ attachments, index, onIndexChange, ...rest }: AttachmentViewerProps) {
  const open = index !== null && attachments[index] !== undefined;
  return (
    <Dialog open={open} onClose={() => onIndexChange(null)} width="viewer">
      {open && (
        <ViewerBody
          key={attachments[index]!.id}
          attachments={attachments}
          index={index}
          onIndexChange={onIndexChange}
          {...rest}
        />
      )}
    </Dialog>
  );
}

function ViewerBody({
  attachments,
  index,
  sender,
  accountId,
  messageId,
  onIndexChange,
}: AttachmentViewerProps & { index: number }) {
  const { t, i18n } = useT();
  const attachment = attachments[index]!;
  const kind = attachmentKind(attachment.filename, attachment.mimeType);
  const dangerous = isDangerous(attachment.filename);
  // On the phone apps and profiles from mail are only saved; the engine refuses to open them too.
  const blocked =
    (nativeAndroid && isAppPackage(attachment.filename)) || (nativeIos && isIosInstallable(attachment.filename));
  const needsFile = kind !== "other";
  const { data: file, error, isPending } = useAttachment(needsFile ? attachment.id : null);
  const [busy, setBusy] = useState<"open" | "save" | "uwudocs" | null>(null);
  const uwudocs = useFilingService(accountId ?? "");
  const filed = useUwudocsFiled(uwudocs ? messageId : undefined).data?.attachments.includes(attachment.id) ?? false;
  const client = useQueryClient();
  const count = attachments.length;

  const go = (step: 1 | -1) => onIndexChange((index + step + count) % count);

  // Files that can run programs are confirmed in a native dialog by the engine.
  const run = async (action: "open" | "save") => {
    const giveBack = keepFocus();
    setBusy(action);
    try {
      if (action === "open") await backend().openAttachment(attachment.id);
      else if (await backend().saveAttachment(attachment.id)) {
        toast(t("attachment.saved", { name: attachment.filename }), "success");
      }
    } catch (reason) {
      toast(t("attachment.failed", { reason: reason instanceof Error ? reason.message : String(reason) }), "error");
    } finally {
      setBusy(null);
      giveBack();
    }
  };

  return (
    <div
      className="flex h-full flex-col"
      onKeyDown={(event) => {
        if (count > 1 && event.key === "ArrowRight") go(1);
        if (count > 1 && event.key === "ArrowLeft") go(-1);
      }}
    >
      <header className="flex items-center gap-2 border-b border-hairline py-2 pr-2 pl-5">
        <div className="min-w-0 flex-1">
          <p className="truncate text-[15px] font-bold">{attachment.filename}</p>
          <p className="text-[12px] text-muted">
            {formatSize(attachment.size, i18n.language)}
            {count > 1 && ` · ${t("attachment.counter", { current: index + 1, total: count })}`}
          </p>
        </div>
        {count > 1 && (
          <>
            <IconButton icon={ICONS.previous} label={t("attachment.previous")} onClick={() => go(-1)} />
            <IconButton icon={ICONS.next} label={t("attachment.next")} onClick={() => go(1)} />
          </>
        )}
        {!blocked && (
          <Button icon={ICONS.openExternal} size="sm" busy={busy === "open"} onClick={() => void run("open")}>
            {t("attachment.open")}
          </Button>
        )}
        <Button icon={ICONS.download} size="sm" busy={busy === "save"} onClick={() => void run("save")}>
          {t("attachment.save")}
        </Button>
        {uwudocs && messageId !== undefined && (
          <Button
            icon={filed ? ICONS.done : ICONS.document}
            size="sm"
            busy={busy === "uwudocs"}
            onClick={() => {
              const giveBack = keepFocus();
              setBusy("uwudocs");
              void sendToUwudocs(client, uwudocs, messageId, attachment.id).finally(() => {
                setBusy(null);
                giveBack();
              });
            }}
          >
            {t(filed ? "uwudocs.filed" : "uwudocs.file", { service: uwudocs })}
          </Button>
        )}
        <IconButton icon={ICONS.close} label={t("common.close")} onClick={() => onIndexChange(null)} />
      </header>

      {dangerous && (
        <div role="note" className="border-b border-danger/30 bg-danger-tint px-5 py-3 text-danger-ink">
          <p className="flex items-center gap-2 text-[14px] font-bold">
            <Icon icon={ICONS.warning} size="lg" className="shrink-0" />
            {t("attachment.dangerTitle")}
          </p>
          <p className="pt-1 pl-7 text-[13px]">
            {t("attachment.dangerBody", {
              name: attachment.filename,
              sender: `${displayName(sender)} <${sender.email}>`,
            })}
          </p>
          {blocked && <p className="pt-1 pl-7 text-[13px] font-semibold">{t("attachment.packageBlocked")}</p>}
        </div>
      )}

      <div className="min-h-0 flex-1 bg-canvas">
        {!needsFile ? (
          <EmptyState
            art={<NyuScene name="noPreview" />}
            title={t("attachment.noPreview")}
            body={t("attachment.noPreviewBody")}
            className="h-full"
          />
        ) : isPending ? (
          <p className="grid h-full place-items-center text-[13px] text-muted">{t("attachment.loading")}</p>
        ) : error || !file ? (
          <p className="grid h-full place-items-center px-6 text-center text-[13px] text-danger-ink">
            {t("attachment.failed", { reason: error instanceof Error ? error.message : "" })}
          </p>
        ) : (
          <AttachmentPreview file={file} kind={kind} />
        )}
      </div>
    </div>
  );
}
