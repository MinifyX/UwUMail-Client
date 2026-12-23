import { Button, CHANNEL_ICONS, Icon, IconButton, ICONS } from "@uwusuite/design";
import clsx from "clsx";
import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useLayoutEffect, useRef, useState, type FormEvent } from "react";
import { mobile, nativeMobile } from "@/backend/mobile";
import { useT } from "@/i18n";
import { useIsPhone } from "@/lib/device";
import { queryKeys } from "@/lib/queries";
import { toast } from "@/state/toasts";
import { MAX_TEXT } from "./space";
import { captureText } from "./useSpace";

/** WebKitGTK and older WKWebViews can't size a field to its text: they grow it by hand. */
const fieldSizing = typeof CSS !== "undefined" && CSS.supports?.("field-sizing", "content");
/** Six lines of 22 px, then the field scrolls. */
const MAX_HEIGHT = 6 * 22;

/**
 * The one-line capture into Space's inbox, like the "Festhalten" bar in Kontakte: Enter saves,
 * Shift+Enter makes a new line, the field grows up to six lines. Also inside the quick capture dialog.
 */
export function SpaceCaptureBar({
  accountId,
  initialText = "",
  autoFocus,
  onDone,
  className,
}: {
  accountId: string;
  initialText?: string;
  autoFocus?: boolean;
  onDone?: () => void;
  className?: string;
}) {
  const { t } = useT();
  const phone = useIsPhone();
  const [text, setText] = useState(initialText);
  const [busy, setBusy] = useState(false);
  const [tall, setTall] = useState(false);
  const field = useRef<HTMLTextAreaElement>(null);
  const client = useQueryClient();
  const dictation = useDictation((said) => setText((before) => [before.trimEnd(), said].filter(Boolean).join(" ")));
  useLayoutEffect(() => {
    const el = field.current;
    if (!el) return;
    if (!fieldSizing) {
      el.style.height = "auto";
      el.style.height = `${Math.min(el.scrollHeight, MAX_HEIGHT)}px`;
    }
    // More than one line: the corners round less, so the text doesn't run into them.
    setTall(el.scrollHeight > 34);
  }, [text]);
  const submit = async (event?: FormEvent) => {
    event?.preventDefault();
    // Dictated text still comes, so not before it's there.
    if (!text.trim() || busy || dictation.listening) return;
    setBusy(true);
    const saved = await captureText(accountId, text);
    setBusy(false);
    if (!saved) return;
    void client.invalidateQueries({ queryKey: queryKeys.space });
    setText("");
    field.current?.focus();
    onDone?.();
  };
  return (
    <form
      className={clsx(
        // uwu-bare-field drops the square ring around the textarea; the pill shows the focus instead.
        "uwu-bare-field flex items-end gap-2 border border-hairline bg-surface py-1.5 pr-1.5 pl-4 shadow-sm focus-within:shadow-[var(--uwu-focus)]",
        tall ? "rounded-[22px]" : "rounded-full",
        className,
      )}
      onSubmit={(e) => void submit(e)}
    >
      <Icon icon={ICONS.edit} className="mb-2.5 shrink-0 text-accent-ink" />
      <textarea
        ref={field}
        rows={1}
        value={text}
        maxLength={MAX_TEXT}
        readOnly={busy}
        autoFocus={autoFocus}
        enterKeyHint="send"
        aria-label={t("space.capture.label")}
        placeholder={t(dictation.listening ? "space.capture.listening" : "space.capture.placeholder")}
        onChange={(event) => setText(event.target.value)}
        onKeyDown={(event) => {
          if (event.key !== "Enter" || event.shiftKey) return;
          event.preventDefault();
          // Enter that confirms an IME's word (Japanese, Chinese) isn't a send.
          if (event.nativeEvent.isComposing || event.keyCode === 229) return;
          void submit();
        }}
        style={{ maxHeight: MAX_HEIGHT }}
        className="[field-sizing:content] min-h-10 min-w-0 flex-1 resize-none bg-transparent py-[9px] text-body leading-[22px] placeholder:text-muted focus:outline-none"
      />
      {dictation.available && (
        <IconButton
          icon={CHANNEL_ICONS.mic}
          label={dictation.listening ? t("space.capture.dictateStop") : t("space.capture.dictate")}
          aria-pressed={dictation.listening}
          onClick={dictation.toggle}
          className={clsx("shrink-0", dictation.listening && "bg-accent text-on-accent")}
        />
      )}
      {text.trim() && (
        <Button
          type="submit"
          variant="primary"
          size="sm"
          icon={ICONS.send}
          busy={busy}
          disabled={dictation.listening}
          aria-label={t("space.capture.send")}
          title={phone ? undefined : t("space.capture.sendHint")}
          className="mb-0.5 size-9 shrink-0 rounded-full p-0"
        />
      )}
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
