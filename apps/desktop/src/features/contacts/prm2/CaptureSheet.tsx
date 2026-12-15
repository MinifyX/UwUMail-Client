import { Button, CHANNEL_ICONS, Icon, IconButton, ICONS, TextArea } from "@uwusuite/design";
import clsx from "clsx";
import { useEffect, useId, useRef, useState } from "react";
import { backend } from "@/backend/backend";
import type { CaptureProposal } from "@/backend/prmChannels";
import { Dialog } from "@/components/ui/Dialog";
import { useT } from "@/i18n";
import { isIos } from "@/lib/device";
import { toast } from "@/state/toasts";
import { useContactsUi } from "../state";
import { useContacts } from "../useContactsData";
import { usePrm2Api, usePrm2Run } from "./usePrm2";

/** The platform's speech recognition, where the app may use it (see `speechAvailable`). */
interface Recognition {
  lang: string;
  continuous: boolean;
  interimResults: boolean;
  onresult: ((event: { results: ArrayLike<ArrayLike<{ transcript: string }> & { isFinal: boolean }> }) => void) | null;
  onend: (() => void) | null;
  onerror: (() => void) | null;
  start(): void;
  stop(): void;
}

function recognitionClass(): (new () => Recognition) | null {
  const w = window as unknown as {
    SpeechRecognition?: new () => Recognition;
    webkitSpeechRecognition?: new () => Recognition;
  };
  return w.SpeechRecognition ?? w.webkitSpeechRecognition ?? null;
}

/**
 * Voice notes are written down by the device's own speech recognition, and only where that is the
 * platform's (iOS, §9.2). Other web views send the audio to a third party, so there is no mic.
 * The audio is never stored.
 */
export const speechAvailable = () => isIos && recognitionClass() !== null;

/** Text or a voice note → what the AI found → the ticked ones become entries. */
export function CaptureSheet() {
  const { t } = useT();
  const capture = useContactsUi((s) => s.capture);
  const close = () => useContactsUi.setState({ capture: null, captureText: null });
  return (
    <Dialog open={capture !== null} onClose={close} title={t("prm2.capture.title")} width="md">
      {capture && (
        <CaptureBody
          contactIds={capture.contactIds}
          initial={useContactsUi.getState().captureText ?? ""}
          onClose={close}
        />
      )}
    </Dialog>
  );
}

function CaptureBody({ contactIds, initial, onClose }: { contactIds: string[]; initial: string; onClose: () => void }) {
  const { t, i18n } = useT();
  const api = usePrm2Api();
  const run = usePrm2Run();
  const { data: contacts = [] } = useContacts();
  const [text, setText] = useState(initial);
  const [proposals, setProposals] = useState<CaptureProposal[] | null>(null);
  const [ticked, setTicked] = useState<Set<number>>(new Set());
  const [busy, setBusy] = useState(false);
  const [listening, setListening] = useState(false);
  const [voice, setVoice] = useState(false);
  const recognition = useRef<Recognition | null>(null);
  const textId = useId();
  // The microphone stops with the sheet.
  useEffect(() => () => recognition.current?.stop(), []);

  const listen = () => {
    const Class = recognitionClass();
    if (!Class) return;
    if (listening) {
      recognition.current?.stop();
      return;
    }
    const r = new Class();
    r.lang = i18n.language === "de" ? "de-DE" : "en-US";
    r.continuous = true;
    r.interimResults = false;
    const before = text;
    r.onresult = (event) => {
      const said = Array.from(event.results)
        .map((result) => result[0]?.transcript ?? "")
        .join(" ");
      setText([before, said].filter(Boolean).join(" "));
      setVoice(true);
    };
    r.onend = () => setListening(false);
    r.onerror = () => {
      setListening(false);
      toast(t("prm2.capture.micFailed"), "error");
    };
    recognition.current = r;
    setListening(true);
    r.start();
  };

  const analyse = async () => {
    if (!api || !text.trim()) return;
    setBusy(true);
    const found = await run(() => api.capture(text.trim(), contactIds));
    setBusy(false);
    if (found) {
      setProposals(found);
      setTicked(new Set(found.map((_, index) => index)));
    }
  };

  const save = async () => {
    if (!proposals) return;
    setBusy(true);
    const chosen = proposals.filter((_, index) => ticked.has(index));
    const ok = await run(async () => {
      for (const proposal of chosen) await backend().createContactEntry(proposal.entry);
      return true;
    }, "prm.toast.saved");
    setBusy(false);
    if (ok) onClose();
  };

  const nameOf = (id: string) => contacts.find((contact) => contact.id === id)?.displayName ?? "";
  const mic = speechAvailable();

  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-col gap-1.5 rounded-2xl bg-canvas p-3">
        <label htmlFor={textId} className="flex items-center gap-1.5 text-meta text-muted">
          <Icon icon={voice ? CHANNEL_ICONS.mic : ICONS.edit} size="xs" />
          {voice ? t("prm2.capture.voice") : t("prm2.capture.label")}
        </label>
        <div className="flex items-start gap-2">
          <TextArea
            id={textId}
            rows={4}
            value={text}
            maxLength={20000}
            placeholder={t("prm2.capture.placeholder")}
            onChange={(event) => {
              setText(event.target.value);
              setProposals(null);
            }}
            className="flex-1"
          />
          {mic && (
            <IconButton
              icon={CHANNEL_ICONS.mic}
              label={listening ? t("prm2.capture.stop") : t("prm2.capture.speak")}
              aria-pressed={listening}
              onClick={listen}
              className={clsx(listening && "bg-accent text-on-accent")}
            />
          )}
        </div>
      </div>

      {proposals && (
        <section className="flex flex-col gap-2" aria-labelledby={`${textId}-found`}>
          <h3 id={`${textId}-found`} className="text-body font-bold">
            {t("prm2.capture.found")}
          </h3>
          {proposals.length === 0 ? (
            <p className="text-meta text-muted">{t("prm2.capture.nothing")}</p>
          ) : (
            <ul className="flex flex-col divide-y divide-hairline rounded-2xl border border-hairline">
              {proposals.map((proposal, index) => {
                const id = `${textId}-p${index}`;
                return (
                  <li key={index} className="flex items-start gap-3 px-3 py-2.5">
                    <input
                      id={id}
                      type="checkbox"
                      checked={ticked.has(index)}
                      onChange={(event) => {
                        const next = new Set(ticked);
                        if (event.target.checked) next.add(index);
                        else next.delete(index);
                        setTicked(next);
                      }}
                      className="mt-1 size-5 shrink-0 accent-[var(--uwu-accent)]"
                    />
                    <label htmlFor={id} className="flex min-w-0 flex-1 flex-col">
                      <span className="text-body font-semibold break-words">
                        {t(`prm.kind.${proposal.entry.kind}`)}
                        {proposal.entry.title ? `: ${proposal.entry.title}` : ""}
                      </span>
                      <span className="text-meta break-words text-muted">
                        {[proposal.entry.contactIds.map(nameOf).filter(Boolean).join(", "), proposal.reason]
                          .filter(Boolean)
                          .join(" · ")}
                      </span>
                    </label>
                  </li>
                );
              })}
            </ul>
          )}
          <p className="text-meta text-muted">{t("prm2.capture.hint")}</p>
        </section>
      )}
      <div className="flex justify-end gap-2">
        <Button variant="ghost" onClick={onClose}>
          {t("common.cancel")}
        </Button>
        {proposals ? (
          <Button variant="primary" busy={busy} disabled={ticked.size === 0} onClick={() => void save()}>
            {t("common.save")}
          </Button>
        ) : (
          <Button variant="primary" busy={busy} disabled={!text.trim()} onClick={() => void analyse()}>
            {t("prm2.capture.analyse")}
          </Button>
        )}
      </div>
    </div>
  );
}
