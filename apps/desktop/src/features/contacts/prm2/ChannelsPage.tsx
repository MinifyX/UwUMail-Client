import { Button, CHANNEL_ICON_KEYS, channelIcon, Field, Icon, ICONS, Tag, TextInput, Toggle } from "@uwusuite/design";
import { useQuery } from "@tanstack/react-query";
import clsx from "clsx";
import { useId, useState, type ReactNode } from "react";
import { backend } from "@/backend/backend";
import { validTemplate, type PrmApi, type PrmChannel, type PrmHandle } from "@/backend/prmChannels";
import type { ContactRecord } from "@/backend/types";
import { ArmedButton } from "@/components/ui/ArmedButton";
import { Dialog } from "@/components/ui/Dialog";
import { useT } from "@/i18n";
import { useIsPhone } from "@/lib/device";
import { startNewContact, useContactsUi } from "../state";
import { useContacts } from "../useContactsData";
import { ChannelGlyph, ContactPicker, shortTime } from "./parts";
import { SectionCard as Card } from "@/components/ui/SectionCard";
import { customChannels, prm2Keys, useChannels, useHandles, usePrm2Api, usePrm2Run, usePrmValues } from "./usePrm2";

/** Channel colours to pick from (or none: the accent). */
const COLORS = ["#16a34a", "#2563eb", "#7c3aed", "#db2777", "#ea580c", "#ca8a04", "#0891b2", "#64748b"];

/** At most this many own channels per account (§13). */
const MAX_CHANNELS = 20;

/** Kanäle: the channels the person made with their bridge, and "Wem gehört …?". */
export function ChannelsPage({ className, header }: { className?: string; header?: ReactNode }) {
  const { t } = useT();
  const phone = useIsPhone();
  const api = usePrm2Api();
  const { data: all = [], isPending } = useChannels(api);
  const channels = customChannels(all);
  const { data: handles = [] } = useHandles(api, {});
  const [editing, setEditing] = useState<PrmChannel | "new" | null>(null);
  const [token, setToken] = useState<{ channel: string; token: string } | null>(null);
  const [importing, setImporting] = useState<PrmChannel | null>(null);
  const shared = useContactsUi((s) => s.pendingImport);
  const dropShared = () => useContactsUi.setState({ pendingImport: null });

  return (
    <section
      // Phones: the Screen's background, so no seam under its head.
      className={clsx("flex min-h-0 flex-col overflow-y-auto overscroll-contain", !phone && "bg-surface", className)}
      aria-labelledby="uwu-prm-channels"
    >
      <div className={clsx("flex flex-col gap-5", phone ? "px-4 pt-2 pb-28" : "px-8 pt-6 pb-8")}>
        {header}
        <div className="flex flex-wrap items-end justify-between gap-3">
          <div className="min-w-0">
            <h1
              id="uwu-prm-channels"
              className={clsx("leading-tight font-extrabold", phone ? "sr-only" : "text-title")}
            >
              {t("prm2.channels.title")}
            </h1>
            <p className="text-body text-muted">{t("prm2.channels.lead")}</p>
          </div>
          <Button
            variant="primary"
            icon={ICONS.add}
            disabled={!api || channels.length >= MAX_CHANNELS}
            onClick={() => setEditing("new")}
          >
            {t("prm2.channels.new")}
          </Button>
        </div>

        {!isPending && channels.length === 0 ? (
          <p className="rounded-[22px] border border-dashed border-hairline p-6 text-center text-body text-muted">
            {t("prm2.channels.empty")}
          </p>
        ) : (
          <ul className="grid gap-3 sm:grid-cols-2 2xl:grid-cols-3" aria-label={t("prm2.channels.title")}>
            {channels.map((channel) => (
              <ChannelCard
                key={channel.id}
                channel={channel}
                handles={handles.filter((handle) => handle.channelId === channel.id)}
                onEdit={() => setEditing(channel)}
                onImport={() => setImporting(channel)}
                onToken={async () => {
                  const fresh = await api!.rotateToken(channel.id).catch(() => null);
                  if (fresh) setToken({ channel: channel.name, token: fresh });
                }}
              />
            ))}
          </ul>
        )}

        {api && <AssignCard api={api} channels={all} />}
      </div>

      <Dialog open={editing !== null} onClose={() => setEditing(null)} width="md">
        {editing !== null && api && (
          <ChannelForm
            api={api}
            channel={editing === "new" ? null : editing}
            onDone={(created) => {
              setEditing(null);
              if (created?.bridgeToken) setToken({ channel: created.name, token: created.bridgeToken });
            }}
          />
        )}
      </Dialog>
      <TokenDialog token={token} onClose={() => setToken(null)} />
      {api && (
        <ImportDialog
          api={api}
          channel={importing}
          shared={shared}
          onClose={() => {
            setImporting(null);
            dropShared();
          }}
        />
      )}
      <Dialog
        open={shared !== null && importing === null}
        onClose={dropShared}
        width="sm"
        title={t("prm2.native.importTitle")}
      >
        <div className="flex flex-col gap-3">
          <p className="truncate text-body font-semibold">{shared?.filename}</p>
          {channels.length === 0 ? (
            <p className="text-body text-muted">{t("prm2.native.importNoChannel")}</p>
          ) : (
            <>
              <p className="text-body text-muted">{t("prm2.native.importPick")}</p>
              <div className="flex flex-wrap gap-2">
                {channels.map((channel) => (
                  <Button key={channel.id} onClick={() => setImporting(channel)}>
                    {channel.name}
                  </Button>
                ))}
              </div>
            </>
          )}
          <div className="flex justify-end">
            <Button variant="ghost" onClick={dropShared}>
              {t("common.cancel")}
            </Button>
          </div>
        </div>
      </Dialog>
    </section>
  );
}

function ChannelCard({
  channel,
  handles,
  onEdit,
  onImport,
  onToken,
}: {
  channel: PrmChannel;
  handles: PrmHandle[];
  onEdit: () => void;
  onImport: () => void;
  onToken: () => void;
}) {
  const { t, i18n } = useT();
  const { data: values = {} } = usePrmValues(usePrm2Api()?.accountId ?? null);
  const people = new Set(handles.filter((h) => h.contactId).map((h) => h.contactId)).size;
  const open = handles.filter((h) => !h.contactId && !h.ignored).length;
  const state = channel.bridge.state;
  const status =
    state === "ok"
      ? { tone: "success" as const, text: t("prm2.channels.connected") }
      : state === "needsLogin"
        ? { tone: "warning" as const, text: t("prm2.channels.needsLogin") }
        : state === "error"
          ? { tone: "danger" as const, text: t("prm2.channels.failed") }
          : { tone: "neutral" as const, text: t("prm2.channels.noBridge") };
  const importOn = values["prm.chatImport"] !== false;
  return (
    <li className="flex flex-col gap-3 rounded-[22px] border border-hairline bg-surface p-4">
      <div className="flex items-start gap-3">
        <ChannelGlyph channel={channel} />
        <div className="flex min-w-0 flex-1 flex-col">
          <h2 className="truncate text-body font-bold">{channel.name}</h2>
          <p className="text-meta break-words text-muted">
            {[
              channel.bridge.name,
              channel.bridge.seenAt && shortTime(channel.bridge.seenAt, i18n.language),
              channel.bridge.detail,
            ]
              .filter(Boolean)
              .join(" · ") || t("prm2.channels.noBridgeYet")}
          </p>
        </div>
        <Tag tone={status.tone}>{status.text}</Tag>
      </div>
      <dl className="flex gap-6">
        <div>
          <dt className="text-meta text-muted">{t("prm2.channels.people")}</dt>
          <dd className="text-heading font-extrabold tabular-nums">{people}</dd>
        </div>
        <div>
          <dt className="text-meta text-muted">{t("prm2.channels.toAssign")}</dt>
          <dd className="text-heading font-extrabold tabular-nums">{open}</dd>
        </div>
      </dl>
      <div className="flex flex-wrap gap-1.5">
        <Button size="sm" icon={ICONS.passkey} onClick={onToken}>
          {t("prm2.channels.token")}
        </Button>
        {importOn && (
          <Button size="sm" icon={ICONS.import} onClick={onImport}>
            {t("prm2.import.button")}
          </Button>
        )}
        <Button size="sm" icon={ICONS.options} onClick={onEdit}>
          {t("prm2.channels.settings")}
        </Button>
      </div>
    </li>
  );
}

/** Create or change a channel: name, symbol, colour, link; for an existing one also "store text" and delete. */
function ChannelForm({
  api,
  channel,
  onDone,
}: {
  api: PrmApi;
  channel: PrmChannel | null;
  onDone: (created?: { name: string; bridgeToken: string | null }) => void;
}) {
  const { t } = useT();
  const run = usePrm2Run();
  const iconLabel = useId();
  const [name, setName] = useState(channel?.name ?? "");
  const [icon, setIcon] = useState(channel?.icon ?? "message");
  const [color, setColor] = useState<string | null>(channel?.color ?? COLORS[0]!);
  const [template, setTemplate] = useState(channel?.linkTemplate ?? "");
  const [storeText, setStoreText] = useState(channel?.storeText ?? true);
  const [tried, setTried] = useState(false);
  const [busy, setBusy] = useState(false);
  const nameProblem = !name.trim() ? t("prm2.channels.nameMissing") : undefined;
  const templateProblem = validTemplate(template) ? undefined : t("prm2.channels.templateInvalid");

  return (
    <form
      className="flex flex-col gap-4 px-6 pt-5 pb-6"
      onSubmit={async (event) => {
        event.preventDefault();
        setTried(true);
        if (nameProblem || templateProblem) return;
        setBusy(true);
        const input = { name: name.trim(), icon, color, linkTemplate: template.trim() || null };
        if (channel) {
          const ok = await run(async () => {
            await api.updateChannel(channel.id, { ...input, storeText });
            return true;
          }, "prm.toast.saved");
          setBusy(false);
          if (ok) onDone();
        } else {
          const created = await run(() => api.createChannel(input), "prm2.toast.channelCreated");
          setBusy(false);
          if (created) onDone({ name: input.name, bridgeToken: created.bridgeToken });
        }
      }}
    >
      <h2 className="text-lg font-bold">{channel ? t("prm2.channels.edit") : t("prm2.channels.new")}</h2>
      <Field label={t("prm2.channels.name")} error={tried ? nameProblem : undefined} hint={t("prm2.channels.nameHint")}>
        {(id) => (
          <TextInput id={id} autoFocus value={name} maxLength={80} onChange={(event) => setName(event.target.value)} />
        )}
      </Field>
      <fieldset className="flex flex-col gap-1.5">
        <legend id={iconLabel} className="mb-1.5 text-meta font-semibold">
          {t("prm2.channels.icon")}
        </legend>
        <div role="radiogroup" aria-labelledby={iconLabel} className="flex flex-wrap gap-1.5">
          {CHANNEL_ICON_KEYS.map((key) => (
            <button
              key={key}
              type="button"
              role="radio"
              aria-checked={icon === key}
              aria-label={t(`prm2.icon.${key}`)}
              onClick={() => setIcon(key)}
              className={clsx(
                "flex size-11 items-center justify-center rounded-xl border",
                icon === key ? "border-accent bg-accent-tint text-accent-ink" : "border-hairline hover:bg-canvas",
              )}
            >
              <Icon icon={channelIcon(key)} />
            </button>
          ))}
        </div>
      </fieldset>
      <fieldset className="flex flex-col gap-1.5">
        <legend className="mb-1.5 text-meta font-semibold">{t("prm2.channels.color")}</legend>
        <div className="flex flex-wrap gap-2">
          {COLORS.map((value) => (
            <button
              key={value}
              type="button"
              aria-pressed={color === value}
              aria-label={value}
              onClick={() => setColor(value)}
              className={clsx("size-9 rounded-full border-2", color === value ? "border-ink" : "border-transparent")}
              style={{ backgroundColor: value }}
            />
          ))}
        </div>
      </fieldset>
      <Field
        label={t("prm2.channels.template")}
        hint={t("prm2.channels.templateHint")}
        error={tried ? templateProblem : undefined}
      >
        {(id) => (
          <TextInput
            id={id}
            value={template}
            maxLength={500}
            inputMode="url"
            placeholder="https://example.com/chat/{handle}"
            onChange={(event) => setTemplate(event.target.value)}
          />
        )}
      </Field>
      {channel && (
        <Toggle
          checked={storeText}
          onChange={setStoreText}
          label={t("prm2.channels.storeText")}
          description={t("prm2.channels.storeTextHint")}
        />
      )}
      <div className="flex flex-wrap justify-between gap-2">
        {channel ? (
          <ArmedButton
            variant="danger"
            onClick={async () => {
              const ok = await run(async () => {
                await api.deleteChannel(channel.id);
                return true;
              }, "prm2.toast.channelDeleted");
              if (ok) onDone();
            }}
          >
            {t("prm2.channels.delete")}
          </ArmedButton>
        ) : (
          <span />
        )}
        <div className="flex gap-2">
          <Button variant="ghost" onClick={() => onDone()}>
            {t("common.cancel")}
          </Button>
          <Button type="submit" variant="primary" busy={busy}>
            {channel ? t("common.save") : t("contacts.create")}
          </Button>
        </div>
      </div>
      {channel && <p className="text-meta text-muted">{t("prm2.channels.deleteHint")}</p>}
    </form>
  );
}

/** The bridge token, shown once: the bridge's container needs it, the server keeps only a hash. */
function TokenDialog({ token, onClose }: { token: { channel: string; token: string } | null; onClose: () => void }) {
  const { t } = useT();
  const [copied, setCopied] = useState(false);
  return (
    <Dialog
      open={token !== null}
      onClose={onClose}
      width="sm"
      title={t("prm2.token.title", { channel: token?.channel })}
    >
      {token && (
        <div className="flex flex-col gap-3">
          <p className="text-body text-muted">{t("prm2.token.body")}</p>
          <code className="selectable rounded-xl bg-canvas p-3 font-mono text-meta break-all">{token.token}</code>
          <div className="flex justify-end gap-2">
            <Button
              icon={ICONS.copy}
              onClick={() =>
                void navigator.clipboard.writeText(token.token).then(
                  () => setCopied(true),
                  () => setCopied(false),
                )
              }
            >
              {copied ? t("prm2.token.copied") : t("prm2.token.copy")}
            </Button>
            <Button variant="primary" onClick={onClose}>
              {t("common.done")}
            </Button>
          </div>
          <p className="text-meta text-muted">{t("prm2.token.warning")}</p>
        </div>
      )}
    </Dialog>
  );
}

/** A chat export (text or zip) into a channel; the server reads it and asks which name is yours. */
function ImportDialog({
  api,
  channel,
  shared,
  onClose,
}: {
  api: PrmApi;
  channel: PrmChannel | null;
  /** A file from the share sheet, uploaded on start instead of picked here. */
  shared?: { filename: string; data: string } | null;
  onClose: () => void;
}) {
  const { t } = useT();
  const run = usePrm2Run();
  const fileId = useId();
  const [blobId, setBlobId] = useState<string | null>(null);
  const [names, setNames] = useState<string[] | null>(null);
  const [busy, setBusy] = useState(false);
  const close = () => {
    setBlobId(null);
    setNames(null);
    onClose();
  };
  const finish = async (ownName?: string) => {
    if (!channel) return;
    let id = blobId;
    if (!id && shared) {
      setBusy(true);
      id = (await run(() => backend().prmUpload(api.accountId, shared.data, mimeOf(shared.filename)))) ?? null;
      setBusy(false);
      setBlobId(id);
    }
    if (!id) return;
    setBusy(true);
    const result = await run(() => api.importChat(id, channel.id, ownName));
    setBusy(false);
    if (!result) return;
    if (result.imported) {
      close();
      return;
    }
    setNames(result.names);
  };
  return (
    <Dialog
      open={channel !== null}
      onClose={close}
      width="sm"
      title={t("prm2.import.title", { channel: channel?.name })}
    >
      <div className="flex flex-col gap-3">
        <p className="text-body text-muted">{t("prm2.import.body")}</p>
        {names === null && shared ? (
          <>
            <p className="truncate text-body font-semibold">{shared.filename}</p>
            <div className="flex justify-end gap-2">
              <Button variant="ghost" onClick={close}>
                {t("common.cancel")}
              </Button>
              <Button variant="primary" busy={busy} onClick={() => void finish()}>
                {t("prm2.import.start")}
              </Button>
            </div>
          </>
        ) : names === null ? (
          <>
            <label htmlFor={fileId} className="text-meta font-semibold">
              {t("prm2.import.file")}
            </label>
            <input
              id={fileId}
              type="file"
              accept=".txt,.zip,text/plain,application/zip"
              disabled={busy}
              onChange={async (event) => {
                const file = event.target.files?.[0];
                if (!file) return;
                if (file.size > 50 * 1024 * 1024) {
                  await run(() => Promise.reject(new Error(t("prm2.import.tooBig"))));
                  return;
                }
                setBusy(true);
                const id = await run(async () =>
                  backend().prmUpload(api.accountId, await toBase64(file), mimeOf(file.name)),
                );
                setBusy(false);
                if (id) setBlobId(id);
              }}
              className="text-meta"
            />
            <div className="flex justify-end gap-2">
              <Button variant="ghost" onClick={close}>
                {t("common.cancel")}
              </Button>
              <Button variant="primary" busy={busy} disabled={!blobId} onClick={() => void finish()}>
                {t("prm2.import.start")}
              </Button>
            </div>
          </>
        ) : (
          <>
            <p className="text-body font-semibold">{t("prm2.import.whoAreYou")}</p>
            <div className="flex flex-wrap gap-2">
              {names.map((name) => (
                <Button key={name} busy={busy} onClick={() => void finish(name)}>
                  {name}
                </Button>
              ))}
            </div>
          </>
        )}
      </div>
    </Dialog>
  );
}

const mimeOf = (name: string) => (name.toLowerCase().endsWith(".zip") ? "application/zip" : "text/plain");

async function toBase64(file: Blob): Promise<string> {
  const url = await new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result));
    reader.onerror = () => reject(reader.error ?? new Error("read"));
    reader.readAsDataURL(file);
  });
  return url.slice(url.indexOf(",") + 1);
}

/** "Wem gehört …?": unassigned handles with the server's guesses, a new contact, or ignore. */
export function AssignCard({ api, channels }: { api: PrmApi; channels: PrmChannel[] }) {
  const { t } = useT();
  const { data: handles = [] } = useHandles(api, { unassigned: true });
  const { data: contacts = [] } = useContacts();
  return (
    <Card
      icon={ICONS.link}
      title={t("prm2.assign.title")}
      action={
        handles.length > 0 && (
          <span className="text-meta font-bold text-accent-ink">
            {t("prm2.assign.count", { count: handles.length })}
          </span>
        )
      }
    >
      {handles.length === 0 ? (
        <p className="py-2 text-body text-muted">{t("prm2.assign.none")}</p>
      ) : (
        <ul className="flex flex-col divide-y divide-hairline">
          {handles.map((handle) => (
            <AssignRow
              key={handle.id}
              api={api}
              handle={handle}
              channel={channels.find((channel) => channel.id === handle.channelId)}
              contacts={contacts}
            />
          ))}
        </ul>
      )}
    </Card>
  );
}

function AssignRow({
  api,
  handle,
  channel,
  contacts,
}: {
  api: PrmApi;
  handle: PrmHandle;
  channel: PrmChannel | undefined;
  contacts: ContactRecord[];
}) {
  const { t, i18n } = useT();
  const run = usePrm2Run();
  // The handle's last words help to tell who it is (2 lines, §6.1).
  const { data: last } = useQuery({
    queryKey: prm2Keys.messages(api.accountId, `handle:${handle.id}`),
    queryFn: async () =>
      (await api.messages({ channelId: handle.channelId }, 50)).find((m) => m.handleId === handle.id)?.text ?? null,
  });
  const assign = (contactId: string) => run(() => api.setHandle(handle.id, { contactId }), "prm2.toast.assigned");
  const suggested = handle.suggestedContactIds
    .map((id) => contacts.find((contact) => contact.id === id))
    .filter((contact): contact is ContactRecord => contact !== undefined);
  const why = (contact: ContactRecord) => {
    const digits = (value: string) => value.replace(/[^\d+]/g, "");
    if (handle.phone && contact.phones.some((p) => digits(p.number) === digits(handle.phone!)))
      return t("prm2.assign.samePhone");
    return t("prm2.assign.similarName");
  };
  return (
    <li className="flex items-start gap-3 py-3">
      <span className="flex size-10 shrink-0 items-center justify-center rounded-xl bg-canvas text-muted" aria-hidden>
        <Icon icon={ICONS.help} />
      </span>
      <div className="flex min-w-0 flex-1 flex-col gap-2">
        <div>
          <p className="text-body break-words">
            <span className="font-bold">{handle.value}</span>
            {handle.displayName && <span className="text-muted"> „{handle.displayName}“</span>}
          </p>
          <p className="text-meta break-words text-muted">
            {[channel?.name, last && `„${last.slice(0, 120)}“`, shortTime(handle.lastSeen, i18n.language)]
              .filter(Boolean)
              .join(" · ")}
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-1.5">
          {suggested.map((contact, index) => (
            <Button
              key={contact.id}
              size="sm"
              variant={index === 0 ? "primary" : "secondary"}
              onClick={() => void assign(contact.id)}
            >
              {contact.displayName}
              <span className="font-normal opacity-80">· {why(contact)}</span>
            </Button>
          ))}
          <ContactPicker
            contacts={contacts}
            label={t("prm2.assign.pick", { handle: handle.value })}
            onPick={(contactId) => void assign(contactId)}
          />
          <Button
            size="sm"
            variant="ghost"
            icon={ICONS.addContact}
            onClick={() =>
              startNewContact({
                given: handle.displayName ?? "",
                phones: handle.phone ? [handle.phone] : [],
              })
            }
          >
            {t("contacts.newContact")}
          </Button>
          <Button size="sm" variant="ghost" onClick={() => void run(() => api.setHandle(handle.id, { ignored: true }))}>
            {t("prm2.assign.ignore")}
          </Button>
        </div>
      </div>
    </li>
  );
}
