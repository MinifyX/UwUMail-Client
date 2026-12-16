import { Button, Icon, ICONS, Tag } from "@uwusuite/design";
import { useMemo } from "react";
import type { ContactRecord } from "@/backend/types";
import { useT } from "@/i18n";
import { startCapture } from "../state";
import { channelDays } from "./ChatsTab";
import { OpenChannelButton } from "./parts";
import { ROW_KINDS, SuggestionRow } from "./suggestions";
import {
  customChannels,
  mainChannel,
  useChannels,
  useHandles,
  usePrm2Api,
  usePrm2Run,
  useSignals,
  useSuggestions,
} from "./usePrm2";

/**
 * What PRM 2 adds under a profile's header: the main button for the channel used most, "meist …",
 * "Festhalten", "Hab mich gemeldet", the cheat sheet before a meeting and this person's suggestions.
 */
export function ProfileExtras({ contact }: { contact: ContactRecord }) {
  const { t } = useT();
  const api = usePrm2Api();
  const run = usePrm2Run();
  const { data: channels = [] } = useChannels(api);
  const { data: handles = [] } = useHandles(api, { contactId: contact.id });
  const { data: signals = [] } = useSignals(api, contact.id);
  const { data: suggestions = [] } = useSuggestions(api);
  const days = useMemo(() => channelDays(signals), [signals]);
  if (!api) return null;
  const custom = customChannels(channels);
  const main = mainChannel(handles, custom, days);
  const often = [...days.entries()]
    .filter(([id]) => custom.some((channel) => channel.id === id))
    .sort((a, b) => b[1] - a[1])
    .map(([id]) => custom.find((channel) => channel.id === id)!.name);
  const mine = suggestions.filter((suggestion) => suggestion.contactId === contact.id);
  const sheet = mine.find(
    (suggestion) =>
      suggestion.kind === "cheatSheet" &&
      typeof suggestion.payload.text === "string" &&
      (typeof suggestion.payload.until !== "string" || suggestion.payload.until > new Date().toISOString()),
  );
  const rows = mine.filter((suggestion) => ROW_KINDS.has(suggestion.kind));

  return (
    <div className="mx-auto mb-4 flex max-w-[640px] flex-col gap-3">
      {often.length > 0 && (
        <p className="flex justify-center">
          <Tag tone="neutral">
            <Icon icon={ICONS.comment} size="xs" />
            {often.length > 1
              ? t("prm2.profile.mostlyAlso", { first: often[0], second: often[1] })
              : t("prm2.profile.mostly", { first: often[0] })}
          </Tag>
        </p>
      )}
      <div className="flex flex-wrap justify-center gap-1.5">
        {main && (
          <OpenChannelButton
            channel={main.channel}
            handle={main.handle.value}
            primary
            label={t("prm2.openIn", { channel: main.channel.name })}
          />
        )}
        <Button size="sm" icon={ICONS.edit} onClick={() => startCapture([contact.id])}>
          {t("prm2.capture.save")}
        </Button>
        <Button
          size="sm"
          icon={ICONS.done}
          onClick={() => void run(() => api.checkIn([contact.id]), "prm2.toast.checkedIn")}
        >
          {t("prm2.today.checkedIn")}
        </Button>
      </div>
      {sheet && (
        <section
          aria-labelledby={`cheat-${contact.id}`}
          className="flex flex-col gap-1 rounded-[22px] bg-accent-tint p-4 text-left"
        >
          <h2 id={`cheat-${contact.id}`} className="flex items-center gap-2 text-body font-extrabold text-accent-ink">
            <Icon icon={ICONS.ai} />
            {t("prm2.profile.cheatSheet")}
          </h2>
          <p className="selectable text-body whitespace-pre-wrap">{String(sheet.payload.text)}</p>
        </section>
      )}
      {rows.length > 0 && (
        <ul className="flex flex-col divide-y divide-hairline rounded-[22px] border border-hairline px-4">
          {rows.map((suggestion) => (
            <SuggestionRow key={suggestion.id} api={api} suggestion={suggestion} contact={contact} />
          ))}
        </ul>
      )}
    </div>
  );
}
