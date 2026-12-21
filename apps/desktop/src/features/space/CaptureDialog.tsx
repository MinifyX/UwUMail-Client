import { Button, CHANNEL_ICONS, IconButton, TextArea } from "@uwusuite/design";
import clsx from "clsx";
import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useState, type FormEvent } from "react";
import { mobile, nativeMobile } from "@/backend/mobile";
import { Dialog } from "@/components/ui/Dialog";
import { useT } from "@/i18n";
import { queryKeys } from "@/lib/queries";
import { toast } from "@/state/toasts";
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
  const text = useUi((s) => s.captureText);
  const close = () => useUi.getState().setCaptureOpen(false);
  return (
    <Dialog open={open && !!accountId} onClose={close} title={t("space.capture.title")} width="md">
      {accountId && (
        <CaptureForm
          key={text}
          accountId={accountId}
          initialText={text}
          autoFocus
          onDone={close}
          className="px-6 pt-1 pb-5"
        />
      )}
    </Dialog>
  );
}

/** A field that saves its text as a captured note (the same as the quick capture). */
export function CaptureForm({
  accountId,
  className,
  autoFocus,
  onDone,
  initialText = "",
}: {
  accountId: string;
  initialText?: string;
  className?: string;
  autoFocus?: boolean;
  onDone?: () => void;
}) {
  const { t } = useT();
  const [text, setText] = useState(initialText);
  const [busy, setBusy] = useState(false);
  const client = useQueryClient();
  const dictation = useDictation((said) => setText((before) => [before.trimEnd(), said].filter(Boolean).join(" ")));
  const submit = async (event?: FormEvent) => {
    event?.preventDefault();
    // Dictated text still comes, so not before it's there.
    if (!text.trim() || busy || dictation.listening) return;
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
      <div className="flex items-start gap-2">
        <TextArea
          className="flex-1"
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
        {dictation.available && (
          <IconButton
            icon={CHANNEL_ICONS.mic}
            label={dictation.listening ? t("space.capture.dictateStop") : t("space.capture.dictate")}
            aria-pressed={dictation.listening}
            onClick={dictation.toggle}
            className={clsx(dictation.listening && "bg-accent text-on-accent")}
          />
        )}
      </div>
      <div className="flex items-center justify-end gap-2">
        <span className="mr-auto text-[12px] text-muted max-sm:invisible">{t("space.capture.hint")}</span>
        <Button variant="primary" type="submit" busy={busy} disabled={!text.trim() || dictation.listening}>
          {t("space.capture.save")}
        </Button>
      </div>
    </form>
  );
}

/** The phone's language for speech, e.g. "de-DE": the system's region when it speaks the app's language. */
function speechLanguage(language: string) {
  const system = navigator.language;
  return system.split("-")[0] === language && system.includes("-") ? system : language === "de" ? "de-DE" : "en-US";
}

/**
 * Dictation with the phone's own speech recognition (iOS, Android 12+), never a server's; off
 * elsewhere. The text lands in the field to be read over, the audio isn't kept.
 */
function useDictation(onText: (text: string) => void) {
  const { t, i18n } = useT();
  const language = speechLanguage(i18n.language);
  const [available, setAvailable] = useState(false);
  const [listening, setListening] = useState(false);
  useEffect(() => {
    if (!nativeMobile) return;
    let live = true;
    void mobile.space
      .dictationAvailable(language)
      .catch(() => false)
      .then((yes) => live && setAvailable(yes));
    return () => {
      live = false;
    };
  }, [language]);
  // The microphone stops with the field.
  useEffect(() => () => void (listening && mobile.space.dictateStop()), [listening]);
  const toggle = async () => {
    if (listening) {
      void mobile.space.dictateStop();
      return;
    }
    setListening(true);
    try {
      const said = await mobile.space.dictate(language);
      // Also nothing when the microphone was refused or the language isn't on the phone.
      if (said?.trim()) onText(said.trim());
      else toast(t("space.capture.dictateNothing"), "info");
    } catch {
      toast(t("space.capture.dictateFailed"), "error");
    } finally {
      setListening(false);
    }
  };
  return { available, listening, toggle: () => void toggle() };
}
