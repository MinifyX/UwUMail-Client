import { useState } from "react";
import { Button } from "@uwusuite/design";
import { useT } from "@/i18n";
import { browserCommand, setBrowserCommand } from "@/lib/platform";
import { toast } from "@/state/toasts";
import { Row } from "./Row";

/**
 * Which program opens web links. Empty means the operating system's default; people who keep
 * several browser profiles in separate launchers need to name the one UUMail should use. Windows,
 * macOS and Linux all run the same command with the URL as the last argument (`%U` is replaced).
 */
export function BrowserCommand() {
  const { t } = useT();
  const [value, setValue] = useState(browserCommand);
  return (
    <Row label={t("settings.browserCommand")} description={t("settings.browserCommandDesc")}>
      <div className="flex w-full max-w-[420px] gap-2">
        <input
          value={value}
          onChange={(event) => setValue(event.target.value)}
          placeholder={t("settings.browserCommandPlaceholder")}
          className="h-9 min-w-0 flex-1 rounded-control border border-line bg-surface px-3 text-[13px] placeholder:text-faint focus:border-pink focus:shadow-focus focus:outline-none"
        />
        <Button
          size="sm"
          variant="ghost"
          disabled={value.trim() === browserCommand()}
          onClick={() => {
            setBrowserCommand(value);
            toast(t("settings.browserCommandSaved"), "success");
          }}
        >
          {t("common.save")}
        </Button>
      </div>
    </Row>
  );
}
