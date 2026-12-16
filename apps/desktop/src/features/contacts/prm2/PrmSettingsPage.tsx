import { useQuery } from "@tanstack/react-query";
import {
  Button,
  CHANNEL_ICONS,
  Field,
  Icon,
  ICONS,
  type IconProps,
  PresetBar,
  Select,
  TextInput,
  Toggle,
} from "@uwusuite/design";
import clsx from "clsx";
import { useId, useState, type ReactNode } from "react";
import {
  currentPreset,
  optionValue,
  PHOTO_SOURCE_KINDS,
  PRM_ENABLED,
  PRM_START,
  presetWrites,
  type PhotoSourceKind,
  type PrmApi,
  type PrmOptionKey,
} from "@/backend/prmChannels";
import { mobile, nativeAndroid, nativeIos } from "@/backend/mobile";
import { useT } from "@/i18n";
import { useIsPhone } from "@/lib/device";
import { toast } from "@/state/toasts";
import { useContactsUi } from "../state";
import { useContacts } from "../useContactsData";
import { ContactPicker } from "./parts";
import {
  customChannels,
  prm2Keys,
  useChannels,
  usePrm2Api,
  usePrm2Run,
  usePrmValues,
  useSavePrmValues,
} from "./usePrm2";

/** The PRM switch, the start page, the preset bar and every option on its own (§11). */
export function PrmSettingsPage({ className, header }: { className?: string; header?: ReactNode }) {
  const { t } = useT();
  const phone = useIsPhone();
  const api = usePrm2Api();
  const accountId = api?.accountId ?? null;
  const { data: values = {} } = usePrmValues(accountId);
  const save = useSavePrmValues(accountId);
  const { data: channels = [] } = useChannels(api);
  const on = values[PRM_ENABLED] === true;
  const preset = currentPreset(values);
  const custom = customChannels(channels);

  // The call log is only read once Android said yes, asked the moment it is switched on (§7).
  const allow = async (key: PrmOptionKey) => {
    if (key !== "prm.callLog" || !nativeAndroid) return true;
    const allowed = await mobile.prm.callLogAllowed(true);
    if (allowed !== true)
      toast(t(allowed === null ? "prm2.native.callLogMissing" : "prm2.native.callLogDenied"), "error");
    return allowed === true;
  };
  const switchOption = async (key: PrmOptionKey, checked: boolean) => {
    if (checked && !(await allow(key))) return;
    await save({ [key]: checked });
  };
  const toggle = (key: PrmOptionKey, icon: IconProps["icon"]) => (
    <OptionRow icon={icon}>
      <Toggle
        checked={optionValue(values, key) === true}
        onChange={(checked) => void switchOption(key, checked)}
        label={t(`prm2.option.${key.slice(4)}`)}
        description={t(`prm2.option.${key.slice(4)}Hint`)}
      />
    </OptionRow>
  );
  const ai = (key: "prm.ai.notes" | "prm.ai.chats" | "prm.ai.mail", icon: IconProps["icon"]) => (
    <OptionRow icon={icon}>
      <AiSelect
        label={t(`prm2.option.${key.slice(7)}`)}
        value={String(optionValue(values, key))}
        onChange={(value) => void save({ [key]: value })}
      />
    </OptionRow>
  );

  return (
    <section
      className={clsx("flex min-h-0 flex-col overflow-y-auto overscroll-contain bg-surface", className)}
      aria-labelledby="uwu-prm-settings"
    >
      <div
        className={clsx(
          "mx-auto flex w-full max-w-[720px] flex-col gap-6",
          phone ? "px-4 pt-2 pb-28" : "px-8 pt-6 pb-8",
        )}
      >
        {header}
        <h1
          id="uwu-prm-settings"
          className={clsx("leading-tight font-extrabold", phone ? "text-display" : "text-title")}
        >
          {t("prm2.settings.title")}
        </h1>

        <Group>
          <OptionRow icon={ICONS.people}>
            <Toggle
              checked={on}
              disabled={!accountId}
              onChange={(checked) => void save({ [PRM_ENABLED]: checked })}
              label={t("prm2.settings.switch")}
              description={t("prm2.settings.switchHint")}
            />
          </OptionRow>
          {on && (
            <OptionRow icon={ICONS.start}>
              <StartSelect
                value={values[PRM_START] === "all" ? "all" : "today"}
                onChange={(start) => void save({ [PRM_START]: start })}
              />
            </OptionRow>
          )}
        </Group>

        {on && (
          <>
            <div className="flex flex-col gap-2">
              <h2 className="px-1 text-meta font-bold tracking-wide text-muted uppercase">
                {t("prm2.settings.preset")}
              </h2>
              <PresetBar
                value={preset}
                onChange={(next) => void save(presetWrites(next))}
                label={t("prm2.settings.presetLabel")}
                fill={phone}
                descriptions={{
                  off: t("prm2.preset.off"),
                  balanced: t("prm2.preset.balanced"),
                  on: t("prm2.preset.on"),
                  custom: t("prm2.preset.custom"),
                }}
              />
            </div>

            <Group title={t("prm2.settings.detect")}>
              {toggle("prm.afterMeeting", ICONS.calendar)}
              {toggle("prm.chatImport", ICONS.import)}
              {toggle("prm.callLog", ICONS.phone)}
              {toggle("prm.photos", ICONS.image)}
              <OptionRow icon={ICONS.link}>
                <button
                  type="button"
                  onClick={() => useContactsUi.setState({ page: "channels" })}
                  className="flex w-full items-center gap-3 text-left"
                >
                  <span className="flex min-w-0 flex-1 flex-col">
                    <span className="text-body font-semibold">{t("prm2.settings.channels")}</span>
                    <span className="truncate text-meta text-muted">
                      {custom.map((channel) => channel.name).join(", ") || t("prm2.settings.noChannels")}
                    </span>
                  </span>
                  <span className="text-body text-muted tabular-nums">{custom.length}</span>
                  <Icon icon={ICONS.next} className="text-muted" />
                </button>
              </OptionRow>
            </Group>

            <Group title={t("prm2.settings.ai")} hint={t("prm2.settings.aiHint")}>
              {ai("prm.ai.notes", ICONS.edit)}
              {ai("prm.ai.chats", CHANNEL_ICONS.message)}
              {ai("prm.ai.mail", ICONS.mail)}
            </Group>

            <Group title={t("prm2.settings.suggestions")}>
              {toggle("prm.payments", ICONS.receipt)}
              <OptionRow icon={ICONS.repeat}>
                <Toggle
                  checked={optionValue(values, "prm.rhythm") === "weekly"}
                  onChange={(checked) => void save({ "prm.rhythm": checked ? "weekly" : "off" })}
                  label={t("prm2.option.rhythm")}
                  description={t("prm2.option.rhythmHint")}
                />
              </OptionRow>
              {toggle("prm.cheatSheet", ICONS.note)}
            </Group>

            {nativeIos && <ShortcutsHelp />}
            {api && optionValue(values, "prm.photos") === true && <PhotoLibraries api={api} />}
            <p className="px-1 text-meta text-muted">{t("prm2.settings.bridgesNote")}</p>
          </>
        )}
      </div>
    </section>
  );
}

/** iOS: how the shortcuts, the widget and the control are set up; iOS has no way to do it for the person. */
function ShortcutsHelp() {
  const { t } = useT();
  const steps = ["automation", "widget", "control", "share"] as const;
  return (
    <Group title={t("prm2.native.shortcuts.title")} hint={t("prm2.native.shortcuts.hint")}>
      {steps.map((step) => (
        <li key={step} className="flex flex-col gap-1 px-4 py-3">
          <span className="text-body font-semibold">{t(`prm2.native.shortcuts.${step}`)}</span>
          <span className="text-meta text-muted">{t(`prm2.native.shortcuts.${step}Steps`)}</span>
        </li>
      ))}
    </Group>
  );
}

function Group({ title, hint, children }: { title?: string; hint?: string; children: ReactNode }) {
  return (
    <div className="flex flex-col gap-2">
      {title && <h2 className="px-1 text-meta font-bold tracking-wide text-muted uppercase">{title}</h2>}
      <ul className="flex flex-col divide-y divide-hairline rounded-[22px] border border-hairline bg-surface">
        {children}
      </ul>
      {hint && <p className="px-1 text-meta text-muted">{hint}</p>}
    </div>
  );
}

function OptionRow({ icon, children }: { icon: IconProps["icon"]; children: ReactNode }) {
  return (
    <li className="flex items-center gap-3 px-4 py-3">
      <span className="flex size-10 shrink-0 items-center justify-center rounded-xl bg-canvas text-muted" aria-hidden>
        <Icon icon={icon} />
      </span>
      <div className="min-w-0 flex-1">{children}</div>
    </li>
  );
}

function AiSelect({ label, value, onChange }: { label: string; value: string; onChange: (value: string) => void }) {
  const { t } = useT();
  const id = useId();
  return (
    <div className="flex items-center gap-3">
      <label htmlFor={id} className="min-w-0 flex-1 text-body font-semibold">
        {label}
      </label>
      <Select id={id} value={value} onChange={(event) => onChange(event.target.value)} className="h-10 w-auto">
        <option value="local">{t("prm2.ai.local")}</option>
        <option value="claude">{t("prm2.ai.claude")}</option>
        <option value="off">{t("prm2.ai.off")}</option>
      </Select>
    </div>
  );
}

function StartSelect({ value, onChange }: { value: "today" | "all"; onChange: (value: "today" | "all") => void }) {
  const { t } = useT();
  const id = useId();
  return (
    <div className="flex items-center gap-3">
      <label htmlFor={id} className="min-w-0 flex-1 text-body font-semibold">
        {t("prm2.settings.start")}
      </label>
      <Select
        id={id}
        value={value}
        onChange={(event) => onChange(event.target.value === "all" ? "all" : "today")}
        className="h-10 w-auto"
      >
        <option value="today">{t("prm2.nav.today")}</option>
        <option value="all">{t("contacts.all")}</option>
      </Select>
    </div>
  );
}

/** At most this many photo libraries per account (§13). */
const MAX_SOURCES = 3;

/** Photo libraries: only "photos with person X on day D" is used, never the pictures. */
function PhotoLibraries({ api }: { api: PrmApi }) {
  const { t } = useT();
  const run = usePrm2Run();
  const { data: contacts = [] } = useContacts();
  const library = useQuery({
    queryKey: prm2Keys.photos(api.accountId),
    queryFn: async () => ({ sources: await api.photoSources(), people: await api.photoPeople() }),
    retry: false,
  });
  const [adding, setAdding] = useState(false);
  const sources = library.data?.sources ?? [];
  const people = (library.data?.people ?? []).filter((person) => !person.contactId && !person.ignored);

  return (
    <div className="flex flex-col gap-2">
      <h2 className="px-1 text-meta font-bold tracking-wide text-muted uppercase">{t("prm2.photos.title")}</h2>
      <ul className="flex flex-col divide-y divide-hairline rounded-[22px] border border-hairline bg-surface">
        {library.isError && <li className="px-4 py-3 text-body text-muted">{t("prm2.photos.unavailable")}</li>}
        {sources.map((source) => (
          <li key={source.id} className="flex flex-wrap items-center gap-3 px-4 py-3">
            <span className="flex min-w-0 flex-1 flex-col">
              <span className="text-body font-semibold">{t(`prm2.photos.kind.${source.kind}`)}</span>
              <span className="truncate text-meta text-muted">
                {[source.baseUrl, source.status].filter(Boolean).join(" · ")}
              </span>
            </span>
            <Button
              size="sm"
              icon={ICONS.testConnection}
              onClick={() =>
                void run(async () => {
                  const problem = await api.testPhotoSource(source.id);
                  if (problem) throw new Error(problem);
                }, "prm2.photos.reachable")
              }
            >
              {t("prm2.photos.test")}
            </Button>
            <Button
              size="sm"
              variant="ghost"
              icon={ICONS.delete}
              onClick={() => void run(() => api.deletePhotoSource(source.id))}
            >
              {t("prm2.photos.remove")}
            </Button>
          </li>
        ))}
        {people.map((person) => (
          <li key={person.id} className="flex flex-wrap items-center gap-2 px-4 py-3">
            <span className="min-w-0 flex-1 text-body">{t("prm2.photos.whoIs", { name: person.name })}</span>
            {person.suggestedContactIds.map((id) => {
              const contact = contacts.find((c) => c.id === id);
              return (
                contact && (
                  <Button
                    key={id}
                    size="sm"
                    variant="primary"
                    onClick={() =>
                      void run(() => api.setPhotoPerson(person.id, { contactId: id }), "prm2.toast.assigned")
                    }
                  >
                    {contact.displayName}
                  </Button>
                )
              );
            })}
            <ContactPicker
              contacts={contacts}
              label={t("prm2.photos.pick", { name: person.name })}
              onPick={(contactId) =>
                void run(() => api.setPhotoPerson(person.id, { contactId }), "prm2.toast.assigned")
              }
            />
            <Button
              size="sm"
              variant="ghost"
              onClick={() => void run(() => api.setPhotoPerson(person.id, { ignored: true }))}
            >
              {t("prm2.assign.ignore")}
            </Button>
          </li>
        ))}
        <li className="px-4 py-3">
          {adding ? (
            <SourceForm
              onCancel={() => setAdding(false)}
              onSave={async (input) => {
                const ok = await run(async () => {
                  await api.addPhotoSource(input);
                  return true;
                }, "prm2.photos.added");
                if (ok) setAdding(false);
              }}
            />
          ) : (
            <Button size="sm" icon={ICONS.add} disabled={sources.length >= MAX_SOURCES} onClick={() => setAdding(true)}>
              {t("prm2.photos.add")}
            </Button>
          )}
        </li>
      </ul>
      <p className="px-1 text-meta text-muted">{t("prm2.photos.hint")}</p>
    </div>
  );
}

function SourceForm({
  onSave,
  onCancel,
}: {
  onSave: (input: {
    kind: PhotoSourceKind;
    name: string;
    baseUrl: string;
    secret: string;
    username?: string;
  }) => Promise<void>;
  onCancel: () => void;
}) {
  const { t } = useT();
  const [kind, setKind] = useState<PhotoSourceKind>("immich");
  const [baseUrl, setBaseUrl] = useState("");
  const [user, setUser] = useState("");
  const [secret, setSecret] = useState("");
  const [tried, setTried] = useState(false);
  const [busy, setBusy] = useState(false);
  const urlProblem = /^https?:\/\/[^\s]+$/i.test(baseUrl.trim()) ? undefined : t("prm2.photos.urlInvalid");
  const secretProblem = secret.trim() ? undefined : t("prm2.photos.secretMissing");
  return (
    <form
      className="flex flex-col gap-3"
      onSubmit={async (event) => {
        event.preventDefault();
        setTried(true);
        if (urlProblem || secretProblem) return;
        setBusy(true);
        await onSave({
          kind,
          // The library's kind names it; one of each is the usual case.
          name: t(`prm2.photos.kind.${kind}`),
          baseUrl: baseUrl.trim(),
          secret,
          ...(kind === "synology" ? { username: user.trim() } : {}),
        });
        setBusy(false);
      }}
    >
      <Field label={t("prm2.photos.kindLabel")}>
        {(id) => (
          <Select id={id} value={kind} onChange={(event) => setKind(event.target.value as PhotoSourceKind)}>
            {PHOTO_SOURCE_KINDS.map((value) => (
              <option key={value} value={value}>
                {t(`prm2.photos.kind.${value}`)}
              </option>
            ))}
          </Select>
        )}
      </Field>
      <Field label={t("prm2.photos.url")} error={tried ? urlProblem : undefined}>
        {(id) => (
          <TextInput
            id={id}
            value={baseUrl}
            inputMode="url"
            placeholder="https://photos.example.com"
            onChange={(event) => setBaseUrl(event.target.value)}
          />
        )}
      </Field>
      {kind === "synology" && (
        <Field label={t("prm2.photos.user")}>
          {(id) => (
            <TextInput id={id} value={user} autoComplete="off" onChange={(event) => setUser(event.target.value)} />
          )}
        </Field>
      )}
      <Field label={t(`prm2.photos.secret.${kind}`)} error={tried ? secretProblem : undefined}>
        {(id) => (
          <TextInput
            id={id}
            type="password"
            autoComplete="off"
            value={secret}
            onChange={(event) => setSecret(event.target.value)}
          />
        )}
      </Field>
      <div className="flex justify-end gap-2">
        <Button variant="ghost" onClick={onCancel}>
          {t("common.cancel")}
        </Button>
        <Button type="submit" variant="primary" busy={busy}>
          {t("prm2.photos.save")}
        </Button>
      </div>
    </form>
  );
}
