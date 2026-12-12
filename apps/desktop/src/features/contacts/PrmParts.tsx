import { Button, ICONS, Section } from "@uwusuite/design";
import type { ReactNode } from "react";
import type { ContactEntry, ContactEntryKind, ContactRecord } from "@/backend/types";
import { useT } from "@/i18n";
import { openEntry } from "./state";

/** A titled part of a tab, with an add button when entries of a kind go there. */
export function PrmSection({
  title,
  contact,
  kind,
  children,
}: {
  title: string;
  contact?: ContactRecord;
  kind?: ContactEntryKind;
  children: ReactNode;
}) {
  const { t } = useT();
  return (
    <Section
      title={title}
      actions={
        contact &&
        kind && (
          <Button
            size="sm"
            variant="ghost"
            icon={ICONS.add}
            aria-label={t("prm.addKind", { kind: t(`prm.kind.${kind}`) })}
            onClick={() => openEntry({ kind, contactId: contact.id })}
          >
            {t("prm.add")}
          </Button>
        )
      }
    >
      {children}
    </Section>
  );
}

/** A list of rows inside a section; a muted line when it has none. */
export function EntryList({ empty, children }: { empty?: string; children: ReactNode[] }) {
  if (children.length === 0) return empty ? <p className="px-3 text-meta text-muted">{empty}</p> : null;
  return <ul className="flex flex-col gap-0.5">{children}</ul>;
}

/** One entry: tapping it opens it in the sheet. `before` sits left of the button (a checkbox). */
export function EntryRow({
  entry,
  contactId,
  title,
  meta,
  side,
  before,
}: {
  entry: ContactEntry;
  contactId: string;
  title: ReactNode;
  meta?: ReactNode;
  side?: ReactNode;
  before?: ReactNode;
}) {
  return (
    <li className="flex items-center gap-1 rounded-2xl hover:bg-canvas">
      {before}
      <button
        type="button"
        className="flex min-h-11 min-w-0 flex-1 items-center gap-3 rounded-2xl px-3 py-2 text-left"
        onClick={() => openEntry({ kind: entry.kind, contactId, entry })}
      >
        <span className="flex min-w-0 flex-1 flex-col">
          <span className="min-w-0 text-body break-words">{title}</span>
          {meta && <span className="text-meta text-muted">{meta}</span>}
        </span>
        {side && <span className="shrink-0 text-meta text-muted">{side}</span>}
      </button>
    </li>
  );
}

/** A fold for what is done: settled debts, finished tasks. */
export function Collapsed({ label, children }: { label: string; children: ReactNode }) {
  return (
    <details className="uwu-disclosure group">
      <summary className="flex min-h-11 cursor-pointer items-center rounded-2xl px-3 text-meta font-semibold text-muted hover:bg-canvas">
        {label}
      </summary>
      {children}
    </details>
  );
}
