import { CommandPalette as SuitePalette, Icon } from "@uwusuite/design";
import { useState } from "react";
import { useT } from "@/i18n";
import { useAppLock } from "@/state/lock";
import { useUi } from "@/state/ui";
import type { Command } from "./commands";
import { KeyHint } from "./ShortcutsDialog";

export function CommandPalette({ commands }: { commands: Command[] }) {
  const { t } = useT();
  const open = useUi((s) => s.paletteOpen);
  const setOpen = useUi((s) => s.setPaletteOpen);
  const hasThread = useUi((s) => s.selectedThreadId !== null);
  const locked = useAppLock((s) => s.locked);
  const [query, setQuery] = useState("");

  const close = () => {
    setOpen(false);
    setQuery("");
  };
  const items = commands
    .filter((c) => hasThread || !c.needsThread)
    .map((command) => ({
      id: command.id,
      label: command.title,
      text: command.title,
      icon: <Icon icon={command.icon} size="md" />,
      trailing: command.keys?.[0] && <KeyHint combo={command.keys[0]} />,
      onSelect: () => {
        close();
        void command.run();
      },
    }));

  return (
    <SuitePalette
      open={open}
      onClose={close}
      held={locked}
      groups={[{ id: "commands", title: t("palette.title"), items }]}
      query={query}
      onQueryChange={setQuery}
      label={t("palette.title")}
      placeholder={t("palette.placeholder")}
      emptyText={t("palette.empty")}
    />
  );
}
