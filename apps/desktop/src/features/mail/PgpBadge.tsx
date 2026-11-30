import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useRef, useState } from "react";
import { backend } from "@/backend/backend";
import type { Message, PgpVerifyStatus } from "@/backend/types";
import { ICONS } from "@uwusuite/design";
import { Button } from "@uwusuite/design";
import { Dialog } from "@/components/ui/Dialog";
import { useT } from "@/i18n";
import { toast } from "@/state/toasts";

/** Group a 40-hex fingerprint into 4-char blocks for display. */
function prettyFingerprint(fpr: string): string {
  const hex = fpr.replace(/[^A-Fa-f0-9]/g, "").toUpperCase();
  return hex.match(/.{1,4}/g)?.join(" ") ?? hex;
}

/**
 * Shows the automatic verification state of a signed message (inline PGP or
 * PGP/MIME). Verification reads the original raw message and checks it against
 * keys the user imported — no network, no auto-fetch. An unknown key dialog
 * shows its identity and can fetch the public key from keys.openpgp.org on an
 * explicit click, with a file-import fallback for offline use.
 */
export function PgpBadge({ message }: { message: Message }) {
  const { t } = useT();
  const client = useQueryClient();
  const file = useRef<HTMLInputElement>(null);
  const [details, setDetails] = useState(false);
  const [busy, setBusy] = useState(false);
  const [fetchError, setFetchError] = useState("");
  const { data, isLoading, isError, refetch } = useQuery<PgpVerifyStatus>({
    queryKey: ["pgpVerify", message.id],
    queryFn: () => backend().pgpVerify(message.id),
    staleTime: 5 * 60_000,
  });
  // Trust the verifier, not a cached Message.pgpSigned flag: after a DB
  // migration or a re-sync the frontend can hold an older Message whose flag
  // was never set. pgpVerify reads the raw message itself, so it is authoritative.
  // Show nothing while loading or for unsigned mail, so ordinary mail never
  // flashes a badge.
  if (isLoading || !data || data.status === "notSigned") return null;

  const finishImport = async (armor: string, name: string) => {
    const key = await backend().pgpImportKey(armor);
    toast(t("pgp.imported", { name, id: key.userId || key.fingerprint.slice(0, 16) }), "success");
    await client.invalidateQueries({ queryKey: ["pgpVerify"] });
    await client.invalidateQueries({ queryKey: ["pgpKeys"] });
    await refetch();
  };

  const fetchFromServer = async () => {
    if (data?.status !== "unknownKey" || !data.fingerprint) return;
    setBusy(true);
    setFetchError("");
    try {
      const armor = await backend().pgpFetchKey(data.fingerprint);
      await finishImport(armor, "keys.openpgp.org");
      setDetails(false);
    } catch (error) {
      const reason = error instanceof Error ? error.message : String(error);
      setFetchError(reason);
      toast(t("pgp.importFailed", { reason }), "error");
    } finally {
      setBusy(false);
    }
  };

  const importFile = async (text: string, name: string) => {
    setBusy(true);
    setFetchError("");
    try {
      await finishImport(text, name);
      setDetails(false);
    } catch (error) {
      const reason = error instanceof Error ? error.message : String(error);
      setFetchError(reason);
      toast(t("pgp.importFailed", { reason }), "error");
    } finally {
      setBusy(false);
    }
  };

  const look = (() => {
    if (isError) return { cls: "bg-warning-tint text-warning-ink", icon: ICONS.warning, label: "pgp.error" };
    switch (data.status) {
      case "verified":
        return { cls: "bg-success-tint text-success-ink", icon: ICONS.success, label: "pgp.verified" };
      case "unknownKey":
        return { cls: "bg-warning-tint text-warning-ink", icon: ICONS.warning, label: "pgp.unknown" };
      case "invalid":
        return { cls: "bg-danger-tint text-danger-ink", icon: ICONS.warning, label: "pgp.invalid" };
      default:
        return { cls: "bg-surface text-muted", icon: ICONS.info, label: "pgp.none" };
    }
  })();

  return (
    <>
      <Button
        size="sm"
        variant="ghost"
        className={`h-7 gap-1 rounded-full px-2.5 text-[12px] font-bold ${look.cls}`}
        icon={look.icon}
        onClick={() => {
          setFetchError("");
          setDetails(true);
        }}
        title={t(look.label)}
      >
        {t(look.label)}
      </Button>
      <input
        ref={file}
        type="file"
        accept=".asc,.pub,.pgp,text/plain"
        className="hidden"
        onChange={(e) => {
          const f = e.target.files?.[0];
          if (!f) return;
          void f.text().then((text) => importFile(text, f.name));
          e.target.value = "";
        }}
      />
      <Dialog open={details} onClose={() => setDetails(false)} title={t("pgp.title")} width="sm">
        <div className="flex flex-col gap-3 px-6 py-4 text-[13px]">
          <p className="text-muted">{t("pgp.body")}</p>
          {data?.status === "verified" && (
            <>
              <p>
                <span className="font-semibold">{t("pgp.signer")}:</span> {data.userId || "—"}
              </p>
              <p className="selectable font-mono text-[12px] break-all">{prettyFingerprint(data.fingerprint)}</p>
            </>
          )}
          {data?.status === "unknownKey" && (
            <>
              <p className="text-muted">{t("pgp.unknownHint")}</p>
              {data.fingerprint ? (
                <div className="rounded-2xl bg-canvas px-4 py-2">
                  <p className="text-[11px] font-semibold text-muted">{t("pgp.fingerprint")}</p>
                  <p className="selectable font-mono text-[12px] break-all">{prettyFingerprint(data.fingerprint)}</p>
                  <p className="mt-1 text-[11px] text-muted">
                    {t("pgp.keyId")}: {data.fingerprint.slice(-16)}
                  </p>
                  <p className="text-[11px] text-muted">
                    {t("pgp.signerEmail")}: {message.from.email}
                  </p>
                </div>
              ) : (
                <p className="text-danger-ink">{t("pgp.noKeyId")}</p>
              )}
              {fetchError && <p className="text-[12px] text-danger-ink">{fetchError}</p>}
              <div className="flex flex-wrap gap-2">
                {data.fingerprint && (
                  <Button size="sm" icon={ICONS.download} busy={busy} onClick={() => void fetchFromServer()}>
                    {t("pgp.fetchKey")}
                  </Button>
                )}
                <Button size="sm" variant="ghost" icon={ICONS.add} busy={busy} onClick={() => file.current?.click()}>
                  {t("pgp.importKeyFile")}
                </Button>
              </div>
              <p className="text-[11px] text-muted">{t("pgp.fetchHint")}</p>
            </>
          )}
          {data?.status === "invalid" && <p className="text-danger-ink">{t("pgp.invalidHint")}</p>}
          <div className="flex justify-end pt-1">
            <Button variant="ghost" onClick={() => setDetails(false)}>
              {t("common.close")}
            </Button>
          </div>
        </div>
      </Dialog>
    </>
  );
}
