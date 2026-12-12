import { useId, useState } from "react";
import { backend } from "@/backend/backend";
import { Button, TextInput } from "@uwusuite/design";
import { useT } from "@/i18n";
import { hideProxyPassword, withSavedProxyPassword } from "@/lib/proxyLogin";
import { useSettings } from "@/state/settings";
import { toast } from "@/state/toasts";
import { Row } from "./Row";

/**
 * The proxy a mail's remote pictures, sender pictures and one-click unsubscribes take, e.g. a VPN's
 * SOCKS5 proxy. Mail itself never does. Checked by the app before it is kept.
 */
export function PrivacyProxy() {
  const { t } = useT();
  const saved = useSettings((s) => s.privacyProxy);
  const update = useSettings((s) => s.update);
  // The password in a proxy login never shows again once saved (security-audit EG-6).
  const [text, setText] = useState(() => hideProxyPassword(saved));
  const [invalid, setInvalid] = useState(false);
  const [busy, setBusy] = useState(false);
  const errorId = useId();
  const trimmed = withSavedProxyPassword(text.trim(), saved);

  const save = async () => {
    setBusy(true);
    try {
      await backend().setPrivacyProxy(trimmed);
      update({ privacyProxy: trimmed });
      setText(hideProxyPassword(trimmed));
      setInvalid(false);
      toast(trimmed ? t("settings.proxySaved") : t("settings.proxyRemoved"), "success");
    } catch {
      setInvalid(true);
    } finally {
      setBusy(false);
    }
  };

  return (
    <Row label={t("settings.proxy")} description={t("settings.proxyDesc")}>
      <form
        className="flex flex-col gap-2"
        noValidate
        onSubmit={(event) => {
          event.preventDefault();
          void save();
        }}
      >
        <TextInput
          type="text"
          inputMode="url"
          autoComplete="off"
          spellCheck={false}
          aria-label={t("settings.proxy")}
          aria-invalid={invalid || undefined}
          aria-describedby={invalid ? errorId : undefined}
          placeholder="socks5://127.0.0.1:1080"
          value={text}
          onChange={(event) => setText(event.target.value)}
        />
        {invalid && (
          <p id={errorId} role="alert" className="text-meta text-danger-ink">
            {t("settings.proxyInvalid")}
          </p>
        )}
        {trimmed !== saved && (
          <Button type="submit" size="sm" variant="primary" busy={busy} className="self-start">
            {t("common.save")}
          </Button>
        )}
      </form>
    </Row>
  );
}
