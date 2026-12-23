import { Dialog } from "@/components/ui/Dialog";
import { useT } from "@/i18n";
import { useUi } from "@/state/ui";
import { SpaceCaptureBar } from "./SpaceCaptureBar";
import { useSpaceAccount, useSpaceCaptureBridge } from "./useSpace";

/**
 * Quick capture into Space, opened by the global shortcut, the tray, the share sheet, a widget or
 * "+" in Space: the capture bar, saved as a note in the inbox. Mount once; it also hands the
 * shortcut to the shell.
 */
export function CaptureDialog() {
  const { t } = useT();
  useSpaceCaptureBridge();
  const accountId = useSpaceAccount();
  const open = useUi((s) => s.captureOpen);
  const text = useUi((s) => s.captureText);
  const close = () => useUi.getState().setCaptureOpen(false);
  return (
    <Dialog open={open && !!accountId} onClose={close} title={t("space.capture.title")} width="md">
      {accountId && (
        <SpaceCaptureBar
          key={text}
          accountId={accountId}
          initialText={text}
          autoFocus
          onDone={close}
          className="mx-6 mt-1 mb-5"
        />
      )}
    </Dialog>
  );
}
