import { Button, Field, Hint, Segmented, TextArea, TextInput, Toggle } from "@uwusuite/design";
import { useEffect, useId, useState, type FormEvent } from "react";
import type { NewsCollection, NewsFeedChoice, NewsMatcher, NewsRules, NewsSource } from "@/backend/types";
import { Dialog } from "@/components/ui/Dialog";
import { useT } from "@/i18n";
import { formatFullDate } from "@/lib/format";
import { matchesRules } from "@/lib/newsRules";
import { toast } from "@/state/toasts";
import { NewsError, sourceName, splitWords } from "./news";
import { newsErrorText, suggestMailSources, useNewsActions, useNewsItems, useNewsUi } from "./useNews";

function Footer({
  onCancel,
  formId,
  busy,
  submit,
  disabled,
}: {
  onCancel: () => void;
  formId: string;
  busy: boolean;
  submit: string;
  disabled?: boolean;
}) {
  const { t } = useT();
  return (
    <>
      <Button variant="ghost" onClick={onCancel}>
        {t("common.cancel")}
      </Button>
      <Button variant="primary" type="submit" form={formId} busy={busy} disabled={disabled}>
        {submit}
      </Button>
    </>
  );
}

/** A web address, a page or a host; a page with several feeds asks which. */
export function AddSourceDialog({
  accountId,
  open,
  onClose,
}: {
  accountId: string | null;
  open: boolean;
  onClose: () => void;
}) {
  const { t } = useT();
  const actions = useNewsActions(accountId);
  const [url, setUrl] = useState("");
  const [folder, setFolder] = useState("");
  const [choices, setChoices] = useState<NewsFeedChoice[] | null>(null);
  const [chosen, setChosen] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const formId = useId();
  const close = () => {
    setUrl("");
    setFolder("");
    setChoices(null);
    setError(null);
    onClose();
  };
  const submit = async (event: FormEvent) => {
    event.preventDefault();
    const address = (choices ? chosen : url).trim();
    if (!address) {
      setError(t("news.source.urlMissing"));
      return;
    }
    setBusy(true);
    try {
      const id = await actions.addSource({ url: address, folder: folder.trim() || null });
      useNewsUi.getState().setView({ kind: "source", id });
      toast(t("news.source.added"), "success");
      close();
    } catch (failure) {
      if (failure instanceof NewsError && failure.type === "multipleFeeds") {
        const feeds = (failure.details.feeds ?? []) as NewsFeedChoice[];
        setChoices(feeds);
        setChosen(feeds[0]?.url ?? "");
        setError(null);
      } else setError(newsErrorText(failure));
    } finally {
      setBusy(false);
    }
  };
  return (
    <Dialog
      open={open}
      onClose={close}
      title={t("news.source.add")}
      width="sm"
      footer={<Footer onCancel={close} formId={formId} busy={busy} submit={t("news.source.subscribe")} />}
    >
      <form id={formId} className="flex flex-col gap-4 px-6 pt-1 pb-5" onSubmit={(e) => void submit(e)} noValidate>
        {choices ? (
          <fieldset className="flex flex-col gap-2">
            <legend className="mb-1 text-[13.5px] font-semibold">{t("news.source.pickFeed")}</legend>
            {choices.map((feed) => (
              <label key={feed.url} className="flex items-start gap-2 rounded-xl px-2 py-1.5 hover:bg-hairline">
                <input
                  type="radio"
                  name="feed"
                  className="mt-1 accent-[var(--uwu-accent)]"
                  checked={chosen === feed.url}
                  onChange={() => setChosen(feed.url)}
                />
                <span className="flex min-w-0 flex-col">
                  <span className="text-[14px] font-medium">{feed.title || feed.url}</span>
                  <span className="truncate text-[12px] text-muted">{feed.url}</span>
                </span>
              </label>
            ))}
          </fieldset>
        ) : (
          <Field label={t("news.source.url")} hint={t("news.source.urlHint")} error={error ?? undefined}>
            {(id, describedBy) => (
              <TextInput
                id={id}
                aria-describedby={describedBy}
                aria-invalid={!!error || undefined}
                type="url"
                inputMode="url"
                autoFocus
                autoComplete="off"
                spellCheck={false}
                placeholder="https://example.com/feed.xml"
                value={url}
                onChange={(e) => {
                  setUrl(e.target.value);
                  setError(null);
                }}
              />
            )}
          </Field>
        )}
        {choices && error && <Hint tone="danger">{error}</Hint>}
        <Field label={t("news.source.folder")} hint={t("news.source.folderHint")}>
          {(id, describedBy) => (
            <TextInput
              id={id}
              aria-describedby={describedBy}
              value={folder}
              maxLength={100}
              onChange={(e) => setFolder(e.target.value)}
            />
          )}
        </Field>
      </form>
    </Dialog>
  );
}

/** Name, folder, notifications, full text, how fetching goes, and unsubscribing. */
export function EditSourceDialog({
  accountId,
  source,
  onClose,
}: {
  accountId: string | null;
  source: NewsSource;
  onClose: () => void;
}) {
  const { t, i18n } = useT();
  const actions = useNewsActions(accountId);
  const [title, setTitle] = useState(source.title ?? "");
  const [folder, setFolder] = useState(source.folder ?? "");
  const [notify, setNotify] = useState(source.notify);
  const [fullText, setFullText] = useState(source.fullText);
  const [busy, setBusy] = useState(false);
  const [removing, setRemoving] = useState(false);
  const formId = useId();
  const submit = async (event: FormEvent) => {
    event.preventDefault();
    setBusy(true);
    const saved = await actions.updateSource(source.id, {
      title: title.trim() || null,
      folder: folder.trim() || null,
      notify,
      ...(source.kind === "feed" ? { fullText } : {}),
    });
    setBusy(false);
    if (saved) onClose();
  };
  const remove = async () => {
    setBusy(true);
    const removed = await actions.removeSource(source.id);
    setBusy(false);
    if (!removed) return;
    toast(t("news.source.removed", { name: sourceName(source) }), "success");
    onClose();
  };
  return (
    <Dialog
      open
      onClose={onClose}
      title={t("news.source.edit")}
      width="sm"
      footer={
        <>
          <Button variant="danger" className="mr-auto" onClick={() => setRemoving(true)}>
            {t("news.source.remove")}
          </Button>
          <Footer onCancel={onClose} formId={formId} busy={busy} submit={t("common.save")} />
        </>
      }
    >
      <form id={formId} className="flex flex-col gap-4 px-6 pt-1 pb-5" onSubmit={(e) => void submit(e)}>
        <p className="text-[13px] break-all text-muted">
          {source.kind === "mail" && source.matcher
            ? t(`news.matcher.${source.matcher.type}`, { value: source.matcher.value })
            : source.url}
        </p>
        <Field label={t("news.source.name")}>
          {(id) => (
            <TextInput
              id={id}
              value={title}
              maxLength={200}
              placeholder={source.feedTitle ?? ""}
              onChange={(e) => setTitle(e.target.value)}
            />
          )}
        </Field>
        <Field label={t("news.source.folder")}>
          {(id) => <TextInput id={id} value={folder} maxLength={100} onChange={(e) => setFolder(e.target.value)} />}
        </Field>
        <Toggle
          checked={notify}
          onChange={setNotify}
          label={t("news.source.notify")}
          description={t("news.source.notifyHint")}
        />
        {source.kind === "feed" && (
          <Toggle
            checked={fullText}
            onChange={setFullText}
            label={t("news.source.fullText")}
            description={t("news.source.fullTextHint")}
          />
        )}
        {source.kind === "feed" && (
          <div role="status" className="flex flex-col gap-1 text-[13px]">
            {source.lastError ? (
              <Hint tone="danger">{t("news.source.error", { error: source.lastError, count: source.failures })}</Hint>
            ) : null}
            <p className="text-muted">
              {source.lastFetchAt
                ? t("news.source.lastFetch", { when: formatFullDate(source.lastFetchAt, i18n.language) })
                : t("news.source.notFetched")}
            </p>
          </div>
        )}
      </form>
      <Dialog
        open={removing}
        onClose={() => setRemoving(false)}
        title={t("news.source.removeTitle", { name: sourceName(source) })}
        tone="warning"
        width="sm"
        footer={
          <>
            <Button variant="ghost" autoFocus onClick={() => setRemoving(false)}>
              {t("common.cancel")}
            </Button>
            <Button variant="danger" busy={busy} onClick={() => void remove()}>
              {t("news.source.remove")}
            </Button>
          </>
        }
      >
        <p className="px-6 pt-1 pb-5 text-[13.5px] text-muted">{t("news.source.removeBody")}</p>
      </Dialog>
    </Dialog>
  );
}

/** A collection: its name, sources and words, with the items it would show right now. */
export function CollectionDialog({
  accountId,
  collection,
  sources,
  onClose,
}: {
  accountId: string | null;
  collection: NewsCollection | null;
  sources: NewsSource[];
  onClose: () => void;
}) {
  const { t } = useT();
  const actions = useNewsActions(accountId);
  const { data: items = [] } = useNewsItems(accountId, { kind: "all" });
  const [name, setName] = useState(collection?.name ?? "");
  const [picked, setPicked] = useState<string[] | null>(collection?.sourceIds ?? null);
  const [any, setAny] = useState(collection?.rules.any.join(", ") ?? "");
  const [all, setAll] = useState(collection?.rules.all.join(", ") ?? "");
  const [exclude, setExclude] = useState(collection?.rules.exclude.join(", ") ?? "");
  const [searchIn, setSearchIn] = useState<NewsRules["searchIn"]>(collection?.rules.searchIn ?? "titleAndContent");
  const [notify, setNotify] = useState(collection?.notify ?? false);
  const [missing, setMissing] = useState(false);
  const [busy, setBusy] = useState(false);
  const formId = useId();
  const rules = { any: splitWords(any), all: splitWords(all), exclude: splitWords(exclude), searchIn };
  const hits = items.filter((item) => (!picked || picked.includes(item.sourceId)) && matchesRules(item, rules));
  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (!name.trim()) {
      setMissing(true);
      return;
    }
    setBusy(true);
    const id = await actions.saveCollection({
      id: collection?.id,
      name: name.trim(),
      sourceIds: picked,
      rules,
      notify,
    });
    setBusy(false);
    if (id) {
      useNewsUi.getState().setView({ kind: "collection", id });
      onClose();
    }
  };
  const words = (label: string, hint: string, value: string, set: (v: string) => void) => (
    <Field label={label} hint={hint}>
      {(id, describedBy) => (
        <TextArea id={id} aria-describedby={describedBy} rows={2} value={value} onChange={(e) => set(e.target.value)} />
      )}
    </Field>
  );
  return (
    <Dialog
      open
      onClose={onClose}
      title={t(collection ? "news.collection.edit" : "news.collection.add")}
      width="md"
      footer={<Footer onCancel={onClose} formId={formId} busy={busy} submit={t("common.save")} />}
    >
      <form id={formId} className="flex flex-col gap-4 px-6 pt-1 pb-5" onSubmit={(e) => void submit(e)} noValidate>
        <Field label={t("news.collection.name")} error={missing ? t("news.collection.nameMissing") : undefined}>
          {(id, describedBy) => (
            <TextInput
              id={id}
              aria-describedby={describedBy}
              aria-invalid={missing || undefined}
              autoFocus
              required
              maxLength={100}
              value={name}
              onChange={(e) => {
                setName(e.target.value);
                setMissing(false);
              }}
            />
          )}
        </Field>
        <fieldset className="flex flex-col gap-1">
          <legend className="mb-1 text-[13.5px] font-semibold">{t("news.collection.sources")}</legend>
          <Toggle
            checked={picked === null}
            onChange={(everything) => setPicked(everything ? null : [])}
            label={t("news.collection.allSources")}
          />
          {picked !== null && (
            <div className="flex max-h-40 flex-col overflow-y-auto">
              {sources.map((source) => (
                <label
                  key={source.id}
                  className="flex items-center gap-2 rounded-lg px-2 py-1 text-[13.5px] hover:bg-hairline"
                >
                  <input
                    type="checkbox"
                    className="accent-[var(--uwu-accent)]"
                    checked={picked.includes(source.id)}
                    onChange={(e) =>
                      setPicked(e.target.checked ? [...picked, source.id] : picked.filter((id) => id !== source.id))
                    }
                  />
                  {sourceName(source)}
                </label>
              ))}
            </div>
          )}
        </fieldset>
        {words(t("news.collection.any"), t("news.collection.wordsHint"), any, setAny)}
        {words(t("news.collection.all"), t("news.collection.wordsHint"), all, setAll)}
        {words(t("news.collection.exclude"), t("news.collection.wordsHint"), exclude, setExclude)}
        <Segmented
          label={t("news.collection.searchIn")}
          value={searchIn}
          onChange={setSearchIn}
          options={[
            { value: "title", label: t("news.collection.inTitle") },
            { value: "titleAndContent", label: t("news.collection.inContent") },
          ]}
        />
        <Toggle checked={notify} onChange={setNotify} label={t("news.collection.notify")} />
        <section aria-live="polite" className="flex flex-col gap-1 rounded-2xl bg-canvas p-3">
          <h3 className="text-[13px] font-semibold">{t("news.collection.preview", { count: hits.length })}</h3>
          <ul className="flex flex-col gap-0.5 text-[13px] text-muted">
            {hits.slice(0, 5).map((item) => (
              <li key={item.id} className="truncate">
                {item.title}
              </li>
            ))}
          </ul>
        </section>
      </form>
    </Dialog>
  );
}

/** From a mail: which of its sender, domain or list becomes a News source. */
export function MailSourceDialog({
  accountId,
  emailId,
  onClose,
}: {
  accountId: string;
  emailId: string;
  onClose: () => void;
}) {
  const { t } = useT();
  const actions = useNewsActions(accountId);
  const [matchers, setMatchers] = useState<(NewsMatcher & { sourceId: string | null })[] | null>(null);
  const [chosen, setChosen] = useState(0);
  const [title, setTitle] = useState("");
  const [busy, setBusy] = useState(false);
  const formId = useId();
  useEffect(() => {
    let live = true;
    suggestMailSources(accountId, emailId)
      .then((found) => {
        if (!live) return;
        setMatchers(found);
        setChosen(
          Math.max(
            0,
            found.findIndex((m) => !m.sourceId),
          ),
        );
      })
      .catch((error: unknown) => {
        if (!live) return;
        toast(newsErrorText(error), "error");
        onClose();
      });
    return () => {
      live = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [accountId, emailId]);
  const pick = matchers?.[chosen];
  const allExist = !!matchers && matchers.every((m) => m.sourceId);
  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (!pick || pick.sourceId) return;
    setBusy(true);
    const id = await actions.addMailSource({ type: pick.type, value: pick.value }, title.trim() || null);
    setBusy(false);
    if (id) {
      toast(t("news.source.mailAdded"), "success");
      onClose();
    }
  };
  return (
    <Dialog
      open
      onClose={onClose}
      title={t("news.fromMail.title")}
      width="sm"
      footer={
        <Footer
          onCancel={onClose}
          formId={formId}
          busy={busy}
          disabled={!pick || allExist}
          submit={t("news.source.subscribe")}
        />
      }
    >
      <form id={formId} className="flex flex-col gap-4 px-6 pt-1 pb-5" onSubmit={(e) => void submit(e)}>
        <p className="text-[13.5px] text-muted">{t(allExist ? "news.fromMail.allExist" : "news.fromMail.body")}</p>
        {matchers && (
          <fieldset className="flex flex-col gap-1">
            <legend className="sr-only">{t("news.fromMail.title")}</legend>
            {matchers.map((m, index) => (
              <label
                key={`${m.type}:${m.value}`}
                className="flex items-center gap-2 rounded-xl px-2 py-1.5 hover:bg-hairline"
              >
                <input
                  type="radio"
                  name="matcher"
                  className="accent-[var(--uwu-accent)]"
                  disabled={!!m.sourceId}
                  checked={chosen === index}
                  onChange={() => setChosen(index)}
                />
                <span className="text-[14px]">
                  {t(`news.matcher.${m.type}`, { value: m.value })}
                  {m.sourceId && <span className="text-muted"> · {t("news.fromMail.exists")}</span>}
                </span>
              </label>
            ))}
          </fieldset>
        )}
        <Field label={t("news.source.nameOptional")}>
          {(id) => <TextInput id={id} value={title} maxLength={200} onChange={(e) => setTitle(e.target.value)} />}
        </Field>
      </form>
    </Dialog>
  );
}
