import { Button, EmptyState, Icon, IconButton, ICONS, TextArea, TextInput } from "@uwusuite/design";
import clsx from "clsx";
import { useEffect, useRef, useState, type ReactNode } from "react";
import type { SpaceNote } from "@/backend/types";
import { NyuScene } from "@/components/nyu/scenes";
import { useT } from "@/i18n";
import { useIsPhone } from "@/lib/device";
import { SpaceLinks } from "./SpaceLinks";
import { LoadFailed } from "../receipts/ReceiptsView";
import { PaneHeader, retryOf } from "./SpaceView";
import { draftOf, MAX_TEXT, setDraft, splitTags } from "./space";
import { useSpaceActions, useSpaceNotes, useSpaceUi } from "./useSpace";

/** Free notes: search, pinned ones first; the open one beside the list (instead of it on phones). */
export function NotesPane({ accountId, title, leading }: { accountId: string; title: string; leading?: ReactNode }) {
  const { t, i18n } = useT();
  const phone = useIsPhone();
  const [search, setSearch] = useState("");
  const noteId = useSpaceUi((s) => s.noteId);
  const notesQuery = useSpaceNotes(accountId, "note", search);
  const { data: notes = [], isLoading } = notesQuery;
  const retry = retryOf(notesQuery);
  const open = noteId === "new" ? null : notes.find((note) => note.id === noteId);
  const editing = noteId === "new" || !!open;
  const list = (
    <div className={clsx("flex min-h-0 flex-col", phone ? "flex-1" : "w-[300px] shrink-0 border-r border-hairline")}>
      <div className="p-3">
        <TextInput
          type="search"
          aria-label={t("space.notes.search")}
          placeholder={t("space.notes.search")}
          value={search}
          onChange={(event) => setSearch(event.target.value)}
        />
      </div>
      {retry ? (
        <LoadFailed message={t("space.loadFailed")} onRetry={retry} />
      ) : notes.length === 0 && !isLoading ? (
        <p className="px-4 py-3 text-[13px] text-muted">{t(search ? "space.notes.noMatch" : "space.notes.empty")}</p>
      ) : (
        <ul aria-label={t("space.area.notes")} className="min-h-0 flex-1 overflow-y-auto px-2 pb-2">
          {notes.map((note) => (
            <li key={note.id}>
              <button
                type="button"
                aria-current={note.id === noteId ? "true" : undefined}
                onClick={() => useSpaceUi.getState().openNote(note.id)}
                className={clsx(
                  "flex w-full flex-col rounded-xl px-2.5 py-2 text-left",
                  note.id === noteId ? "bg-accent-tint" : "hover:bg-hairline",
                )}
              >
                <span className="flex items-center gap-1.5 text-[13.5px] font-semibold">
                  {note.pinned && <Icon icon={ICONS.pin} size="sm" className="shrink-0 text-accent-ink" />}
                  <span className="truncate">{note.text.split("\n")[0] || t("space.notes.untitled")}</span>
                </span>
                <span className="truncate text-[12px] text-muted">
                  {new Date(note.updatedAt).toLocaleDateString(i18n.language, { dateStyle: "medium" })}
                  {note.tags.length > 0 && ` · ${note.tags.map((tag) => `#${tag}`).join(" ")}`}
                </span>
              </button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
  const back = phone ? (
    <IconButton icon={ICONS.back} label={t("space.back")} onClick={() => useSpaceUi.getState().openNote(null)} />
  ) : undefined;
  return (
    <>
      <PaneHeader title={title} leading={phone && editing ? back : leading}>
        <Button variant="secondary" size="sm" onClick={() => useSpaceUi.getState().openNote("new")}>
          <Icon icon={ICONS.add} size="sm" />
          {t("space.notes.new")}
        </Button>
      </PaneHeader>
      <div className="flex min-h-0 flex-1">
        {(!phone || !editing) && list}
        {editing ? (
          <NoteEditor key={noteId} accountId={accountId} note={open ?? undefined} />
        ) : (
          !phone && (
            <div className="grid flex-1 place-items-center p-6">
              <EmptyState art={<NyuScene name="pick" />} title={t("space.notes.pick")} />
            </div>
          )
        )}
      </div>
    </>
  );
}

/** A note's text, tags and pin; saves like the journal, a second after typing stops, with a draft when it can't. */
function NoteEditor({ accountId, note }: { accountId: string; note?: SpaceNote }) {
  const { t } = useT();
  const actions = useSpaceActions(accountId);
  const draftKey = (id: string | undefined) => `${accountId}:note:${id ?? "new"}`;
  const [draft] = useState(() => {
    const stored = draftOf(draftKey(note?.id));
    return stored ? (JSON.parse(stored) as { text: string; tags: string }) : null;
  });
  const [text, setText] = useState(draft?.text ?? note?.text ?? "");
  const [tags, setTags] = useState(draft?.tags ?? note?.tags.join(", ") ?? "");
  const noteId = useRef(note?.id);
  // What the server has; null after a failed write, so the next save tries again.
  const saved = useRef<{ text: string; tags: string } | null>({
    text: note?.text ?? "",
    tags: note?.tags.join(", ") ?? "",
  });
  const latest = useRef({ text, tags });
  const queue = useRef<Promise<unknown>>(Promise.resolve());
  const timer = useRef<number | undefined>(undefined);
  const write = (patch: Partial<SpaceNote>) => {
    const done = queue.current.then(async () => {
      const before = noteId.current;
      if (before) return !!(await actions.updateNote(before, patch));
      const id = await actions.createNote({ state: "note", ...patch });
      // Not opened by id: that would remount this editor while the person types.
      if (id) noteId.current = id;
      return !!id;
    });
    queue.current = done;
    return done;
  };
  const save = () => {
    window.clearTimeout(timer.current);
    const now = latest.current;
    if (now.text === saved.current?.text && now.tags === saved.current.tags) return;
    // A new note is only made once it has text.
    if (!noteId.current && !now.text.trim()) return;
    const key = draftKey(noteId.current);
    saved.current = now;
    void write({ text: now.text, tags: splitTags(now.tags) }).then((ok) => {
      if (ok) return setDraft(key, null);
      if (saved.current === now) saved.current = null;
      setDraft(draftKey(noteId.current), JSON.stringify(latest.current));
    });
  };
  const later = () => {
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(save, 1000);
  };
  const saveOnLeave = useRef(save);
  useEffect(() => {
    saveOnLeave.current = save;
  });
  useEffect(() => () => saveOnLeave.current(), []);
  return (
    <div className="flex min-w-0 flex-1 flex-col gap-3 p-4">
      <TextArea
        aria-label={t("space.notes.text")}
        placeholder={t("space.notes.placeholder")}
        value={text}
        maxLength={MAX_TEXT}
        autoFocus={!note}
        className="min-h-60 flex-1 resize-none py-3"
        onChange={(event) => {
          setText(event.target.value);
          latest.current = { ...latest.current, text: event.target.value };
          later();
        }}
        onBlur={save}
      />
      <TextInput
        aria-label={t("space.notes.tags")}
        placeholder={t("space.notes.tagsPlaceholder")}
        value={tags}
        onChange={(event) => {
          setTags(event.target.value);
          latest.current = { ...latest.current, tags: event.target.value };
          later();
        }}
        onBlur={save}
      />
      {note && (
        <SpaceLinks
          accountId={accountId}
          links={note.links}
          onChange={(links) => void actions.setLinks("SpaceNote", note.id, links)}
        />
      )}
      {note && (
        <div className="flex gap-2">
          <Button
            variant="secondary"
            size="sm"
            onClick={() => void actions.updateNote(note.id, { pinned: !note.pinned })}
          >
            <Icon icon={ICONS.pin} size="sm" />
            {t(note.pinned ? "space.notes.unpin" : "space.notes.pin")}
          </Button>
          <Button
            variant="ghost"
            size="sm"
            className="ml-auto text-danger"
            onClick={() => {
              window.clearTimeout(timer.current);
              noteId.current = undefined;
              saved.current = latest.current;
              setDraft(draftKey(note.id), null);
              useSpaceUi.getState().openNote(null);
              void actions.deleteNote(note.id);
            }}
          >
            {t("space.delete")}
          </Button>
        </div>
      )}
    </div>
  );
}
