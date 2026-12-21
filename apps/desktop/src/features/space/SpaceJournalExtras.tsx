import { Button, Icon, ICONS, Spinner } from "@uwusuite/design";
import clsx from "clsx";
import { useRef, useState } from "react";
import { backend } from "@/backend/backend";
import { Dialog } from "@/components/ui/Dialog";
import { useT } from "@/i18n";
import { toast } from "@/state/toasts";
import { MOODS } from "./space";
import { spaceErrorText, useSpacePhoto } from "./useSpace";

/** The server's limits for journal photos (`maxPhotos`, `maxPhotoBytes`). */
const MAX_PHOTOS = 20;
const MAX_PHOTO_BYTES = 15 * 1024 * 1024;

/** Five moods as toggle buttons: a second press takes the mood away again. */
export function MoodPicker({ mood, onChange }: { mood: number | null; onChange: (mood: number | null) => void }) {
  const { t } = useT();
  return (
    <div role="group" aria-label={t("space.journal.mood")} className="flex flex-wrap items-center gap-1">
      <span className="mr-1 text-[13px] font-semibold text-muted">{t("space.journal.mood")}</span>
      {MOODS.map((emoji, index) => {
        const value = index + 1;
        return (
          <button
            key={value}
            type="button"
            aria-pressed={mood === value}
            aria-label={t(`space.journal.moods.${value}`)}
            title={t(`space.journal.moods.${value}`)}
            onClick={() => onChange(mood === value ? null : value)}
            className={clsx(
              "grid size-10 place-items-center rounded-full text-[20px] transition-colors",
              mood === value ? "bg-accent-tint ring-2 ring-accent" : "hover:bg-hairline",
            )}
          >
            <span aria-hidden>{emoji}</span>
          </button>
        );
      })}
    </div>
  );
}

/** The prompt of the day above an entry: what to write about, if nothing comes to mind. */
export function PromptCard({ prompt }: { prompt: string }) {
  const { t } = useT();
  return (
    <p className="flex items-start gap-2 rounded-2xl bg-accent-tint px-3 py-2 text-[14px] text-accent-ink">
      <Icon icon={ICONS.tip} size="sm" className="mt-0.5 shrink-0" />
      <span>
        <span className="sr-only">{t("space.journal.prompt")}: </span>
        {prompt}
      </span>
    </p>
  );
}

async function toBase64(file: Blob): Promise<string> {
  const url = await new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result));
    reader.onerror = () => reject(reader.error ?? new Error("read"));
    reader.readAsDataURL(file);
  });
  return url.slice(url.indexOf(",") + 1);
}

/**
 * An entry's photos: thumbnails that open big, and a button to add more. `onChange` changes the
 * newest list of blob ids (the uploads' ids for new ones; the server answers with its own).
 */
export function JournalPhotos({
  accountId,
  photos,
  onChange,
}: {
  accountId: string;
  photos: string[];
  onChange: (update: (photos: string[]) => string[]) => Promise<unknown>;
}) {
  const { t } = useT();
  const chooser = useRef<HTMLInputElement>(null);
  const [busy, setBusy] = useState(false);
  const [open, setOpen] = useState<string | null>(null);
  const add = async (files: File[]) => {
    const room = MAX_PHOTOS - photos.length;
    if (files.length > room) toast(t("space.journal.photosFull", { count: MAX_PHOTOS }), "info");
    const picked = files.slice(0, Math.max(room, 0));
    if (picked.some((file) => file.size > MAX_PHOTO_BYTES)) toast(t("space.journal.photoTooBig"), "error");
    const fitting = picked.filter((file) => file.size <= MAX_PHOTO_BYTES);
    if (fitting.length === 0) return;
    setBusy(true);
    try {
      const ids: string[] = [];
      for (const file of fitting)
        ids.push(await backend().spaceUpload(accountId, await toBase64(file), file.type || "image/jpeg"));
      await onChange((now) => [...now, ...ids]);
    } catch (error) {
      toast(spaceErrorText(error), "error");
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="flex flex-col gap-2">
      <ul aria-label={t("space.journal.photos")} className="flex flex-wrap gap-2">
        {photos.map((id) => (
          <li key={id}>
            <button
              type="button"
              onClick={() => setOpen(id)}
              className="block size-20 overflow-hidden rounded-xl border border-hairline bg-hairline"
              aria-label={t("space.journal.photoOpen")}
            >
              <Photo accountId={accountId} blobId={id} className="size-full object-cover" />
            </button>
          </li>
        ))}
        <li>
          <button
            type="button"
            disabled={busy || photos.length >= MAX_PHOTOS}
            onClick={() => chooser.current?.click()}
            className="grid size-20 place-items-center rounded-xl border border-dashed border-hairline text-muted hover:text-ink disabled:opacity-50"
            aria-label={t("space.journal.photoAdd")}
            title={t("space.journal.photoAdd")}
          >
            {busy ? <Spinner /> : <Icon icon={ICONS.addImage} />}
          </button>
        </li>
      </ul>
      <input
        ref={chooser}
        type="file"
        accept="image/*"
        multiple
        hidden
        onChange={(event) => {
          const files = [...(event.target.files ?? [])];
          event.target.value = "";
          void add(files);
        }}
      />
      <Dialog open={open !== null} onClose={() => setOpen(null)} width="lg" title={t("space.journal.photos")}>
        {open && (
          <div className="flex flex-col items-center gap-3 px-6 pb-5">
            <Photo accountId={accountId} blobId={open} className="max-h-[70vh] max-w-full rounded-xl object-contain" />
            <Button
              variant="ghost"
              className="text-danger"
              onClick={() => {
                const id = open;
                setOpen(null);
                void onChange((now) => now.filter((p) => p !== id));
              }}
            >
              <Icon icon={ICONS.delete} size="sm" />
              {t("space.journal.photoRemove")}
            </Button>
          </div>
        )}
      </Dialog>
    </div>
  );
}

function Photo({ accountId, blobId, className }: { accountId: string; blobId: string; className?: string }) {
  const { t } = useT();
  const { data, isError } = useSpacePhoto(accountId, blobId);
  if (isError) return <Icon icon={ICONS.imagesBlocked} className="m-auto text-muted" />;
  if (!data) return <span className={clsx("block animate-pulse bg-hairline", className)} />;
  return <img src={data} alt={t("space.journal.photo")} className={className} decoding="async" />;
}
