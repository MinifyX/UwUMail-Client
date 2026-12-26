import { Button } from "@uwusuite/design";
import { useT } from "@/i18n";

/** A list that couldn't be loaded, with a retry; never shown as "nothing here". */
export function LoadFailed({ onRetry, message }: { onRetry: () => void; message: string }) {
  const { t } = useT();
  return (
    <div role="alert" className="flex flex-col items-center gap-3 py-8 text-center">
      <p className="text-meta text-muted">{message}</p>
      <Button size="sm" onClick={onRetry}>
        {t("common.retry")}
      </Button>
    </div>
  );
}
