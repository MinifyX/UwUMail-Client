import {
  Button,
  EmptyState,
  Field,
  Hint,
  Icon,
  IconButton,
  ICONS,
  Menu,
  Select,
  Tag,
  TextInput,
} from "@uwusuite/design";
import clsx from "clsx";
import { useEffect, useId, useRef, useState, type FormEvent, type ReactNode } from "react";
import { CARRIERS, type Shipment, type ShipmentCarrier, type ShipmentEvent } from "@/backend/types";
import { NyuScene } from "@/components/nyu/scenes";
import { Dialog } from "@/components/ui/Dialog";
import { useNow } from "@/features/verification/useVerificationCodes";
import { useT } from "@/i18n";
import { accountLabel } from "@/lib/accountLabel";
import { addDays, todayKey } from "@/lib/calendarDates";
import { useIsPhone } from "@/lib/device";
import { sinceText } from "@/lib/format";
import { openExternal } from "@/lib/platform";
import { useVisibleAccounts } from "@/lib/queries";
import {
  dayOf,
  finishedAt,
  groupShipments,
  isActive,
  markable,
  mergeCandidates,
  shipmentKey,
  STEPS,
  stepOf,
} from "@/lib/shipments";
import { requestOpenLink } from "@/state/links";
import { useUi } from "@/state/ui";
import { ThreadReader } from "../mail/ThreadReader";
import { LoadFailed } from "../receipts/ReceiptsView";
import { ShipmentReceipts } from "../receipts/ShipmentReceipts";
import { useReceiptsAvailable } from "../receipts/useReceipts";
import {
  useHiddenShipments,
  useMergeRefused,
  useShipmentActions,
  useShipmentFocus,
  useShipments,
} from "./useShipments";

type T = ReturnType<typeof useT>["t"];

/** A bare date as the local day it names, anything else as the instant it is. */
function toDate(value: string): Date {
  const day = /^(\d{4})-(\d{2})-(\d{2})$/.exec(value);
  return day ? new Date(Number(day[1]), Number(day[2]) - 1, Number(day[3])) : new Date(value);
}

const isBareDate = (value: string) => /^\d{4}-\d{2}-\d{2}$/.test(value);

function dayText(value: string, t: T, locale: string): string {
  const day = dayOf(value);
  const today = todayKey();
  if (day === today) return t("shipments.day.today");
  if (day === addDays(today, 1)) return t("shipments.day.tomorrow");
  return toDate(value).toLocaleDateString(locale, { weekday: "short", day: "numeric", month: "short" });
}

const timeText = (value: string, locale: string) =>
  toDate(value).toLocaleTimeString(locale, { hour: "2-digit", minute: "2-digit" });

/** "Today, 10:15–12:15", "Tomorrow", "Thu, 19 Nov, from 14:00". */
function whenText(expected: NonNullable<Shipment["expected"]> & { from: string }, t: T, locale: string): string {
  const day = dayText(expected.from, t, locale);
  if (expected.allDay || isBareDate(expected.from)) return day;
  const from = timeText(expected.from, locale);
  return expected.to
    ? t("shipments.window", { day, from, to: timeText(expected.to, locale) })
    : t("shipments.from", { day, from });
}

function sourceText(event: ShipmentEvent, t: T): string {
  if (event.source === "mail") return t("shipments.source.mail");
  if (event.source === "ai") return t("shipments.source.ai");
  if (event.source === "carrier") return t("shipments.source.carrier");
  return event.clientName
    ? t("shipments.source.clientNamed", { name: event.clientName })
    : t("shipments.source.client");
}

/** Wide windows show the mail next to the parcel (the reading column, from 80rem); else Mail opens. */
let readerBeside = false;
const WIDE = "(min-width: 80rem)";

function openMail(id: string) {
  const ui = useUi.getState();
  if (!(readerBeside && window.matchMedia(WIDE).matches)) ui.setSection("mail");
  ui.selectThread(`m:${id}`);
}

const cardTitle = (shipment: Shipment, t: T) =>
  shipment.title ?? shipment.merchant ?? t(`shipments.carrier.${shipment.carrier}`);

/** The parcels, in "Today", "On the way" and the last week's deliveries. */
export function ShipmentsView() {
  const { t } = useT();
  const phone = useIsPhone();
  const { data: shipments, isLoading, isError, refetch } = useShipments();
  const { data: hidden = [] } = useHiddenShipments();
  const [adding, setAdding] = useState(false);
  const [showHidden, setShowHidden] = useState(false);
  // Phones have no receipts tab: they open from here.
  const receipts = (useReceiptsAvailable() ?? false) && phone;
  const groups = groupShipments(shipments ?? []);
  const nothing = !isLoading && groups.today.length + groups.onTheWay.length + groups.delivered.length === 0;
  // A failed load is no "no parcels": say so and offer to ask again.
  const empty = !nothing ? null : isError && !shipments ? (
    <LoadFailed message={t("shipments.loadFailed")} onRetry={() => void refetch()} />
  ) : (
    <EmptyState
      art={<NyuScene name="emptyFolder" />}
      title={t("shipments.empty.title")}
      body={t("shipments.empty.body")}
    />
  );

  if (!phone)
    return (
      <Columns
        header={
          <header className="flex items-center gap-2">
            <h1 className="min-w-0 flex-1 truncate text-large leading-tight font-extrabold tracking-[-0.02em]">
              {t("nav.section.shipments")}
            </h1>
            <Button icon={ICONS.add} size="sm" onClick={() => setAdding(true)}>
              {t("shipments.add")}
            </Button>
          </header>
        }
        groups={groups}
        hidden={hidden}
        empty={empty}
        adding={<AddShipment open={adding} onClose={() => setAdding(false)} />}
      />
    );

  const body = (
    <div className="mx-auto flex w-full max-w-3xl flex-col gap-6 px-4 pt-4 pb-8 sm:px-6">
      <header className="flex flex-wrap items-center gap-2">
        {/* min-w-fit: on phones the buttons wrap below instead of cutting the title */}
        <h1 className="min-w-fit flex-1 text-large leading-tight font-extrabold tracking-[-0.02em]">
          {t("nav.section.shipments")}
        </h1>
        {receipts && (
          <Button
            icon={ICONS.receipt}
            size="sm"
            variant="ghost"
            onClick={() => useUi.getState().setSection("receipts")}
          >
            {t("nav.section.receipts")}
          </Button>
        )}
        <Button icon={ICONS.add} size="sm" onClick={() => setAdding(true)}>
          {t("shipments.add")}
        </Button>
      </header>
      {empty ?? (
        <>
          <Group title={t("shipments.group.today")} items={groups.today} />
          <Group title={t("shipments.group.onTheWay")} items={groups.onTheWay} />
          <Group title={t("shipments.group.delivered")} items={groups.delivered} />
        </>
      )}
      {hidden.length > 0 && (
        <div className="flex flex-col gap-3">
          <Button
            size="sm"
            variant="ghost"
            icon={showHidden ? ICONS.hide : ICONS.show}
            className="self-center"
            aria-expanded={showHidden}
            onClick={() => setShowHidden((v) => !v)}
          >
            {t(showHidden ? "shipments.hiddenHide" : "shipments.hiddenShow", { n: hidden.length })}
          </Button>
          {showHidden && <Group title={t("shipments.group.hidden")} items={hidden} />}
        </div>
      )}
      <AddShipment open={adding} onClose={() => setAdding(false)} />
    </div>
  );

  return (
    <section aria-label={t("nav.section.shipments")} className="h-full overflow-y-auto bg-surface">
      {body}
    </section>
  );
}

type Groups = ReturnType<typeof groupShipments>;

/**
 * Desktop: the parcels as a list, the chosen one with its history, buttons and mails, and on wide
 * windows the mail beside it, like the inbox.
 */
function Columns({
  header,
  groups,
  hidden,
  empty,
  adding,
}: {
  header: ReactNode;
  groups: Groups;
  hidden: Shipment[];
  empty: ReactNode;
  adding: ReactNode;
}) {
  const { t } = useT();
  const all = [...groups.today, ...groups.onTheWay, ...groups.delivered, ...hidden];
  const [chosen, setChosen] = useState<string | null>(null);
  const focusKey = useShipmentFocus((s) => s.key);
  // A parcel chip in a mail picks one; the card clears the focus once shown, so keep the pick.
  if (focusKey && focusKey !== chosen) setChosen(focusKey);
  const shipment = all.find((each) => shipmentKey(each) === (focusKey ?? chosen)) ?? all[0];
  const [showHidden, setShowHidden] = useState(false);

  useEffect(() => {
    readerBeside = true;
    return () => {
      readerBeside = false;
    };
  }, []);
  const choose = (next: Shipment) => {
    useShipmentFocus.getState().set(null);
    setChosen(shipmentKey(next));
  };
  // The shown parcel's newest mail beside it, where there is room.
  const newest = shipment?.emailIds.at(-1);
  useEffect(() => {
    if (newest && window.matchMedia(WIDE).matches) useUi.getState().selectThread(`m:${newest}`);
  }, [newest]);

  return (
    <div className="flex min-h-0 flex-1 py-2 pr-3 pb-3">
      <section
        aria-label={t("nav.section.shipments")}
        className="flex min-w-0 flex-1 overflow-hidden rounded-[22px] border border-hairline bg-surface"
      >
        <div className="flex w-[22rem] shrink-0 flex-col gap-4 overflow-y-auto border-r border-hairline px-4 pt-4 pb-6">
          {header}
          {empty ?? (
            <>
              <RowGroup title={t("shipments.group.today")} items={groups.today} chosen={shipment} onChoose={choose} />
              <RowGroup
                title={t("shipments.group.onTheWay")}
                items={groups.onTheWay}
                chosen={shipment}
                onChoose={choose}
              />
              <RowGroup
                title={t("shipments.group.delivered")}
                items={groups.delivered}
                chosen={shipment}
                onChoose={choose}
              />
            </>
          )}
          {hidden.length > 0 && (
            <>
              <Button
                size="sm"
                variant="ghost"
                icon={showHidden ? ICONS.hide : ICONS.show}
                className="self-center"
                aria-expanded={showHidden}
                onClick={() => setShowHidden((v) => !v)}
              >
                {t(showHidden ? "shipments.hiddenHide" : "shipments.hiddenShow", { n: hidden.length })}
              </Button>
              {showHidden && (
                <RowGroup title={t("shipments.group.hidden")} items={hidden} chosen={shipment} onChoose={choose} />
              )}
            </>
          )}
        </div>
        <div className="min-w-0 flex-1 overflow-y-auto p-4 xl:max-w-xl xl:border-r xl:border-hairline">
          {shipment && <ShipmentCard key={shipmentKey(shipment)} shipment={shipment} detail />}
        </div>
        <ThreadReader variant="simple" className="hidden min-w-0 flex-1 overflow-hidden xl:flex" />
      </section>
      {adding}
    </div>
  );
}

/** One group of the desktop list: a compact row per parcel. */
function RowGroup({
  title,
  items,
  chosen,
  onChoose,
}: {
  title: string;
  items: Shipment[];
  chosen: Shipment | undefined;
  onChoose: (shipment: Shipment) => void;
}) {
  const { t, i18n } = useT();
  const id = useId();
  if (items.length === 0) return null;
  return (
    <section aria-labelledby={id} className="flex flex-col gap-1">
      <h2 id={id} className="px-2 text-meta font-semibold text-muted">
        {title} <span className="font-normal">({items.length})</span>
      </h2>
      <ul className="flex flex-col gap-1">
        {items.map((shipment) => {
          const active = isActive(shipment);
          const current = chosen != null && shipmentKey(chosen) === shipmentKey(shipment);
          const when =
            active && shipment.expected?.from
              ? whenText({ ...shipment.expected, from: shipment.expected.from }, t, i18n.language)
              : !active
                ? t(`shipments.finished.${shipment.status}`, { date: dayText(finishedAt(shipment), t, i18n.language) })
                : null;
          return (
            <li key={shipmentKey(shipment)}>
              <button
                type="button"
                aria-current={current ? "true" : undefined}
                onClick={() => onChoose(shipment)}
                className={clsx(
                  "flex w-full items-start gap-3 rounded-control px-2 py-2 text-left hover:bg-accent-tint/50 focus-visible:shadow-focus focus-visible:outline-hidden",
                  current && "bg-accent-tint",
                )}
              >
                <span
                  aria-hidden
                  className="grid size-9 shrink-0 place-items-center rounded-control bg-canvas text-muted"
                >
                  <Icon icon={ICONS.parcel} />
                </span>
                <span className="min-w-0 flex-1">
                  <span className="block truncate text-body font-semibold">{cardTitle(shipment, t)}</span>
                  <span className="mt-1 flex min-w-0 items-center gap-2">
                    <StatusTag shipment={shipment} />
                    <span className="truncate text-meta text-muted">
                      {when ?? t(`shipments.carrier.${shipment.carrier}`)}
                    </span>
                  </span>
                </span>
              </button>
            </li>
          );
        })}
      </ul>
    </section>
  );
}

/** The mails of a parcel, newest first, like a small inbox; the open one is marked. */
function ShipmentMails({ shipment }: { shipment: Shipment }) {
  const { t, i18n } = useT();
  const id = useId();
  const open = useUi((s) => s.selectedThreadId);
  const mails = new Map<string, ShipmentEvent>();
  for (const event of shipment.events) if (event.emailId) mails.set(event.emailId, event);
  if (mails.size === 0) return null;
  return (
    <section aria-labelledby={id} className="flex flex-col gap-1">
      <h4 id={id} className="text-meta font-semibold text-muted">
        {t("shipments.mails", { n: mails.size })}
      </h4>
      <ul className="flex flex-col overflow-hidden rounded-control border border-hairline">
        {[...mails].reverse().map(([emailId, event]) => {
          const current = open === `m:${emailId}`;
          return (
            <li key={emailId} className="border-hairline not-last:border-b">
              <button
                type="button"
                aria-current={current ? "true" : undefined}
                onClick={() => openMail(emailId)}
                className={clsx(
                  "flex w-full items-center gap-3 px-3 py-2 text-left hover:bg-accent-tint/50 focus-visible:shadow-focus focus-visible:outline-hidden",
                  current && "bg-accent-tint",
                )}
              >
                <Icon icon={ICONS.mail} size="sm" className="shrink-0 text-muted" />
                <span className="min-w-0 flex-1 truncate text-reading">
                  {event.text || (event.status ? t(`shipments.status.${event.status}`) : t("shipments.toMail"))}
                </span>
                <time dateTime={event.at} className="shrink-0 text-caption text-muted">
                  {new Date(event.at).toLocaleDateString(i18n.language, { day: "numeric", month: "short" })}
                </time>
              </button>
            </li>
          );
        })}
      </ul>
    </section>
  );
}

function Group({ title, items }: { title: string; items: Shipment[] }) {
  const id = useId();
  if (items.length === 0) return null;
  return (
    <section aria-labelledby={id} className="flex flex-col gap-3">
      <h2 id={id} className="text-meta font-semibold text-muted">
        {title} <span className="font-normal">({items.length})</span>
      </h2>
      <ul className="flex flex-col gap-3">
        {items.map((shipment) => (
          <li key={shipmentKey(shipment)}>
            <ShipmentCard shipment={shipment} />
          </li>
        ))}
      </ul>
    </section>
  );
}

function StatusTag({ shipment }: { shipment: Shipment }) {
  const { t } = useT();
  const tone =
    shipment.status === "delivered"
      ? "success"
      : shipment.status === "deliveryFailed" || shipment.status === "returned"
        ? "warning"
        : shipment.status === "cancelled"
          ? "danger"
          : "neutral";
  return <Tag tone={tone}>{t(`shipments.status.${shipment.status}`)}</Tag>;
}

/** Ordered → shipped → on its way → out for delivery → delivered, the current step named. */
function Progress({ shipment }: { shipment: Shipment }) {
  const { t } = useT();
  const step = stepOf(shipment.status);
  const failed = shipment.status === "deliveryFailed";
  return (
    <ol className="grid grid-cols-5 gap-1.5" aria-label={t("shipments.progress")}>
      {STEPS.map((status, index) => {
        const current = index === step;
        return (
          <li key={status} aria-current={current ? "step" : undefined} className="flex min-w-0 flex-col gap-1">
            <span
              aria-hidden
              className={clsx(
                "h-1.5 rounded-full",
                index > step ? "bg-hairline" : current && failed ? "bg-warning" : "bg-success",
              )}
            />
            <span
              className={clsx(
                // On phones the status tag above already names the step; the bars alone fit.
                "text-caption hyphens-auto max-sm:sr-only",
                current ? "font-semibold text-ink" : "text-muted",
              )}
            >
              {current && (shipment.status === "readyForPickup" || failed)
                ? t(`shipments.status.${shipment.status}`)
                : t(`shipments.status.${status}`)}
            </span>
          </li>
        );
      })}
    </ol>
  );
}

function ShipmentCard({ shipment, detail = false }: { shipment: Shipment; detail?: boolean }) {
  const { t, i18n } = useT();
  const locale = i18n.language;
  const actions = useShipmentActions();
  const focusKey = useShipmentFocus((s) => s.key);
  const key = shipmentKey(shipment);
  const ref = useRef<HTMLElement>(null);
  const headingId = useId();
  const [renaming, setRenaming] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const [ignoreSenders, setIgnoreSenders] = useState(false);
  const [merging, setMerging] = useState(false);
  const { data: all = [] } = useShipments();
  const refused = useMergeRefused((s) => s.accounts.includes(shipment.accountId));
  const candidates = refused ? [] : mergeCandidates(shipment, all);
  // Only a server that knows `merged` (0.40.0 and later) remembers "Not a parcel".
  const notParcel = shipment.merged != null;
  const [lookingUp, setLookingUp] = useState(false);
  const active = isActive(shipment);
  const latest = shipment.events.at(-1);
  const marks = markable(shipment.status);

  useEffect(() => {
    if (focusKey !== key || !ref.current) return;
    ref.current.scrollIntoView({ block: "center" });
    ref.current.focus({ preventScroll: true });
    useShipmentFocus.getState().set(null);
  }, [focusKey, key]);

  const sub = [
    t(`shipments.carrier.${shipment.carrier}`),
    shipment.title && shipment.merchant,
    shipment.orderRef && t("shipments.order", { ref: shipment.orderRef }),
  ].filter(Boolean);

  return (
    <article
      ref={ref}
      tabIndex={-1}
      aria-labelledby={headingId}
      className="flex flex-col gap-3 rounded-card border border-hairline bg-surface p-4 focus-visible:shadow-focus focus-visible:outline-hidden"
    >
      <div className="flex flex-wrap items-start gap-x-3 gap-y-2">
        <span aria-hidden className="grid size-10 shrink-0 place-items-center rounded-control bg-canvas text-muted">
          <Icon icon={ICONS.parcel} size="lg" />
        </span>
        <div className="min-w-0 flex-1">
          <h3 id={headingId} className="line-clamp-2 text-body font-semibold break-words">
            {cardTitle(shipment, t)}
          </h3>
          <p className="truncate text-meta text-muted">{sub.join(" · ")}</p>
        </div>
        {/* Phone: own line under the title, so a long status never squeezes the name. */}
        <span className="max-sm:order-last max-sm:basis-full max-sm:pl-[52px]">
          <StatusTag shipment={shipment} />
        </span>
        <Menu
          align="end"
          items={[
            ...(marks.length > 0
              ? [
                  { heading: t("shipments.mark") },
                  ...marks.map((status) => ({
                    label: t(`shipments.status.${status}`),
                    onSelect: () => void actions.mark(shipment, status),
                  })),
                  "separator" as const,
                ]
              : []),
            { label: t("shipments.rename"), icon: ICONS.edit, onSelect: () => setRenaming(true) },
            ...(shipment.hidden
              ? []
              : [{ label: t("shipments.hide"), icon: ICONS.hide, onSelect: () => void actions.hide(shipment) }]),
            ...(candidates.length > 0
              ? [{ label: t("shipments.merge"), icon: ICONS.link, onSelect: () => setMerging(true) }]
              : []),
            "separator",
            {
              label: t(notParcel ? "shipments.notParcel" : "shipments.delete"),
              icon: ICONS.delete,
              danger: true,
              onSelect: () => {
                setIgnoreSenders(false);
                setDeleting(true);
              },
            },
          ]}
          trigger={(menu) => (
            <IconButton
              icon={ICONS.more}
              size="sm"
              label={t("shipments.actions", { name: cardTitle(shipment, t) })}
              onClick={menu.toggle}
              aria-haspopup={menu["aria-haspopup"]}
              aria-expanded={menu["aria-expanded"]}
              aria-controls={menu["aria-controls"]}
            />
          )}
        />
      </div>

      {active && shipment.status !== "readyForPickup" && shipment.expected?.from && (
        <p className="text-reading">
          <span className="text-muted">{t("shipments.expected")}</span>{" "}
          <span className="font-semibold">
            {whenText({ ...shipment.expected, from: shipment.expected.from }, t, locale)}
          </span>
        </p>
      )}
      {!active && (
        <p className="text-meta text-muted">
          {t(`shipments.finished.${shipment.status}`, { date: dayText(finishedAt(shipment), t, locale) })}
        </p>
      )}

      {shipment.status === "returned" || shipment.status === "cancelled" ? null : <Progress shipment={shipment} />}

      {shipment.status === "readyForPickup" && shipment.pickup && (
        <Hint tone="info">
          <p className="font-semibold">
            {t(`shipments.pickup.${shipment.pickup.kind}`, { defaultValue: t("shipments.pickup.parcelShop") })}
            {shipment.pickup.name && `: ${shipment.pickup.name}`}
          </p>
          {shipment.pickup.address && <p>{shipment.pickup.address}</p>}
          {shipment.pickup.until && (
            <p className="font-semibold">
              {t("shipments.pickup.until", {
                date: toDate(shipment.pickup.until).toLocaleDateString(locale, {
                  weekday: "long",
                  day: "numeric",
                  month: "long",
                }),
              })}
            </p>
          )}
        </Hint>
      )}
      {shipment.status === "deliveryFailed" && <Hint tone="warning">{latest?.text || t("shipments.failedHint")}</Hint>}

      {shipment.number && (
        <p className="text-meta text-muted">
          {t("shipments.number")} <span className="selectable font-mono text-ink">{shipment.number}</span>
        </p>
      )}

      {(shipment.lookedUpAt || shipment.lookupError) && (
        <p className="text-caption text-muted">
          {shipment.lookedUpAt && <LookedUp at={shipment.lookedUpAt} />}
          {shipment.lookedUpAt && shipment.lookupError && " · "}
          {shipment.lookupError && t(`shipments.lookupError.${shipment.lookupError}`)}
        </p>
      )}

      <div className="flex flex-wrap items-center gap-2 empty:hidden">
        {shipment.trackingUrl && (
          <Button
            size="sm"
            variant="secondary"
            icon={ICONS.openExternal}
            onClick={() => void openExternal(shipment.trackingUrl!)}
          >
            {t("shipments.track")}
            <span className="sr-only">{t("shipments.inBrowser")}</span>
          </Button>
        )}
        {shipment.shopTrackingUrl && (
          <Button
            size="sm"
            variant="secondary"
            icon={ICONS.openExternal}
            // The shop's link comes from a mail: the reader's link check applies.
            onClick={() => requestOpenLink(shipment.shopTrackingUrl!, shipment.shopTrackingUrl!)}
          >
            {t("shipments.trackAtShop")}
            <span className="sr-only">{t("shipments.inBrowser")}</span>
          </Button>
        )}
        {shipment.refreshable && (
          <Button
            size="sm"
            icon={ICONS.refresh}
            busy={lookingUp}
            onClick={() => {
              setLookingUp(true);
              void actions.lookUp(shipment).finally(() => setLookingUp(false));
            }}
          >
            {t("shipments.lookUp")}
          </Button>
        )}
        {shipment.hidden && (
          <Button size="sm" icon={ICONS.show} onClick={() => void actions.unhide(shipment)}>
            {t("shipments.unhide")}
          </Button>
        )}
      </div>

      <ShipmentReceipts receipts={shipment.receipts} />

      <ShipmentMails shipment={shipment} />

      {shipment.events.length > 0 && (
        <details className="group text-meta" open={detail || undefined}>
          <summary className="flex cursor-pointer list-none items-center gap-2 rounded-control font-semibold text-muted hover:text-ink [&::-webkit-details-marker]:hidden">
            <Icon icon={ICONS.next} size="sm" className="shrink-0 transition-transform group-open:rotate-90" />
            {t("shipments.history", { n: shipment.events.length })}
          </summary>
          <ol className="mt-2 flex flex-col gap-2 border-l border-hairline pl-3">
            {[...shipment.events].reverse().map((event, index) => (
              <li key={`${event.at}-${index}`}>
                <p className="text-ink">
                  {event.text || (event.status ? t(`shipments.status.${event.status}`) : "")}
                  {event.location && <span className="text-muted"> · {event.location}</span>}
                </p>
                <p className="text-caption text-muted">
                  <time dateTime={event.at}>
                    {new Date(event.at).toLocaleString(locale, { dateStyle: "medium", timeStyle: "short" })}
                  </time>{" "}
                  · {sourceText(event, t)}
                  {event.emailId && (event.source === "mail" || event.source === "ai") && (
                    <>
                      {" · "}
                      <button
                        type="button"
                        className="rounded-control underline hover:text-ink focus-visible:shadow-focus focus-visible:outline-hidden"
                        onClick={() => openMail(event.emailId!)}
                      >
                        {t("shipments.openMail")}
                      </button>
                    </>
                  )}
                </p>
              </li>
            ))}
          </ol>
        </details>
      )}

      {shipment.merged && shipment.merged.length > 0 && (
        <section className="text-meta" aria-label={t("shipments.merged")}>
          <p className="font-semibold text-muted">{t("shipments.merged")}</p>
          <ul className="mt-1 flex flex-col gap-1.5 border-l border-hairline pl-3">
            {shipment.merged.map((part) => {
              const name = [t(`shipments.carrier.${part.carrier}`), part.number].filter(Boolean).join(" ");
              const extra = [part.merchant, part.orderRef && t("shipments.order", { ref: part.orderRef })].filter(
                Boolean,
              );
              return (
                <li key={part.id} className="flex flex-wrap items-center gap-x-2 gap-y-1">
                  <span className="min-w-0 flex-1 basis-56 break-words">
                    <span className="block">
                      {t(`shipments.carrier.${part.carrier}`)}{" "}
                      {part.number &&
                        (part.trackingUrl ? (
                          <button
                            type="button"
                            className="selectable rounded-control font-mono underline hover:text-ink focus-visible:shadow-focus focus-visible:outline-hidden"
                            onClick={() => void openExternal(part.trackingUrl!)}
                          >
                            {part.number}
                            <span className="sr-only"> {t("shipments.inBrowser")}</span>
                          </button>
                        ) : (
                          <span className="selectable font-mono">{part.number}</span>
                        ))}
                    </span>
                    {extra.length > 0 && <span className="block text-caption text-muted">{extra.join(" · ")}</span>}
                  </span>
                  <Button
                    size="sm"
                    variant="ghost"
                    aria-label={t("shipments.unmergeLabel", { name })}
                    onClick={() => void actions.unmerge(shipment, part.id)}
                  >
                    {t("shipments.unmerge")}
                  </Button>
                </li>
              );
            })}
          </ul>
        </section>
      )}

      {renaming && <RenameShipment shipment={shipment} onClose={() => setRenaming(false)} />}
      <Dialog
        open={deleting}
        onClose={() => setDeleting(false)}
        title={t(notParcel ? "shipments.notParcelTitle" : "shipments.deleteTitle")}
        width="sm"
        tone="warning"
        footer={
          <>
            <Button variant="ghost" onClick={() => setDeleting(false)}>
              {t("common.cancel")}
            </Button>
            <Button
              variant="danger"
              onClick={() => {
                setDeleting(false);
                void actions.remove(shipment, notParcel, notParcel && ignoreSenders);
              }}
            >
              {t(notParcel ? "shipments.notParcel" : "shipments.delete")}
            </Button>
          </>
        }
      >
        <div className="px-6 pt-1 pb-5">
          <p className="text-reading">
            {t(notParcel ? "shipments.notParcelBody" : "shipments.deleteBody", { name: cardTitle(shipment, t) })}
          </p>
          {notParcel && (
            <label className="mt-3 flex gap-2 text-reading">
              <input
                type="checkbox"
                className="mt-1 size-4 shrink-0"
                checked={ignoreSenders}
                onChange={(event) => setIgnoreSenders(event.target.checked)}
              />
              {t("shipments.ignoreSenders")}
            </label>
          )}
        </div>
      </Dialog>
      <Dialog
        open={merging}
        onClose={() => setMerging(false)}
        title={t("shipments.mergeTitle")}
        width="sm"
        footer={
          <Button variant="ghost" onClick={() => setMerging(false)}>
            {t("common.cancel")}
          </Button>
        }
      >
        <div className="px-6 pt-1 pb-5">
          <p className="text-reading text-muted">{t("shipments.mergeBody", { name: cardTitle(shipment, t) })}</p>
          <ul className="mt-3 flex flex-col gap-1">
            {candidates.map((other) => (
              <li key={other.id}>
                <button
                  type="button"
                  className="w-full rounded-control px-3 py-2 text-left hover:bg-elevated focus-visible:shadow-focus focus-visible:outline-hidden"
                  onClick={() => {
                    setMerging(false);
                    void actions.merge(shipment, other);
                  }}
                >
                  <span className="block truncate font-semibold">{cardTitle(other, t)}</span>
                  <span className="block truncate text-meta text-muted">
                    {[t(`shipments.carrier.${other.carrier}`), other.number].filter(Boolean).join(" · ")}
                  </span>
                </button>
              </li>
            ))}
          </ul>
        </div>
      </Dialog>
    </article>
  );
}

/** "Last checked 5 min ago", kept up to date. */
function LookedUp({ at }: { at: string }) {
  const { t, i18n } = useT();
  const now = useNow(true, 30_000);
  return <time dateTime={at}>{t("shipments.lookedUp", { when: sinceText(Date.parse(at), now, i18n.language) })}</time>;
}

function RenameShipment({ shipment, onClose }: { shipment: Shipment; onClose: () => void }) {
  const { t } = useT();
  const actions = useShipmentActions();
  const [title, setTitle] = useState(shipment.title ?? "");
  const [busy, setBusy] = useState(false);
  const formId = useId();
  const submit = async (event: FormEvent) => {
    event.preventDefault();
    setBusy(true);
    if (await actions.rename(shipment, title.trim() || null)) onClose();
    setBusy(false);
  };
  return (
    <Dialog
      open
      onClose={onClose}
      title={t("shipments.rename")}
      width="sm"
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            {t("common.cancel")}
          </Button>
          <Button variant="primary" type="submit" form={formId} busy={busy}>
            {t("common.save")}
          </Button>
        </>
      }
    >
      <form id={formId} className="px-6 pt-1 pb-5" onSubmit={(event) => void submit(event)}>
        <Field label={t("shipments.name")} hint={t("shipments.nameHint")}>
          {(id, describedBy) => (
            <TextInput
              id={id}
              aria-describedby={describedBy}
              value={title}
              maxLength={200}
              autoFocus
              placeholder={shipment.merchant ?? ""}
              onChange={(event) => setTitle(event.target.value)}
            />
          )}
        </Field>
      </form>
    </Dialog>
  );
}

function AddShipment({ open, onClose }: { open: boolean; onClose: () => void }) {
  const { t } = useT();
  const actions = useShipmentActions();
  // Shared mailboxes keep no parcels of their own.
  const accounts = useVisibleAccounts().accounts.filter((account) => !account.parentId);
  const [chosen, setChosen] = useState<string | null>(null);
  const accountId = chosen && accounts.some((a) => a.id === chosen) ? chosen : accounts[0]?.id;
  const [carrier, setCarrier] = useState<ShipmentCarrier>("dhl");
  const [number, setNumber] = useState("");
  const [title, setTitle] = useState("");
  const [busy, setBusy] = useState(false);
  const [missing, setMissing] = useState(false);
  const formId = useId();
  const close = () => {
    setNumber("");
    setTitle("");
    setMissing(false);
    onClose();
  };
  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (!number.trim()) {
      setMissing(true);
      return;
    }
    if (!accountId) return;
    setBusy(true);
    if (await actions.add({ accountId, carrier, number, title })) close();
    setBusy(false);
  };
  return (
    <Dialog
      open={open}
      onClose={close}
      title={t("shipments.add")}
      width="sm"
      footer={
        <>
          <Button variant="ghost" onClick={close}>
            {t("common.cancel")}
          </Button>
          <Button variant="primary" type="submit" form={formId} busy={busy}>
            {t("shipments.addButton")}
          </Button>
        </>
      }
    >
      <form
        id={formId}
        className="flex flex-col gap-4 px-6 pt-1 pb-5"
        onSubmit={(event) => void submit(event)}
        noValidate
      >
        {accounts.length > 1 && (
          <Field label={t("shipments.account")}>
            {(id) => (
              <Select id={id} value={accountId} onChange={(event) => setChosen(event.target.value)}>
                {accounts.map((account) => (
                  <option key={account.id} value={account.id}>
                    {accountLabel(account)}
                  </option>
                ))}
              </Select>
            )}
          </Field>
        )}
        <Field label={t("shipments.carrierLabel")}>
          {(id) => (
            <Select id={id} value={carrier} onChange={(event) => setCarrier(event.target.value as ShipmentCarrier)}>
              {CARRIERS.map((value) => (
                <option key={value} value={value}>
                  {t(`shipments.carrier.${value}`)}
                </option>
              ))}
            </Select>
          )}
        </Field>
        <Field label={t("shipments.number")} error={missing ? t("shipments.numberMissing") : undefined}>
          {(id, describedBy) => (
            <TextInput
              id={id}
              aria-describedby={describedBy}
              aria-invalid={missing || undefined}
              required
              value={number}
              maxLength={64}
              autoComplete="off"
              spellCheck={false}
              onChange={(event) => {
                setNumber(event.target.value);
                setMissing(false);
              }}
            />
          )}
        </Field>
        <Field label={t("shipments.nameOptional")}>
          {(id) => (
            <TextInput id={id} value={title} maxLength={200} onChange={(event) => setTitle(event.target.value)} />
          )}
        </Field>
      </form>
    </Dialog>
  );
}
