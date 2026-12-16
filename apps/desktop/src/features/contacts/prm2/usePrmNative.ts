import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useMemo, useRef } from "react";
import { backend } from "@/backend/backend";
import { mobile, nativeAndroid, nativeMobile } from "@/backend/mobile";
import { optionValue, type PrmApi } from "@/backend/prmChannels";
import { useT } from "@/i18n";
import { addDays, atMidnight, deviceTimeZone, todayKey } from "@/lib/calendarDates";
import { queryKeys } from "@/lib/queries";
import { useUi } from "@/state/ui";
import { useContactsUi } from "../state";
import { useContacts } from "../useContactsData";
import {
  matchingCalls,
  nativeChannels,
  nativeContacts,
  upcomingMeetings,
  validQueued,
  type NativeQueued,
  type NativeSnapshot,
} from "./native";
import { useChannels, usePrm2Api, usePrmOn, usePrmValues } from "./usePrm2";

/** Items the server didn't take yet (offline), tried again with the next ones. */
const RETRY_KEY = "uwumail.prm.nativeRetry";
/** Where the call log upload stopped (ms). */
const CALL_LOG_SINCE = "uwumail.prm.callLogSince";
const CALL_LOG_FIRST_DAYS = 7;
const CALL_LOG_BATCH = 500;

/** A chat export from the share sheet: the channels page asks where it goes. */
export function openSharedImport(filename: string, data: string) {
  useUi.getState().setSection("contacts");
  useContactsUi.setState({ page: "channels", pendingImport: { filename, data } });
}

/** "Sprachnotiz" after a meeting: the capture sheet for that contact. */
export function openNativeCapture(contactId: string) {
  useUi.getState().setSection("contacts");
  useContactsUi.setState({ capture: { contactIds: [contactId] }, captureText: "" });
}

function stored<T>(key: string, fallback: T): T {
  try {
    const raw = localStorage.getItem(key);
    return raw === null ? fallback : (JSON.parse(raw) as T);
  } catch {
    return fallback;
  }
}

/** Sends what the phone collected; what fails stays for the next try. */
async function flush(api: PrmApi) {
  const items = [...stored<unknown[]>(RETRY_KEY, []), ...(await mobile.prm.take())].filter(validQueued);
  const failed: NativeQueued[] = [];
  for (const item of items) {
    if (item.kind === "import") {
      openSharedImport(item.filename, item.data);
      continue;
    }
    // Collected for another mailbox (or before PRM moved): not ours to send.
    if (item.accountId !== api.accountId) continue;
    try {
      if (item.kind === "checkIn") await api.checkIn([item.contactId], item.channelId, item.date);
      else if (item.result === "good") {
        await api.checkIn([item.contactId], null, item.date);
        const common = { contactIds: [item.contactId], date: item.date };
        const note = item.note?.trim() || null;
        // A planned activity is there already; the note goes beside it.
        if (!item.fromEntry)
          await backend().createContactEntry({
            ...common,
            kind: "activity",
            title: item.title || null,
            text: note,
            time: null,
            durationMinutes: null,
          });
        else if (note)
          await backend().createContactEntry({ ...common, kind: "note", title: null, text: note, pinned: false });
      }
    } catch {
      failed.push(item);
    }
  }
  try {
    if (failed.length > 0) localStorage.setItem(RETRY_KEY, JSON.stringify(failed.slice(-200)));
    else localStorage.removeItem(RETRY_KEY);
  } catch {
    // Lost on a full storage; nothing else to do.
  }
  return items.length - failed.length;
}

/** Android: calls with known numbers since the last upload (§7). */
async function uploadCalls(api: PrmApi, numbers: string[]) {
  if ((await mobile.prm.callLogAllowed(false)) !== true) return;
  const since = stored<number>(CALL_LOG_SINCE, Date.now() - CALL_LOG_FIRST_DAYS * 86_400_000);
  const calls = await mobile.prm.callLog(since);
  if (calls.length === 0) return;
  const known = matchingCalls(calls, numbers);
  for (let i = 0; i < known.length; i += CALL_LOG_BATCH) await api.callLog(known.slice(i, i + CALL_LOG_BATCH));
  const newest = Math.max(...calls.map((c) => Date.parse(c.startedAt)).filter(Number.isFinite), since);
  localStorage.setItem(CALL_LOG_SINCE, JSON.stringify(newest + 1));
}

/**
 * Keeps the phone's PRM pieces in step: the iOS widget, shortcuts and share extension, the
 * "Wie war …?" notifications, the Android call log. Mount once, inside the app; nothing happens
 * outside the phone apps or with PRM off.
 */
export function usePrmNative() {
  const { t } = useT();
  const client = useQueryClient();
  const api = usePrm2Api();
  const on = usePrmOn() === true && api !== null && nativeMobile;
  const { data: values = {} } = usePrmValues(on ? api.accountId : null);
  const { data: contacts } = useContacts();
  const { data: channels = [] } = useChannels(on ? api : null);
  const afterMeeting = on && optionValue(values, "prm.afterMeeting") === true;
  const chatImport = on && optionValue(values, "prm.chatImport") === true;
  const callLog = on && nativeAndroid && optionValue(values, "prm.callLog") === true;

  const today = todayKey();
  const zone = deviceTimeZone();
  const { data: occurrences = [] } = useQuery({
    queryKey: [...queryKeys.calendarEvents, "prm-native", today, zone],
    queryFn: () => backend().calendarEvents(atMidnight(today), atMidnight(addDays(today, 9)), zone),
    enabled: afterMeeting,
  });

  const snapshot = useMemo<NativeSnapshot | null>(() => {
    if (!on || !contacts) return null;
    const meetings = afterMeeting
      ? upcomingMeetings(occurrences, contacts, api.accountId, new Date(), (name, title) => ({
          heading: t("prm2.native.howWas", { name }),
          body: title || t("prm2.native.howWasBody"),
        }))
      : [];
    return {
      accountId: api.accountId,
      ...nativeContacts(contacts, api.accountId),
      channels: nativeChannels(channels),
      meetings,
      chatImport,
      labels: {
        good: t("prm2.native.good"),
        note: t("prm2.native.note"),
        voice: t("prm2.native.voice"),
        missed: t("prm2.native.missed"),
        notePlaceholder: t("prm2.native.notePlaceholder"),
        importTitle: t("prm2.native.importTitle"),
      },
    };
  }, [on, api, contacts, channels, occurrences, afterMeeting, chatImport, t]);

  const last = useRef<string | null>(null);
  useEffect(() => {
    if (!nativeMobile) return;
    const json = JSON.stringify(snapshot);
    if (json === last.current) return;
    last.current = json;
    void mobile.prm.sync(snapshot).catch(() => undefined);
  }, [snapshot]);

  // What the widget, the shortcuts and the notifications collected: at start, on return, on a tap.
  const phones = useMemo(() => (contacts ?? []).flatMap((c) => c.phones.map((p) => p.number)), [contacts]);
  useEffect(() => {
    if (!on) return;
    let running = false;
    const run = async () => {
      if (running || document.visibilityState !== "visible") return;
      running = true;
      try {
        if ((await flush(api)) > 0) await client.invalidateQueries({ queryKey: ["contacts"] });
        if (callLog) {
          const call = channels.find((c) => c.kind === "call");
          const handles = call ? await api.handles({ channelId: call.id }) : [];
          await uploadCalls(api, [...phones, ...handles.map((h) => h.value)]);
        }
      } catch {
        // Offline or the server said no: the next return tries again.
      } finally {
        running = false;
      }
    };
    void run();
    const visible = () => void run();
    document.addEventListener("visibilitychange", visible);
    const stop = mobile.onLaunchAction(visible);
    return () => {
      document.removeEventListener("visibilitychange", visible);
      stop();
    };
  }, [on, api, client, callLog, channels, phones]);
}
