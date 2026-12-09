import { copyText } from "@/lib/clipboard";
import clsx from "clsx";
import { Button, Field, Icon, ICONS, Segmented, Select, TextInput } from "@uwusuite/design";
import { useEffect, useState, type ReactNode } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { backend, BackendError } from "@/backend/backend";
import {
  ACCOUNT_COLORS,
  type Account,
  type AccountColor,
  type DiscoveredSettings,
  type Protocol,
  type Security,
  type ServerSettings,
} from "@/backend/types";
import { COLOR_CLASSES } from "@/components/ui/Avatar";
import { useT } from "@/i18n";
import { isEmail } from "@/lib/format";
import { queryKeys } from "@/lib/queries";
import { useSettings, type Workspace } from "@/state/settings";
import { WorkspacePicker } from "../workspaces/WorkspaceSettings";
import { switchWorkspace } from "../workspaces/workspaces";
import { AppPasswordNameField, useAppPasswordName } from "./UumailLogin";

interface AccountSetupProps {
  onDone: (account: Account) => void;
  footer?: ReactNode;
  /** Tells a dialog around this form whether closing would throw entries away. */
  onDirtyChange?: (dirty: boolean) => void;
}

const PROVIDER_NAMES = { microsoft: "Microsoft", google: "Google" } as const;

/** Refusals that an administrator's approval would not change. */
const BEYOND_CONSENT = new Set(["oauth_not_configured", "not_supported", "invalid_input", "connection_failed"]);

/**
 * Exchange Online's fixed hosts, for switching a mailbox to Microsoft by hand
 * when discovery got it wrong. Keep in step with `microsoft_settings` in
 * crates/uumail-core/src/autoconfig.rs.
 */
const MICROSOFT_SERVERS = {
  imap: { host: "outlook.office365.com", port: 993, security: "tls" },
  smtp: { host: "smtp.office365.com", port: 587, security: "starttls" },
} as const satisfies { imap: ServerSettings; smtp: ServerSettings };

function ServerFields({
  label,
  value,
  onChange,
}: {
  label: string;
  value: ServerSettings;
  onChange: (v: ServerSettings) => void;
}) {
  const { t } = useT();
  return (
    <fieldset className="flex flex-col gap-3 rounded-2xl border border-hairline p-4">
      <legend className="px-1 text-[13px] font-bold">{label}</legend>
      <div className="grid grid-cols-[1fr_96px] gap-3">
        <Field label={t("account.host")}>
          {(id) => (
            <TextInput
              id={id}
              value={value.host}
              onChange={(e) => onChange({ ...value, host: e.target.value.trim() })}
            />
          )}
        </Field>
        <Field label={t("account.port")}>
          {(id) => (
            <TextInput
              id={id}
              inputMode="numeric"
              value={value.port}
              onChange={(e) => onChange({ ...value, port: Number(e.target.value.replace(/\D/g, "")) || 0 })}
            />
          )}
        </Field>
      </div>
      <Field label={t("account.security")}>
        {(id) => (
          <Select
            id={id}
            value={value.security}
            onChange={(e) => onChange({ ...value, security: e.target.value as Security })}
          >
            <option value="tls">{t("security.tls")}</option>
            <option value="starttls">{t("security.starttls")}</option>
            <option value="none">{t("security.none")}</option>
          </Select>
        )}
      </Field>
    </fieldset>
  );
}

export function AccountSetup({ onDone, footer, onDirtyChange }: AccountSetupProps) {
  const { t } = useT();
  const client = useQueryClient();
  const [displayName, setDisplayName] = useState("");
  const [email, setEmail] = useState("");
  // What the mailbox is called in UUMail; starts as the address.
  const [accountName, setAccountName] = useState("");
  // Sign in with UUMail (an app password the server makes) instead of typing a password.
  const [useUumailLogin, setUseUumailLogin] = useState(true);
  const appPassword = useAppPasswordName();
  const [password, setPassword] = useState("");
  const [color, setColor] = useState<AccountColor>("pink");
  const [settings, setSettings] = useState<DiscoveredSettings | null>(null);
  const [protocol, setProtocol] = useState<Protocol>("imap");
  const [showServers, setShowServers] = useState(false);
  // A shared mailbox is opened with someone else's sign-in.
  const [signInAs, setSignInAs] = useState("");
  // Offered after a refused Microsoft sign-in, for the company's administrators.
  const [consentUrl, setConsentUrl] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);
  const [showSharedMailbox, setShowSharedMailbox] = useState(false);
  const [busy, setBusy] = useState<"discover" | "connect" | "passkey" | null>(null);
  const [error, setError] = useState<string | null>(null);
  // Providers that sign in with OAuth still take an app password; offered when this build has no
  // client id, and as a second way in always.
  const [passwordInstead, setPasswordInstead] = useState(false);
  const workspaces = useSettings((s) => s.workspaces);
  // A new mailbox joins the workspace that's open, unless picked otherwise.
  const [workspace, setWorkspace] = useState<Workspace>(() => useSettings.getState().activeWorkspace);

  const dirty =
    displayName.trim() !== "" || email.trim() !== "" || password !== "" || signInAs.trim() !== "" || settings !== null;
  useEffect(() => {
    onDirtyChange?.(dirty);
    return () => onDirtyChange?.(false);
  }, [dirty, onDirtyChange]);

  const describeError = (reason: unknown) => {
    if (reason instanceof BackendError) {
      if (reason.code === "auth_failed") return t("account.errorAuth");
      if (reason.code === "connection_failed") return t("account.errorConnection");
      if (reason.code === "invalid_input") return t("account.errorInvalid");
      if (reason.code === "imap_disabled") return t("account.errorImapDisabled");
      if (reason.code === "smtp_disabled") return t("account.errorSmtpDisabled");
      if (reason.code === "admin_consent_required") return t("account.errorAdminConsent");
      if (reason.code === "oauth_not_configured" && settings?.oauth)
        return t("account.errorOauthMissing", { provider: PROVIDER_NAMES[settings.oauth] });
      // The browser demo is the only place that calls a provider sign-in unsupported.
      if (reason.code === "not_supported" && settings?.oauth)
        return t("account.errorOauthDemo", { provider: PROVIDER_NAMES[settings.oauth] });
      return reason.message;
    }
    return String(reason);
  };

  /** Android's native Passkey: challenge → WebAuthn sheet → app password → account. */
  const passkey = async () => {
    if (!settings?.jmap?.trim()) return;
    setBusy("passkey");
    setError(null);
    try {
      const options = await backend().passkeyOptions(settings.jmap.trim());
      const credential = await backend().passkeyGet(options);
      const added = await backend().addAccountPasskey(
        settings.jmap.trim(),
        email.trim(),
        appPassword.name.trim() || email.trim(),
        credential,
      );
      onDone(added);
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : String(reason));
    } finally {
      setBusy(null);
    }
  };

  const discover = async () => {
    if (!isEmail(email)) {
      setError(t("account.errorInvalid"));
      return;
    }
    setError(null);
    setBusy("discover");
    try {
      const found = await backend().discoverSettings(email.trim());
      setSettings(found);
      setAccountName(email.trim());
      setUseUumailLogin(true);
      // JMAP whenever the server offers it; IMAP stays one click away.
      setProtocol(found.jmap && !found.oauth ? "jmap" : "imap");
      setShowServers(found.source === "guess" && !found.jmap);
    } catch (reason) {
      setError(describeError(reason));
    } finally {
      setBusy(null);
    }
  };

  const jmapPossible = Boolean(settings && !settings.oauth && settings.jmap?.trim());
  const usesJmap = jmapPossible && protocol === "jmap";
  // The server makes an app password itself; an older UUMail server or any other gets a password.
  const uumailPossible = jmapPossible && Boolean(settings?.uumailLogin);
  const uumailLogin = uumailPossible && useUumailLogin;
  const isFastmail = /fastmail/i.test(`${settings?.providerName ?? ""} ${settings?.jmap ?? ""}`);

  const connect = async () => {
    if (!settings) return;
    setError(null);
    setBusy("connect");
    try {
      const account = await backend().addAccount({
        displayName: displayName.trim() || email.split("@")[0]!,
        email: email.trim(),
        auth: settings.oauth && !passwordInstead ? settings.oauth : "password",
        password: (settings.oauth && !passwordInstead) || uumailLogin ? undefined : password,
        imap: settings.imap,
        smtp: settings.smtp,
        username: settings.username,
        color,
        protocol: jmapPossible ? protocol : "imap",
        jmapUrl: settings.oauth ? undefined : settings.jmap?.trim() || undefined,
        signInAs: settings.oauth ? signInAs.trim() || undefined : undefined,
        accountName: accountName.trim() || undefined,
        appPasswordName: uumailLogin ? appPassword.name.trim() : undefined,
      });
      if (useSettings.getState().workspaces) {
        useSettings.getState().setAccountWorkspace(account.id, workspace);
        // Right where the new mailbox shows up.
        switchWorkspace(workspace);
      }
      await Promise.all([
        client.invalidateQueries({ queryKey: queryKeys.accounts }),
        client.invalidateQueries({ queryKey: queryKeys.folders }),
      ]);
      onDone(account);
    } catch (reason) {
      setError(describeError(reason));
      // Microsoft often shows its "needs admin approval" page instead of coming
      // back with a reason, so the link is worth offering after any refused
      // Microsoft sign-in, not only after the error code that names it. It is
      // not worth offering where approval is beside the point.
      const pointless = reason instanceof BackendError && BEYOND_CONSENT.has(reason.code);
      if (settings.oauth === "microsoft" && !pointless) {
        try {
          setConsentUrl(await backend().microsoftAdminConsentUrl(email.trim()));
        } catch {
          // A build without a client id has no link to offer either.
        }
      }
    } finally {
      setBusy(null);
    }
  };

  const copyConsentUrl = async () => {
    if (!consentUrl) return;
    try {
      await copyText(consentUrl);
      setCopied(true);
      setTimeout(() => setCopied(false), 2000);
    } catch {
      // Clipboard denied: the link is on screen to copy by hand.
    }
  };

  // Discovery can miss a company mailbox: a hybrid setup, an on-premises
  // Exchange, a domain whose autoconfig file says otherwise. Both directions
  // stay one click away so nobody gets stuck on a password that cannot work.
  const switchToMicrosoft = () => {
    if (!settings) return;
    setSettings({
      ...settings,
      providerName: "Microsoft 365",
      oauth: "microsoft",
      source: "microsoft",
      imap: { ...MICROSOFT_SERVERS.imap },
      smtp: { ...MICROSOFT_SERVERS.smtp },
      username: email.trim(),
      jmap: undefined,
    });
    setPassword("");
    setProtocol("imap");
    setError(null);
    setConsentUrl(null);
  };

  const switchToPassword = () => {
    if (!settings) return;
    setSettings({ ...settings, oauth: undefined });
    setSignInAs("");
    setShowSharedMailbox(false);
    setConsentUrl(null);
    // The Microsoft hosts are almost certainly wrong now, so show them.
    setShowServers(true);
    setError(null);
  };

  if (!settings) {
    return (
      <form
        className="flex flex-col gap-4"
        onSubmit={(event) => {
          event.preventDefault();
          void discover();
        }}
      >
        <Field label={t("account.name")}>
          {(id) => (
            <TextInput
              id={id}
              value={displayName}
              autoComplete="name"
              placeholder={t("account.namePlaceholder")}
              onChange={(e) => setDisplayName(e.target.value)}
            />
          )}
        </Field>
        <Field label={t("account.email")} error={error}>
          {(id) => (
            <TextInput
              id={id}
              type="email"
              autoFocus
              autoComplete="email"
              value={email}
              placeholder={t("account.emailPlaceholder")}
              onChange={(e) => {
                setEmail(e.target.value);
                setError(null);
              }}
            />
          )}
        </Field>
        <div className="flex flex-col-reverse gap-3 pt-2 sm:flex-row sm:flex-wrap sm:items-center sm:justify-between">
          {footer ?? <span className="hidden sm:block" />}
          <Button type="submit" variant="primary" busy={busy === "discover"} className="max-w-full">
            {busy === "discover" ? t("account.discovering") : t("account.continue")}
          </Button>
        </div>
      </form>
    );
  }

  const provider = settings.oauth ? PROVIDER_NAMES[settings.oauth] : null;
  // The server that gets the password (or the sign-in), always in sight.
  const jmapHost = (() => {
    try {
      return settings.jmap ? new URL(settings.jmap).hostname : null;
    } catch {
      return null;
    }
  })();
  const serverHost = usesJmap && jmapHost ? jmapHost : settings.imap.host;
  // Unless the line above names it already, or the MX note below does.
  const showServer = !provider && !settings.viaMx && serverHost !== (settings.providerName ?? settings.imap.host);
  // Passwords would travel readable over these connections.
  const cleartext = usesJmap
    ? /^http:\/\//i.test(settings.jmap?.trim() ?? "")
    : !provider && (settings.imap.security === "none" || settings.smtp.security === "none");

  return (
    <form
      className="flex flex-col gap-4"
      onSubmit={(event) => {
        event.preventDefault();
        void connect();
      }}
    >
      <div className="flex flex-col gap-2 rounded-2xl bg-canvas px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-3">
        <div className="min-w-0">
          <p className="truncate text-[14px] font-bold">{email}</p>
          <p className="flex items-center gap-1.5 text-[12.5px] text-muted">
            {settings.source === "guess" ? (
              <Icon icon={ICONS.info} size="xs" className="shrink-0" />
            ) : (
              <Icon icon={ICONS.success} size="xs" className="shrink-0 text-success-ink" />
            )}
            {settings.source === "guess" && !settings.jmap
              ? t("account.guessed")
              : t("account.found", { provider: settings.providerName ?? settings.imap.host })}
          </p>
          {showServer && (
            <p className="flex items-center gap-1.5 text-[12.5px] break-all text-muted">
              <Icon icon={ICONS.server} size="xs" className="shrink-0" />
              {t("account.server", { host: serverHost })}
            </p>
          )}
        </div>
        <Button
          size="sm"
          variant="ghost"
          onClick={() => setSettings(null)}
          className="-ml-3 self-start sm:ml-0 sm:self-auto"
        >
          {t("account.changeAddress")}
        </Button>
      </div>

      {settings.viaMx && !provider && (
        <p role="note" className="flex gap-2 rounded-2xl bg-warning-tint px-4 py-3 text-[13px] text-warning-ink">
          <Icon icon={ICONS.warning} className="mt-0.5 shrink-0" />
          <span>
            <strong className="block break-all">{t("account.server", { host: settings.viaMx })}</strong>
            {t("account.serverViaMx")}
          </span>
        </p>
      )}

      <Field label={t("account.accountName")} hint={t("account.accountNameHint")}>
        {(id) => (
          <TextInput
            id={id}
            value={accountName}
            maxLength={100}
            placeholder={email.trim()}
            onChange={(e) => setAccountName(e.target.value)}
          />
        )}
      </Field>

      {jmapPossible && (
        <div className="flex flex-col gap-2">
          <span className="text-[13px] font-semibold text-muted">{t("account.protocol")}</span>
          <Segmented
            label={t("account.protocol")}
            value={protocol}
            onChange={setProtocol}
            options={[
              { value: "jmap", label: t("account.protocolJmap") },
              { value: "imap", label: t("account.protocolImap") },
            ]}
          />
          <p className="flex items-center gap-1.5 text-[12.5px] text-muted">
            <Icon icon={ICONS.automatic} size="xs" className="shrink-0 text-pink-ink" />
            {usesJmap ? t("account.protocolJmapHint") : t("account.protocolImapHint")}
          </p>
        </div>
      )}

      {provider && !passwordInstead ? (
        <div className="flex flex-col gap-3">
          <p className="flex gap-2 rounded-2xl bg-pink-tint/60 px-4 py-3 text-[13px] text-pink-ink">
            <Icon icon={ICONS.signIn} className="mt-0.5 shrink-0" />
            {t("account.oauthHint", { provider })}
          </p>
          {settings.oauth === "microsoft" && (
            <>
              <button
                type="button"
                onClick={() => setShowSharedMailbox(!showSharedMailbox)}
                aria-expanded={showSharedMailbox}
                className="flex items-center gap-1.5 self-start text-[13px] font-semibold text-muted hover:text-ink"
              >
                <Icon
                  icon={ICONS.expand}
                  className={clsx("transition-transform", !showSharedMailbox && "-rotate-90")}
                />
                {t("account.sharedMailbox")}
              </button>
              {showSharedMailbox && (
                <div className="animate-fade">
                  <Field label={t("account.signInAs")} hint={t("account.signInAsHint")}>
                    {(id) => (
                      <TextInput
                        id={id}
                        type="email"
                        autoComplete="email"
                        placeholder={t("account.emailPlaceholder")}
                        value={signInAs}
                        onChange={(e) => setSignInAs(e.target.value)}
                      />
                    )}
                  </Field>
                </div>
              )}
              <button
                type="button"
                onClick={switchToPassword}
                className="self-start text-[12.5px] text-muted underline underline-offset-2 hover:text-ink"
              >
                {t("account.usePasswordInstead")}
              </button>
            </>
          )}
          <button
            type="button"
            onClick={() => {
              setPasswordInstead(true);
              setError(null);
            }}
            className="self-start text-[12.5px] text-muted underline underline-offset-2 hover:text-ink"
          >
            {t("account.useProviderPassword", { provider })}
          </button>
        </div>
      ) : uumailLogin ? (
        <div className="flex flex-col gap-3">
          <p className="flex gap-2 rounded-2xl bg-pink-tint/60 px-4 py-3 text-[13px] text-pink-ink">
            <Icon icon={ICONS.signIn} className="mt-0.5 shrink-0" />
            {t("account.uumailLoginHint")}
          </p>
          <AppPasswordNameField value={appPassword.name} onChange={appPassword.setName} />
          <Button
            type="button"
            variant="primary"
            busy={busy === "passkey"}
            onClick={() => void passkey()}
            icon={ICONS.securityKey}
          >
            {t("account.passkeySignIn")}
          </Button>
          <button
            type="button"
            onClick={() => {
              setUseUumailLogin(false);
              setError(null);
            }}
            className="self-start text-[12.5px] text-muted underline underline-offset-2 hover:text-ink"
          >
            {t("account.useAppPassword")}
          </button>
        </div>
      ) : (
        <div className="flex flex-col gap-3">
          <Field
            label={t("account.password")}
            hint={
              provider && passwordInstead
                ? t("account.appPasswordNeeded", { provider })
                : usesJmap && isFastmail
                  ? t("account.fastmailTokenHint")
                  : t("account.appPasswordHint")
            }
            error={error}
          >
            {(id) => (
              <TextInput
                id={id}
                type="password"
                autoFocus
                autoComplete="current-password"
                value={password}
                onChange={(e) => {
                  setPassword(e.target.value);
                  setError(null);
                }}
              />
            )}
          </Field>
          {uumailPossible ? (
            <button
              type="button"
              onClick={() => {
                setUseUumailLogin(true);
                setError(null);
              }}
              className="self-start text-[12.5px] text-muted underline underline-offset-2 hover:text-ink"
            >
              {t("account.useUumailLogin")}
            </button>
          ) : (
            <button
              type="button"
              onClick={switchToMicrosoft}
              className="self-start text-[12.5px] text-muted underline underline-offset-2 hover:text-ink"
            >
              {t("account.useMicrosoft")}
            </button>
          )}
        </div>
      )}

      <div className="flex flex-col gap-2">
        <span className="text-[13px] font-semibold text-muted">{t("account.color")}</span>
        <div className="flex gap-2" role="radiogroup" aria-label={t("account.color")}>
          {ACCOUNT_COLORS.map((option) => (
            <button
              key={option}
              type="button"
              role="radio"
              aria-checked={color === option}
              aria-label={option}
              onClick={() => setColor(option)}
              className={clsx(
                "size-8 rounded-full ring-offset-2 ring-offset-surface transition-transform hover:scale-110",
                COLOR_CLASSES[option],
                color === option && "ring-2 ring-ink",
              )}
            />
          ))}
        </div>
      </div>

      {workspaces && (
        <div className="flex flex-col gap-2">
          <span className="text-[13px] font-semibold text-muted">{t("workspace.label")}</span>
          <WorkspacePicker label={t("workspace.label")} value={workspace} onChange={setWorkspace} />
        </div>
      )}

      {!provider && (
        <div className="flex flex-col gap-3">
          <button
            type="button"
            onClick={() => setShowServers(!showServers)}
            aria-expanded={showServers}
            className="flex items-center gap-1.5 self-start text-[13px] font-semibold text-muted hover:text-ink"
          >
            <Icon icon={ICONS.expand} className={clsx("transition-transform", !showServers && "-rotate-90")} />
            {t("account.editServers")}
          </button>
          {showServers && (
            <div className="flex animate-fade flex-col gap-3">
              <Field label={t("account.username")}>
                {(id) => (
                  <TextInput
                    id={id}
                    value={settings.username}
                    onChange={(e) => setSettings({ ...settings, username: e.target.value })}
                  />
                )}
              </Field>
              <Field label={t("account.jmapUrl")} hint={t("account.jmapUrlHint")}>
                {(id) => (
                  <TextInput
                    id={id}
                    type="url"
                    placeholder="https://mail.example.com/.well-known/jmap"
                    value={settings.jmap ?? ""}
                    onChange={(e) => {
                      const jmap = e.target.value.trim();
                      setSettings({ ...settings, jmap: jmap || undefined });
                      if (jmap && !settings.jmap) setProtocol("jmap");
                    }}
                  />
                )}
              </Field>
              {!usesJmap && (
                <>
                  <ServerFields
                    label={t("account.imap")}
                    value={settings.imap}
                    onChange={(imap) => setSettings({ ...settings, imap })}
                  />
                  <ServerFields
                    label={t("account.smtp")}
                    value={settings.smtp}
                    onChange={(smtp) => setSettings({ ...settings, smtp })}
                  />
                </>
              )}
            </div>
          )}
        </div>
      )}

      {(provider || uumailLogin) && error && (
        <p role="alert" className="text-[13px] text-danger-ink">
          {error}
        </p>
      )}

      {consentUrl && (
        <div className="flex flex-col gap-2 rounded-2xl bg-pink-tint/60 px-4 py-3 text-[13px] text-pink-ink">
          <p className="flex gap-2">
            <Icon icon={ICONS.warning} className="mt-0.5 shrink-0" />
            <span>
              <strong className="block">{t("account.adminConsentTitle")}</strong>
              {t("account.adminConsentBody")}
            </span>
          </p>
          <code className="rounded-xl bg-surface px-3 py-2 text-[12px] break-all select-all">{consentUrl}</code>
          <Button size="sm" variant="ghost" className="self-start" onClick={() => void copyConsentUrl()}>
            {copied ? t("account.consentLinkCopied") : t("account.consentLinkCopy")}
          </Button>
        </div>
      )}

      {cleartext && (
        <p role="alert" className="flex gap-2 rounded-2xl bg-danger-tint px-4 py-3 text-[13px] text-danger-ink">
          <Icon icon={ICONS.warning} className="mt-0.5 shrink-0" />
          <span>
            <strong className="block">{t("account.cleartextTitle")}</strong>
            {t("account.cleartextBody")}
          </span>
        </p>
      )}

      <div className="flex flex-col-reverse gap-3 pt-2 sm:flex-row sm:flex-wrap sm:items-center sm:justify-between">
        {footer ?? <span className="hidden sm:block" />}
        <Button
          type="submit"
          variant="primary"
          busy={busy === "connect"}
          disabled={
            uumailLogin
              ? appPassword.name.trim().length === 0
              : (provider ? passwordInstead : true) && password.length === 0
          }
          className="max-w-full"
        >
          {busy === "connect"
            ? uumailLogin
              ? t("account.uumailWaiting")
              : t("account.connecting")
            : settings.oauth === "microsoft" && !passwordInstead
              ? t("account.oauthMicrosoft")
              : settings.oauth === "google" && !passwordInstead
                ? t("account.oauthGoogle")
                : uumailLogin
                  ? t("account.uumailLogin")
                  : t("account.connect")}
        </Button>
      </div>
    </form>
  );
}
