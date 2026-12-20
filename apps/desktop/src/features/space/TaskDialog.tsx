import { Button, Field, Segmented, TextArea, TextInput } from "@uwusuite/design";
import { useId, useState, type FormEvent } from "react";
import type { SpaceBucket, SpaceTask } from "@/backend/types";
import { Dialog } from "@/components/ui/Dialog";
import { useT } from "@/i18n";
import { todayKey } from "@/lib/calendarDates";
import { MAX_TEXT, MAX_TITLE } from "./space";
import { useSpaceActions } from "./useSpace";

/** Where the person can put a task; "planned" comes from a date, the others are kept as chosen. */
const CHOICES: SpaceBucket[] = ["inbox", "today", "soon", "someday"];

/**
 * A task's title, notes, due day (and time) and bucket. A due day by today makes it a today task, a
 * later one a planned task unless soon or someday is chosen (UwUMail-Server docs/jmap-space.md). Mount it
 * keyed by the task, while it is open.
 */
export function TaskDialog({ accountId, task, onClose }: { accountId: string; task: SpaceTask; onClose: () => void }) {
  const { t } = useT();
  const actions = useSpaceActions(accountId);
  const formId = useId();
  const [title, setTitle] = useState(task.title);
  const [notes, setNotes] = useState(task.notes);
  const [day, setDay] = useState(task.due?.slice(0, 10) ?? "");
  const [time, setTime] = useState(task.due && task.due.length > 10 ? task.due.slice(11, 16) : "");
  const [bucket, setBucket] = useState<SpaceBucket>(task.bucket);
  const [busy, setBusy] = useState(false);

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    const due = day ? (time ? `${day}T${time}:00` : day) : null;
    // The server reads the bucket from the day: by today is today, later without a kept bucket is planned.
    const reads: SpaceBucket =
      due && day <= todayKey()
        ? "today"
        : bucket === "planned" || bucket === "inbox"
          ? due
            ? "planned"
            : "inbox"
          : bucket;
    const patch: Partial<SpaceTask> = {};
    if (title.trim() !== task.title) patch.title = title.trim();
    if (notes !== task.notes) patch.notes = notes;
    if (due !== task.due) patch.due = due;
    if (reads !== task.bucket) patch.bucket = reads;
    setBusy(true);
    const saved = Object.keys(patch).length === 0 || (await actions.updateTask(task.id, patch));
    setBusy(false);
    if (saved) onClose();
  };
  const remove = async () => {
    if (await actions.deleteTask(task.id)) onClose();
  };

  return (
    <Dialog
      open
      onClose={onClose}
      title={t("space.task.title")}
      width="md"
      footer={
        <>
          <Button variant="ghost" className="mr-auto text-danger" onClick={() => void remove()}>
            {t("space.delete")}
          </Button>
          <Button variant="ghost" onClick={onClose}>
            {t("common.cancel")}
          </Button>
          <Button variant="primary" type="submit" form={formId} busy={busy} disabled={!title.trim()}>
            {t("common.save")}
          </Button>
        </>
      }
    >
      <form id={formId} className="flex flex-col gap-4 px-6 pt-1 pb-5" onSubmit={(e) => void submit(e)}>
        <Field label={t("space.task.name")}>
          {(id) => <TextInput id={id} value={title} maxLength={MAX_TITLE} onChange={(e) => setTitle(e.target.value)} />}
        </Field>
        <Field label={t("space.task.notes")}>
          {(id) => (
            <TextArea id={id} rows={4} value={notes} maxLength={MAX_TEXT} onChange={(e) => setNotes(e.target.value)} />
          )}
        </Field>
        <div className="grid grid-cols-2 gap-3">
          <Field label={t("space.task.due")}>
            {(id) => <TextInput id={id} type="date" value={day} onChange={(e) => setDay(e.target.value)} />}
          </Field>
          <Field label={t("space.task.time")}>
            {(id) => (
              <TextInput id={id} type="time" value={time} disabled={!day} onChange={(e) => setTime(e.target.value)} />
            )}
          </Field>
        </div>
        <Segmented
          label={t("space.task.bucket")}
          value={bucket === "planned" ? "inbox" : bucket}
          onChange={setBucket}
          options={CHOICES.map((value) => ({ value, label: t(`space.bucket.${value}`) }))}
        />
      </form>
    </Dialog>
  );
}
