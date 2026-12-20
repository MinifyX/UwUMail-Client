import { Button, TextArea } from "@uwusuite/design";
import clsx from "clsx";
import { useQueryClient } from "@tanstack/react-query";
import { useState, type FormEvent } from "react";
import { Dialog } from "@/components/ui/Dialog";
import { useT } from "@/i18n";
import { queryKeys } from "@/lib/queries";
import { useUi } from "@/state/ui";
import { MAX_TEXT } from "./space";
import { captureText, useSpaceAccount, useSpaceCaptureBridge } from "./useSpace";

/**
 * Quick capture into Space, opened by the global shortcut, the tray or the Space view: one field,
 * saved as a note in the inbox. Mount once; it also hands the shortcut to the shell.
 */
export function CaptureDialog() {
  const { t } = useT();
  useSpaceCaptureBridge();
  const accountId = useSpaceAccount();
  const open = useUi((s) => s.captureOpen);
  const close = () => useUi.getState().setCaptureOpen(false);
  return (
    <Dialog open={open && !!accountId} onClose={close} title={t("space.capture.title")} width="md">
      {accountId && <CaptureForm accountId={accountId} autoFocus onDone={close} className="px-6 pt-1 pb-5" />}
    </Dialog>
  );
}

/** A field that saves its text as a captured note (the same as the quick capture). */
export function CaptureForm({
  accountId,
  className,
  autoFocus,
  onDone,
}: {
  accountId: string;
  className?: string;
  autoFocus?: boolean;
  onDone?: () => void;
}) {
  const { t } = useT();
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
  const client = useQueryClient();
  const submit = async (event?: FormEvent) => {
    event?.preventDefault();
    if (!text.trim() || busy) return;
    setBusy(true);
    if (await captureText(accountId, text)) {
      void client.invalidateQueries({ queryKey: queryKeys.space });
      setText("");
      onDone?.();
    }
    setBusy(false);
  };
  return (
    <form className={clsx("flex flex-col gap-2", className)} onSubmit={(e) => void submit(e)}>
      <TextArea
        aria-label={t("space.capture.label")}
        placeholder={t("space.capture.placeholder")}
        value={text}
        maxLength={MAX_TEXT}
        rows={3}
        autoFocus={autoFocus}
        onChange={(event) => setText(event.target.value)}
        onKeyDown={(event) => {
          // Ctrl/⌘+Enter saves; Enter alone makes a new line.
          if (event.key === "Enter" && (event.metaKey || event.ctrlKey)) void submit();
        }}
      />
      <div className="flex items-center justify-end gap-2">
        <span className="mr-auto text-[12px] text-muted max-sm:invisible">{t("space.capture.hint")}</span>
        <Button variant="primary" type="submit" busy={busy} disabled={!text.trim()}>
          {t("space.capture.save")}
        </Button>
      </div>
    </form>
  );
}
