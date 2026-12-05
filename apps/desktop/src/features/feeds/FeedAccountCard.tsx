import { Button, Icon, ICONS } from "@uwusuite/design";
import { useState, type FormEvent } from "react";
import { useT } from "@/i18n";
import { formatLongDate } from "@/lib/format";
import { useFeedAccount, useFeedActions } from "./useFeeds";

/**
 * The Miniflux account, under Settings → Accounts, next to the mail accounts. One server only:
 * the token is kept in the keychain, feeds and read marks stay on the server.
 */
export function FeedAccountCard() {
  const { t, i18n } = useT();
  const { account, loading } = useFeedAccount();
  const { connect, forget, sync, refreshFeeds, rename } = useFeedActions();
  const [baseUrl, setBaseUrl] = useState("");
  const [token, setToken] = useState("");
  // The label this device shows for the server; the address stays as it is.
  const [nickname, setNickname] = useState("");

  const submit = (event: FormEvent) => {
    event.preventDefault();
    connect.mutate(
      { baseUrl: baseUrl.trim(), token: token.trim() },
      {
        onSuccess: () => {
          setBaseUrl("");
          setToken("");
        },
      },
    );
  };

  return (
    <section className="flex flex-col gap-3 rounded-2xl border border-hairline bg-surface p-4">
      <header className="flex items-start gap-2">
        <Icon icon={ICONS.feed} className="mt-0.5 shrink-0 text-pink" />
        <div className="min-w-0 flex-1">
          <h3 className="text-[14px] font-bold">{t("feeds.settingsTitle")}</h3>
          <p className="text-[12.5px] text-muted">{t("feeds.settingsDesc")}</p>
        </div>
      </header>

      {loading ? null : account ? (
        <div className="flex flex-col gap-2">
          <div className="flex flex-wrap items-end gap-2">
            <label className="flex min-w-[220px] flex-1 flex-col gap-1 text-[12.5px] font-semibold">
              {t("feeds.nickname")}
              <input
                value={nickname || account.name}
                onChange={(event) => setNickname(event.target.value)}
                className="h-9 rounded-control border border-line bg-surface px-3 text-[13.5px] font-normal focus:border-pink focus:shadow-focus focus:outline-none"
              />
            </label>
            <Button
              size="sm"
              variant="ghost"
              disabled={!(nickname || account.name).trim() || (nickname || account.name) === account.name}
              onClick={() => rename.mutate({ accountId: account.id, name: (nickname || account.name).trim() })}
            >
              {t("common.save")}
            </Button>
          </div>
          <p className="flex flex-wrap items-center gap-2 text-[13px]">
            <span className="text-muted">{account.baseUrl}</span>
            <span className="rounded-full bg-pink-tint px-2 py-0.5 text-[11.5px] font-semibold text-pink-ink">
              {t("feeds.connected")}
            </span>
            {account.lastSyncAt && (
              <span className="text-[12px] text-muted">
                {formatLongDate(new Date(account.lastSyncAt * 1000).toISOString(), i18n.language)}
              </span>
            )}
          </p>
          <div className="flex flex-wrap gap-2">
            <Button size="sm" variant="ghost" icon={ICONS.refresh} onClick={() => sync.mutate(account.id)}>
              {t("feeds.sync")}
            </Button>
            <Button size="sm" variant="ghost" icon={ICONS.download} onClick={() => refreshFeeds.mutate(account.id)}>
              {t("feeds.refreshing")}
            </Button>
            <Button
              size="sm"
              variant="ghost"
              icon={ICONS.delete}
              onClick={() => {
                if (window.confirm(t("feeds.forgetConfirm"))) forget.mutate(account.id);
              }}
            >
              {t("feeds.forget")}
            </Button>
          </div>
        </div>
      ) : (
        <form onSubmit={submit} className="flex flex-col gap-2">
          <label className="flex flex-col gap-1 text-[12.5px] font-semibold">
            {t("feeds.serverUrl")}
            <input
              value={baseUrl}
              onChange={(event) => setBaseUrl(event.target.value)}
              placeholder="https://reader.example.org"
              autoCapitalize="none"
              autoCorrect="off"
              spellCheck={false}
              className="h-9 rounded-control border border-line bg-surface px-3 text-[13.5px] font-normal focus:border-pink focus:shadow-focus focus:outline-none"
            />
          </label>
          <label className="flex flex-col gap-1 text-[12.5px] font-semibold">
            {t("feeds.token")}
            <input
              value={token}
              onChange={(event) => setToken(event.target.value)}
              type="password"
              autoComplete="off"
              spellCheck={false}
              className="h-9 rounded-control border border-line bg-surface px-3 text-[13.5px] font-normal focus:border-pink focus:shadow-focus focus:outline-none"
            />
            <span className="text-[11.5px] font-normal text-muted">{t("feeds.tokenHint")}</span>
          </label>
          <div>
            <Button
              type="submit"
              size="sm"
              variant="primary"
              disabled={!baseUrl.trim() || !token.trim() || connect.isPending}
              busy={connect.isPending}
            >
              {t("feeds.connectAction")}
            </Button>
          </div>
        </form>
      )}
    </section>
  );
}
