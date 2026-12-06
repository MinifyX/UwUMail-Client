import { Button, Dialog, Field, ICONS, Select, TextArea, TextInput, Toggle } from "@uwusuite/design";
import { useState, type ReactNode } from "react";
import { LIFE_CATEGORIES, PET_SPECIES, RELATIONS } from "@/backend/types";
import { useT } from "@/i18n";
import { todayKey } from "@/lib/calendarDates";
import { formFrom, inputFrom, LIMITS, type EntryErrors, type EntryField, type EntryForm } from "./entryForm";
import { openEntry, useContactsUi, type EntrySheetRequest } from "./state";
import { useContacts } from "./useContactsData";
import { usePrmActions } from "./usePrmData";

/** shortcut: EUR for everyone; a per-account currency setting when people ask for one. */
const DEFAULT_CURRENCY = "EUR";

/** The sheet for one entry of any kind; mounted once next to the contact editor. */
export function EntrySheet() {
  const request = useContactsUi((s) => s.entrySheet);
  const key = request ? (request.entry?.id ?? `new:${request.kind}:${request.contactId}`) : "closed";
  if (!request) return null;
  return <Sheet key={key} request={request} />;
}

function Sheet({ request }: { request: EntrySheetRequest }) {
  const { t } = useT();
  const { kind, entry, contactId } = request;
  const [form, setFormState] = useState<EntryForm>(() => formFrom(kind, entry, todayKey(), DEFAULT_CURRENCY));
  const [errors, setErrors] = useState<EntryErrors>({});
  const [busy, setBusy] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const { saveEntry, removeEntry } = usePrmActions();
  const { data: contacts = [] } = useContacts();
  const close = () => openEntry(null);
  const set = (patch: Partial<EntryForm>) => setFormState((old) => ({ ...old, ...patch }));
  const error = (field: EntryField) => (errors[field] ? t(errors[field]) : undefined);
  // A paired relationship keeps its people; the server mirrors only the relation.
  const paired = entry?.kind === "relationship" && !!entry.pairId;

  const save = async () => {
    const result = inputFrom(kind, form, entry?.contactIds ?? [contactId]);
    if (result.errors) return setErrors(result.errors);
    setBusy(true);
    const saved = await saveEntry(entry ?? null, result.input);
    setBusy(false);
    if (saved) close();
  };
  const remove = async () => {
    if (!entry) return;
    setBusy(true);
    const removed = await removeEntry(entry);
    setBusy(false);
    if (removed) close();
  };

  const text = (
    field: "title" | "name" | "label" | "occasion" | "url",
    label: string,
    extra?: { type?: string; max?: number },
  ) => (
    <Field label={label} error={error(field)}>
      {(id, describedBy) => (
        <TextInput
          id={id}
          type={extra?.type}
          aria-describedby={describedBy}
          aria-invalid={!!errors[field]}
          value={form[field]}
          maxLength={extra?.max ?? LIMITS.text}
          autoComplete="off"
          onChange={(event) => set({ [field]: event.target.value })}
        />
      )}
    </Field>
  );
  const choose = (
    field: "relation" | "species" | "category" | "direction" | "related",
    label: string,
    options: [string, string][],
    disabled = false,
  ) => (
    <Field label={label}>
      {(id) => (
        <Select
          id={id}
          value={form[field]}
          disabled={disabled}
          onChange={(event) => set({ [field]: event.target.value })}
        >
          {options.map(([value, name]) => (
            <option key={value} value={value}>
              {name}
            </option>
          ))}
        </Select>
      )}
    </Field>
  );
  const date = (label = t("prm.field.date")) => (
    <Field label={label} error={error("date")}>
      {(id, describedBy) => (
        <TextInput
          id={id}
          type="date"
          aria-describedby={describedBy}
          aria-invalid={!!errors.date}
          value={form.date}
          onChange={(event) => set({ date: event.target.value })}
        />
      )}
    </Field>
  );
  const time = (
    <Field label={t("prm.field.time")}>
      {(id) => (
        <TextInput id={id} type="time" value={form.time} onChange={(event) => set({ time: event.target.value })} />
      )}
    </Field>
  );
  const money = (
    <div className="grid grid-cols-[minmax(0,1fr)_6rem] gap-3">
      <Field label={t("prm.field.amount")} error={error("amount")}>
        {(id, describedBy) => (
          <TextInput
            id={id}
            inputMode="decimal"
            aria-describedby={describedBy}
            aria-invalid={!!errors.amount}
            value={form.amount}
            maxLength={20}
            onChange={(event) => set({ amount: event.target.value })}
          />
        )}
      </Field>
      <Field label={t("prm.field.currency")} error={error("currency")}>
        {(id, describedBy) => (
          <TextInput
            id={id}
            aria-describedby={describedBy}
            aria-invalid={!!errors.currency}
            value={form.currency}
            maxLength={3}
            autoComplete="off"
            className="uppercase"
            onChange={(event) => set({ currency: event.target.value })}
          />
        )}
      </Field>
    </div>
  );

  const fields: ReactNode = (() => {
    switch (kind) {
      case "note":
        return (
          <>
            {text("title", t("prm.field.titleOptional"), { max: LIMITS.title })}
            <TextField
              form={form}
              set={set}
              error={error("text")}
              label={t("prm.field.note")}
              max={LIMITS.note}
              rows={6}
            />
            <Toggle label={t("prm.field.pinned")} checked={form.pinned} onChange={(pinned) => set({ pinned })} />
          </>
        );
      case "relationship": {
        const others = contacts.filter((other) => other.id !== contactId && !other.isGroup);
        return (
          <>
            {choose(
              "relation",
              t("prm.field.relation"),
              RELATIONS.map((relation) => [relation, t(`prm.relation.${relation}`)]),
            )}
            {form.relation === "other" && text("label", t("prm.field.label"), { max: LIMITS.label })}
            {choose(
              "related",
              t("prm.field.person"),
              [
                ["", t("prm.field.nameOnly")],
                ...others.map((other): [string, string] => [other.id, other.displayName || t("contacts.nameless")]),
              ],
              paired,
            )}
            {form.related === "" && !paired && text("name", t("prm.field.name"))}
            {paired && <p className="text-meta text-muted">{t("prm.pairedHint")}</p>}
          </>
        );
      }
      case "pet":
        return (
          <>
            {text("name", t("prm.field.name"))}
            {choose(
              "species",
              t("prm.field.species"),
              PET_SPECIES.map((species) => [species, t(`prm.species.${species}`)]),
            )}
            {date(t("prm.field.birthday"))}
          </>
        );
      case "lifeEvent":
        return (
          <>
            {text("title", t("prm.field.title"), { max: LIMITS.title })}
            {choose(
              "category",
              t("prm.field.category"),
              LIFE_CATEGORIES.map((category) => [category, t(`prm.category.${category}`)]),
            )}
            {date()}
            <TextField form={form} set={set} error={error("text")} label={t("prm.field.text")} max={LIMITS.text} />
          </>
        );
      case "activity":
        return (
          <>
            {text("title", t("prm.field.title"), { max: LIMITS.title })}
            <div className="grid gap-3 sm:grid-cols-3">
              {date()}
              {time}
              <Field label={t("prm.field.duration")} error={error("duration")}>
                {(id, describedBy) => (
                  <TextInput
                    id={id}
                    type="number"
                    inputMode="numeric"
                    min={1}
                    max={1440}
                    aria-describedby={describedBy}
                    aria-invalid={!!errors.duration}
                    value={form.duration}
                    onChange={(event) => set({ duration: event.target.value })}
                  />
                )}
              </Field>
            </div>
            <TextField form={form} set={set} error={error("text")} label={t("prm.field.text")} max={LIMITS.text} />
          </>
        );
      case "reminder":
        return (
          <>
            {text("title", t("prm.field.title"), { max: LIMITS.title })}
            <div className="grid gap-3 sm:grid-cols-2">
              {date()}
              {time}
            </div>
            <div className="grid grid-cols-[minmax(0,1fr)_6rem] gap-3">
              <Field label={t("prm.field.repeat")}>
                {(id) => (
                  <Select
                    id={id}
                    value={form.frequency}
                    onChange={(event) => set({ frequency: event.target.value as EntryForm["frequency"] })}
                  >
                    <option value="">{t("prm.repeat.none")}</option>
                    <option value="week">{t("prm.repeat.week")}</option>
                    <option value="month">{t("prm.repeat.month")}</option>
                    <option value="year">{t("prm.repeat.year")}</option>
                  </Select>
                )}
              </Field>
              {form.frequency && (
                <Field label={t("prm.field.interval")} error={error("interval")}>
                  {(id, describedBy) => (
                    <TextInput
                      id={id}
                      type="number"
                      inputMode="numeric"
                      min={1}
                      max={99}
                      aria-describedby={describedBy}
                      aria-invalid={!!errors.interval}
                      value={form.interval}
                      onChange={(event) => set({ interval: event.target.value })}
                    />
                  )}
                </Field>
              )}
            </div>
            <Toggle
              label={t("prm.field.emailAlert")}
              checked={form.emailAlert}
              onChange={(emailAlert) => set({ emailAlert })}
            />
            <TextField form={form} set={set} error={error("text")} label={t("prm.field.text")} max={LIMITS.text} />
          </>
        );
      case "task":
        return (
          <>
            {text("title", t("prm.field.title"), { max: LIMITS.title })}
            {date(t("prm.field.due"))}
            <Toggle label={t("prm.field.done")} checked={form.done} onChange={(done) => set({ done })} />
            <TextField form={form} set={set} error={error("text")} label={t("prm.field.text")} max={LIMITS.text} />
          </>
        );
      case "gift":
        return (
          <>
            {text("title", t("prm.field.title"), { max: LIMITS.title })}
            {choose(
              "direction",
              t("prm.field.giftState"),
              ["idea", "given", "received"].map((value) => [value, t(`prm.gift.${value}`)]),
            )}
            {text("occasion", t("prm.field.occasion"))}
            {date()}
            {text("url", t("prm.field.url"), { type: "url", max: LIMITS.url })}
            {money}
            <TextField form={form} set={set} error={error("text")} label={t("prm.field.text")} max={LIMITS.text} />
          </>
        );
      case "debt":
        return (
          <>
            {choose(
              "direction",
              t("prm.field.debtDirection"),
              ["owesMe", "iOwe"].map((value) => [value, t(`prm.debt.${value}`)]),
            )}
            {money}
            {text("title", t("prm.field.titleOptional"), { max: LIMITS.title })}
            {date()}
            <Toggle label={t("prm.field.settled")} checked={form.settled} onChange={(settled) => set({ settled })} />
          </>
        );
    }
  })();

  return (
    <Dialog
      open
      onClose={close}
      width="md"
      title={
        entry ? t("prm.editKind", { kind: t(`prm.kind.${kind}`) }) : t("prm.addKind", { kind: t(`prm.kind.${kind}`) })
      }
    >
      <form
        noValidate
        className="flex flex-col gap-4 px-6 pt-2 pb-6"
        onSubmit={(event) => {
          event.preventDefault();
          void save();
        }}
      >
        {fields}
        <div className="flex flex-wrap items-center gap-2 border-t border-hairline pt-4">
          {entry &&
            (confirming ? (
              <Button variant="danger" icon={ICONS.delete} busy={busy} onClick={() => void remove()}>
                {t("prm.reallyDelete")}
              </Button>
            ) : (
              <Button variant="ghost" icon={ICONS.delete} onClick={() => setConfirming(true)}>
                {t("prm.delete")}
              </Button>
            ))}
          <span className="flex-1" />
          <Button variant="ghost" onClick={close}>
            {t("common.cancel")}
          </Button>
          <Button type="submit" variant="primary" busy={busy}>
            {t("common.save")}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}

function TextField({
  form,
  set,
  error,
  label,
  max,
  rows = 3,
}: {
  form: EntryForm;
  set: (patch: Partial<EntryForm>) => void;
  error?: string;
  label: string;
  max: number;
  rows?: number;
}) {
  return (
    <Field label={label} error={error}>
      {(id, describedBy) => (
        <TextArea
          id={id}
          rows={rows}
          aria-describedby={describedBy}
          aria-invalid={!!error}
          value={form.text}
          maxLength={max}
          onChange={(event) => set({ text: event.target.value })}
        />
      )}
    </Field>
  );
}
