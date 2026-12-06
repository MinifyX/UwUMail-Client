import { useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { backend } from "@/backend/backend";
import type { Account, ContactsAccount } from "@/backend/types";
import { Button, Field, Select, TextInput } from "@uwusuite/design";
import { useT } from "@/i18n";
import { queryKeys } from "@/lib/queries";
import { toast } from "@/state/toasts";
import { SignInAgainHint } from "../accounts/SignInAgain";
import { useCalendars } from "../calendar/useCalendarData";
import { useContactsAccounts } from "../contacts/useContactsData";
import { usePrmSettings, useSavePrmSetting } from "../contacts/usePrmData";
import { caldavUrlProblem } from "./AccountCalendar";

const reason = (error: unknown) => (error instanceof Error ? error.message : String(error));

/**
 * Settings → Mailboxes, per mailbox: where its address books come from (the UwUMail server,
 * CardDAV, or why there are none), and a CardDAV address for servers UwUMail doesn't find by itself.
 */
export function AccountContacts({ account }: { account: Account }) {
  const { t } = useT();
  const { data: sources, isPending, isFetching } = useContactsAccounts();
  const source = sources?.find((entry) => entry.accountId === account.id);
  return (
    <div className="flex basis-full flex-col gap-2.5 border-t border-hairline pt-2.5">
      <div className="flex items-baseline justify-between gap-3">
        <span className="text-[13px] font-semibold text-muted">{t("accountContacts.title")}</span>
        <span className="min-w-0 text-right text-[13px]" aria-live="polite">
          {isPending || (isFetching && !source) ? (
            <span className="text-muted">{t("accountContacts.checking")}</span>
          ) : (
            <SourceLabel source={source} />
          )}
        </span>
      </div>
      {source?.needsSignIn ? (
        <SignInAgainHint accountId={account.id} />
      ) : (
        source &&
        source.source === null &&
        source.problem && <p className="text-[12.5px] break-words text-muted">{source.problem}</p>
      )}
      {/* Microsoft and Google sign-ins can't log in to CardDAV; the UwUMail server has its own address books. */}
      {account.auth === "password" && source && source.source !== "jmap" && (
        <CardDavUrl key={source.carddavUrl ?? ""} account={account} source={source} />
      )}
      {source?.prmCalendars && <PrmCalendars accountId={account.id} />}
    </div>
  );
}

function SourceLabel({ source }: { source: ContactsAccount | undefined }) {
  const { t } = useT();
  if (source?.source === "jmap") return <span className="font-semibold">{t("accountContacts.source.jmap")}</span>;
  if (source?.source === "carddav") return <span className="font-semibold">{t("accountContacts.source.carddav")}</span>;
  if (source?.source === "microsoft")
    return <span className="font-semibold">{t("accountContacts.source.microsoft")}</span>;
  if (source?.source === "google") return <span className="font-semibold">{t("accountContacts.source.google")}</span>;
  return <span className="text-muted">{t("accountContacts.unavailable")}</span>;
}

function CardDavUrl({ account, source }: { account: Account; source: ContactsAccount }) {
  const { t } = useT();
  const client = useQueryClient();
  const saved = source.carddavUrl ?? "";
  const [text, setText] = useState(saved);
  const [tried, setTried] = useState(false);
  const [busy, setBusy] = useState<"save" | "clear" | "check" | null>(null);
  const trimmed = text.trim();
  const problem = trimmed ? caldavUrlProblem(trimmed) : null;
  const changed = trimmed !== saved;

  /** Stores the address (null: none) and looks for the address books again; says what came of it. */
  const apply = async (url: string | null, kind: "save" | "clear" | "check") => {
    setBusy(kind);
    try {
      await backend().setCardDavUrl(account.id, url);
    } catch (error) {
      toast(t("accountContacts.failed", { reason: reason(error) }), "error");
      setBusy(null);
      return;
    }
    await Promise.all([
      client.invalidateQueries({ queryKey: ["contactsAvailable"] }),
      client.invalidateQueries({ queryKey: queryKeys.addressBooks }),
      client.invalidateQueries({ queryKey: queryKeys.contacts }),
    ]);
    const found = await client.fetchQuery({
      queryKey: queryKeys.contactsAccounts,
      queryFn: () => backend().contactsAccounts(),
      staleTime: 0,
    });
    setBusy(null);
    const now = found.find((entry) => entry.accountId === account.id);
    if (now?.source) toast(t("accountContacts.found"), "success");
    else if (kind === "clear") toast(t("accountContacts.cleared"), "info");
    else toast(t("accountContacts.notFound", { reason: now?.problem ?? "" }), "error");
  };

  return (
    <form
      className="flex flex-col gap-2"
      // The browser's own check would stand in for the explanation below the field.
      noValidate
      onSubmit={(event) => {
        event.preventDefault();
        setTried(true);
        if (!trimmed || problem) return;
        void apply(trimmed, "save");
      }}
    >
      <Field
        label={t("accountContacts.url")}
        hint={t("accountContacts.urlHint")}
        error={tried && problem ? t(`accountCalendar.problem.${problem}`) : undefined}
      >
        {(id) => (
          <TextInput
            id={id}
            type="url"
            inputMode="url"
            autoComplete="off"
            spellCheck={false}
            placeholder="https://dav.example.com/"
            value={text}
            onChange={(event) => setText(event.target.value)}
          />
        )}
      </Field>
      <div className="flex flex-wrap gap-2">
        {changed && trimmed && (
          <Button type="submit" size="sm" variant="primary" busy={busy === "save"} disabled={busy !== null}>
            {t("common.save")}
          </Button>
        )}
        <Button
          size="sm"
          busy={busy === "check"}
          disabled={busy !== null}
          onClick={() => void apply(saved || null, "check")}
        >
          {t("accountContacts.check")}
        </Button>
        {saved && (
          <Button
            size="sm"
            variant="ghost"
            busy={busy === "clear"}
            disabled={busy !== null}
            onClick={() => void apply(null, "clear")}
          >
            {t("accountContacts.clear")}
          </Button>
        )}
      </div>
    </form>
  );
}

/** Which calendar activities and reminders of this mailbox go to; only when its server makes events of them. */
function PrmCalendars({ accountId }: { accountId: string }) {
  const { t } = useT();
  const { data: settings } = usePrmSettings(accountId);
  const { data: calendars = [] } = useCalendars();
  const save = useSavePrmSetting(accountId);
  if (!settings) return null;
  const own = calendars.filter(
    (calendar) => calendar.accountId === accountId && calendar.mayWrite && !calendar.sharedBy && !calendar.isBirthdays,
  );
  const picker = (key: "activitiesCalendar" | "remindersCalendar", hint?: string) => (
    <Field label={t(`calendar.prm.${key}`)} hint={hint}>
      {(id) => (
        <Select
          id={id}
          value={settings[key]}
          onChange={(event) => void save({ ...settings, [key]: event.target.value })}
        >
          <option value="auto">{t("calendar.prm.auto")}</option>
          <option value="off">{t("calendar.prm.off")}</option>
          {own.map((calendar) => (
            <option key={calendar.id} value={calendar.id}>
              {calendar.name}
            </option>
          ))}
        </Select>
      )}
    </Field>
  );
  return (
    <>
      {picker("activitiesCalendar")}
      {picker("remindersCalendar", t("calendar.prm.remindersOffHint"))}
    </>
  );
}
