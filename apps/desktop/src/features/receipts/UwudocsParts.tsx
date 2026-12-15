import {
  Button,
  Field,
  formatAmount,
  formatDay,
  Hint,
  Icon,
  ICONS,
  Select,
  Spinner,
  Tag,
  TextInput,
} from "@uwusuite/design";
import { useQuery } from "@tanstack/react-query";
import { useState, type FormEvent, type ReactNode } from "react";
import type { UwuDocsDocument, UwuDocsLibrary } from "@/backend/types";
import { backend } from "@/backend/backend";
import { Dialog } from "@/components/ui/Dialog";
import { useT } from "@/i18n";
import { openLinkNow } from "@/state/links";
import { AttachmentPreview } from "../attachments/previews";
import { docDate, docLink, docTitle, useUwudocsActions } from "../uwudocs/useUwudocs";

/** Name and password of the UwUDocs account; only the session the login gives is kept. */
export function UwudocsLogin({ library, onClose }: { library: UwuDocsLibrary; onClose: () => void }) {
  const { t } = useT();
  const { refresh } = useUwudocsActions();
  const [name, setName] = useState("");
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const formId = `uwudocs-login-${library.accountId}`;
  const submit = async (event: FormEvent) => {
    event.preventDefault();
    setBusy(true);
    setError(null);
    try {
      await backend().uwudocsLogin(library.accountId, name, password);
      await refresh();
      onClose();
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : String(reason));
      setBusy(false);
    }
  };
  return (
    <Dialog
      open
      onClose={onClose}
      title={t("uwudocs.docs.loginTitle")}
      width="sm"
      footer={
        <>
          <Button onClick={onClose}>{t("common.cancel")}</Button>
          <Button variant="primary" type="submit" form={formId} busy={busy}>
            {t("uwudocs.docs.login")}
          </Button>
        </>
      }
    >
      <form id={formId} className="flex flex-col gap-3 px-6 pt-1 pb-5" onSubmit={(event) => void submit(event)}>
        <p className="text-meta text-muted">{t("uwudocs.docs.loginHint", { url: library.url })}</p>
        <Field label={t("uwudocs.docs.name")}>
          {(id) => (
            <TextInput
              id={id}
              data-autofocus
              required
              autoComplete="username"
              autoCapitalize="none"
              spellCheck={false}
              value={name}
              onChange={(event) => setName(event.target.value)}
            />
          )}
        </Field>
        <Field label={t("uwudocs.docs.password")}>
          {(id) => (
            <TextInput
              id={id}
              type="password"
              required
              autoComplete="current-password"
              value={password}
              onChange={(event) => setPassword(event.target.value)}
            />
          )}
        </Field>
        {error && (
          <Hint tone="danger" role="alert">
            {error}
          </Hint>
        )}
      </form>
    </Dialog>
  );
}

/** A UwUDocs document in the right column: what was recognised, its area, the file and what to do with it. */
export function DocDetail({
  library,
  document,
  locale,
  aside,
}: {
  library: UwuDocsLibrary;
  document: UwuDocsDocument;
  locale: string;
  /** Above the title, e.g. the switch back to the receipt. */
  aside?: ReactNode;
}) {
  const { t } = useT();
  const actions = useUwudocsActions();
  const [asking, setAsking] = useState(false);
  const fields = document.fields;
  const areaValue = document.areaByHand ? (document.areas[0] ?? "none") : "auto";
  const rows: [string, ReactNode][] = [
    [t("receipts.desk.date"), formatDay(docDate(document), locale, { day: "numeric", month: "long", year: "numeric" })],
    ...(fields?.sender ? [[t("uwudocs.docs.sender"), fields.sender] as [string, ReactNode]] : []),
    ...(fields?.kind ? [[t("receipts.desk.kind"), kindName(t, fields.kind)] as [string, ReactNode]] : []),
    ...(typeof fields?.total_cents === "number"
      ? [[t("uwudocs.docs.total"), formatAmount(fields.total_cents, "EUR", locale)] as [string, ReactNode]]
      : []),
    ...(fields?.invoice_number ? [[t("uwudocs.docs.number"), fields.invoice_number] as [string, ReactNode]] : []),
  ];
  return (
    <article aria-labelledby={`doc-${document.id}`} className="flex flex-col gap-5">
      {aside}
      <div className="flex items-start gap-3">
        <span
          aria-hidden
          className="grid size-12 shrink-0 place-items-center rounded-full bg-accent-tint text-accent-ink"
        >
          <Icon icon={ICONS.document} />
        </span>
        <div className="min-w-0 flex-1">
          <h2 id={`doc-${document.id}`} className="truncate text-title font-extrabold">
            {docTitle(document)}
          </h2>
          <p className="truncate text-meta text-muted">{document.filename}</p>
        </div>
      </div>

      <dl className="grid grid-cols-[9rem_1fr] gap-x-4 gap-y-2 text-meta">
        {rows.map(([term, value]) => (
          <div key={term} className="contents">
            <dt className="text-muted">{term}</dt>
            <dd className="min-w-0 break-words">{value}</dd>
          </div>
        ))}
        <dt className="self-center text-muted">{t("uwudocs.docs.area")}</dt>
        <dd className="flex flex-wrap items-center gap-2">
          <Select
            aria-label={t("uwudocs.docs.area")}
            value={areaValue}
            className="w-auto min-w-44"
            onChange={(event) => {
              const value = event.target.value;
              void actions.setArea(
                library.accountId,
                document,
                value === "auto" ? null : value === "none" ? [] : [value],
              );
            }}
          >
            <option value="auto">
              {document.areaByHand
                ? t("uwudocs.docs.areaAuto")
                : t("uwudocs.docs.areaAutoNow", {
                    areas:
                      document.areas
                        .map((id) => library.areas.find((a) => a.id === id)?.name)
                        .filter(Boolean)
                        .join(", ") || t("uwudocs.docs.areaNone"),
                  })}
            </option>
            {library.areas.map((area) => (
              <option key={area.id} value={area.id}>
                {area.name}
              </option>
            ))}
            <option value="none">{t("uwudocs.docs.areaNone")}</option>
          </Select>
        </dd>
        {document.status !== "done" && (
          <>
            <dt className="text-muted">{t("uwudocs.docs.status")}</dt>
            <dd>
              <Tag tone={document.status === "unreadable" ? "warning" : "neutral"}>
                {t(document.status === "unreadable" ? "uwudocs.docs.unreadable" : "uwudocs.docs.pending")}
              </Tag>
            </dd>
          </>
        )}
      </dl>

      <section
        aria-label={document.filename}
        className="flex flex-col overflow-hidden rounded-card border border-hairline"
      >
        <p className="flex items-center gap-2 border-b border-hairline px-3 py-2 text-caption text-muted">
          <Icon icon={ICONS.file} size="sm" />
          <span className="min-w-0 flex-1 truncate">{document.filename}</span>
        </p>
        <DocFrame library={library} document={document} />
      </section>

      <div className="flex flex-wrap items-center justify-end gap-2">
        <Button
          size="sm"
          variant="ghost"
          icon={ICONS.delete}
          className="mr-auto text-danger"
          onClick={() => setAsking(true)}
        >
          {t("uwudocs.docs.delete")}
        </Button>
        <Button size="sm" icon={ICONS.download} onClick={() => void actions.save(library.accountId, document)}>
          {t("uwudocs.docs.download")}
        </Button>
        <Button size="sm" icon={ICONS.openExternal} onClick={() => void openLinkNow(docLink(library.url, document))}>
          {t("uwudocs.docs.open")}
        </Button>
      </div>

      {asking && (
        <Dialog
          open
          onClose={() => setAsking(false)}
          title={t("uwudocs.docs.deleteTitle")}
          width="sm"
          tone="warning"
          footer={
            <>
              <Button data-autofocus onClick={() => setAsking(false)}>
                {t("common.cancel")}
              </Button>
              <Button
                variant="danger"
                onClick={() => {
                  setAsking(false);
                  void actions.remove(library.accountId, document);
                }}
              >
                {t("uwudocs.docs.delete")}
              </Button>
            </>
          }
        >
          <p className="px-6 pt-1 pb-5 text-reading">{t("uwudocs.docs.deleteBody", { title: docTitle(document) })}</p>
        </Dialog>
      )}
    </article>
  );
}

/** The kinds UwUDocs knows by name; others show as they come. */
export function kindName(t: (key: string) => string, kind: string): string {
  const key = `uwudocs.kinds.${kind}`;
  const name = t(key);
  return name === key ? kind : name;
}

/** PDFs and pictures like attachments; anything else (a filed .eml) only to download. */
function DocFrame({ library, document }: { library: UwuDocsLibrary; document: UwuDocsDocument }) {
  const { t } = useT();
  const kind =
    document.contentType === "application/pdf" ? "pdf" : document.contentType.startsWith("image/") ? "image" : null;
  const { data, isError } = useQuery({
    queryKey: ["uwudocsDocument", library.accountId, document.id],
    queryFn: () => backend().uwudocsDocument(library.accountId, document),
    enabled: kind !== null,
    staleTime: Infinity,
  });
  if (!kind) return <p className="px-4 py-6 text-center text-meta text-muted">{t("uwudocs.docs.noPreview")}</p>;
  if (isError) return <p className="px-4 py-6 text-center text-meta text-muted">{t("receipts.loadFailed")}</p>;
  if (!data) return <Spinner className="mx-auto my-6" />;
  return (
    <div className="h-[32rem]">
      <AttachmentPreview kind={kind} file={data} />
    </div>
  );
}
