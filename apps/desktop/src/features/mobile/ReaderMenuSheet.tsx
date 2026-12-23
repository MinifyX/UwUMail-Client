import { GroupedList, ICONS, ListRow, ListSection, type MobilePlatform, NavButton, Sheet } from "@uwusuite/design";
import type { ThreadDetail } from "@/backend/types";
import { useT } from "@/i18n";
import { useReaderMenu } from "../mail/readerMenu";

/**
 * The reader's one "…" on a phone: every action of the conversation in groups of big rows, like the
 * mailbox list (a sheet on iOS, an M3 bottom sheet on Android). Its newest mail is the one answered.
 * Must sit inside `<AssistForAccount>`.
 */
export function ReaderMenuSheet({
  open,
  onClose,
  detail,
  platform,
}: {
  open: boolean;
  onClose: () => void;
  detail: ThreadDetail;
  platform: MobilePlatform;
}) {
  const { t } = useT();
  const latest = detail.messages[detail.messages.length - 1]!;
  const { groups, dialogs } = useReaderMenu(detail, latest);
  return (
    <>
      {dialogs}
      <Sheet
        open={open}
        onClose={onClose}
        title={t("readerMenu.label")}
        leading={<NavButton label={t("common.close")} icon={ICONS.close} platform={platform} onClick={onClose} />}
        detents={["medium", "large"]}
        platform={platform}
      >
        <GroupedList platform={platform} className="pb-[calc(var(--uwu-safe-bottom,0px)+16px)]">
          {groups.map((group) => (
            // The last group is "Löschen", a red action row of its own; it needs no heading.
            <ListSection key={group.key} header={group.key === "delete" ? undefined : group.title}>
              {group.actions.map((action) => (
                <ListRow
                  key={action.key}
                  title={action.label}
                  icon={action.danger ? undefined : action.icon}
                  iconTone="neutral"
                  tone={action.danger ? "danger" : "default"}
                  chevron={false}
                  wrap
                  onClick={() => {
                    onClose();
                    action.onSelect();
                  }}
                />
              ))}
            </ListSection>
          ))}
        </GroupedList>
      </Sheet>
    </>
  );
}
