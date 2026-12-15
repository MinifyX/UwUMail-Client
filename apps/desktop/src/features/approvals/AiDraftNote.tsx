import { Icon, ICONS } from "@uwusuite/design";
import { useQuery } from "@tanstack/react-query";
import { backend } from "@/backend/backend";
import { AI_DRAFT_KEYWORD, type AiDraft, type Message } from "@/backend/types";
import { useT } from "@/i18n";
import { queryKeys } from "@/lib/queries";

/** "Written by Claude", or a plain "Written by an AI assistant" when the name isn't known. */
export function useAiDraftText() {
  const { t } = useT();
  return (draft: AiDraft) =>
    draft.connectionName ? t("aiDraft.writtenBy", { name: draft.connectionName }) : t("aiDraft.writtenByUnknown");
}

/** Next to the draft chip in the reader: a draft an AI assistant wrote (`$aiDraft`). */
export function AiDraftChip({ message }: { message: Message }) {
  const text = useAiDraftText();
  const marked = message.keywords?.includes(AI_DRAFT_KEYWORD) ?? false;
  const { data } = useQuery({
    queryKey: queryKeys.aiDraft(message.id),
    queryFn: () => backend().aiDraft(message.id),
    enabled: marked,
    staleTime: 5 * 60_000,
  });
  if (!marked) return null;
  const draft: AiDraft = data ?? { connectionName: null };
  return (
    <span
      data-ai-draft
      className="inline-flex items-center gap-1 rounded-full bg-accent-tint px-2 py-0.5 text-[12px] font-bold text-accent-ink"
    >
      <Icon icon={ICONS.ai} size="xs" />
      <span dir="auto">{text(draft)}</span>
    </span>
  );
}

/** Above the editor of a draft an AI assistant wrote: who wrote it, and that edits make it the person's. */
export function ComposeAiDraftNote({ draft }: { draft: AiDraft }) {
  const { t } = useT();
  const text = useAiDraftText();
  return (
    <p
      data-testid="ai-draft-note"
      className="flex items-start gap-2 border-b border-hairline px-4 py-1.5 text-[12px] text-muted"
    >
      <Icon icon={ICONS.ai} size="xs" className="mt-0.5 shrink-0 text-accent-ink" />
      <span className="min-w-0">
        <span dir="auto" className="font-bold text-ink">
          {text(draft)}
        </span>{" "}
        {t("aiDraft.check")}
      </span>
    </p>
  );
}
