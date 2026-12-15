import { Button, Icon, ICONS, type IconProps } from "@uwusuite/design";
import type { ReactNode } from "react";
import { backend } from "@/backend/backend";
import { entryInput, type PrmApi, type PrmSuggestion } from "@/backend/prmChannels";
import type { ContactEntry, ContactEntryInput, ContactRecord, Money } from "@/backend/types";
import { useT } from "@/i18n";
import { formatMoney } from "../prm";
import { useContactEntries } from "../usePrmData";
import { usePrm2Run } from "./usePrm2";

type Debt = Extract<ContactEntry, { kind: "debt" }>;

/** Amounts as ten-thousandths, so the rest after a part payment has no float errors. */
const units = (amount: string) => {
  const [whole = "0", fraction = ""] = amount.split(".");
  return Number(whole) * 10_000 + Number(fraction.padEnd(4, "0").slice(0, 4));
};
const fromUnits = (value: number) => {
  const text = (value / 10_000).toFixed(4).replace(/0+$/, "").replace(/\.$/, "");
  return text.includes(".") && text.split(".")[1]!.length === 1 ? `${text}0` : text;
};

export interface PaymentPayload {
  direction: "sent" | "received";
  amount: Money;
  counterparty: string | null;
  note: string | null;
  debtIds: string[];
}

export function paymentOf(suggestion: PrmSuggestion): PaymentPayload | null {
  const p = suggestion.payload;
  const amount = p.amount as Money | undefined;
  if (!amount || typeof amount.amount !== "string" || typeof amount.currency !== "string") return null;
  return {
    direction: p.direction === "sent" ? "sent" : "received",
    amount,
    counterparty: typeof p.counterparty === "string" ? p.counterparty : null,
    note: typeof p.note === "string" ? p.note : null,
    debtIds: Array.isArray(p.debtIds) ? p.debtIds.filter((id): id is string => typeof id === "string") : [],
  };
}

/**
 * The open debt a payment belongs to (§10): money sent settles what I owe, money received what
 * I'm owed; the server's matches first, then the exact amount, then the oldest.
 */
export function matchDebt(payment: PaymentPayload, entries: ContactEntry[]): Debt | null {
  const direction = payment.direction === "sent" ? "iOwe" : "owesMe";
  const open = entries
    .filter((entry): entry is Debt => entry.kind === "debt" && !entry.settled && entry.direction === direction)
    .filter((debt) => debt.amount.currency === payment.amount.currency)
    .sort((a, b) => (a.date ?? "").localeCompare(b.date ?? ""));
  return (
    open.find((debt) => payment.debtIds.includes(debt.id)) ??
    open.find((debt) => units(debt.amount.amount) === units(payment.amount.amount)) ??
    open[0] ??
    null
  );
}

/** What a part payment leaves of a debt; null when it pays it all (or more). */
export function restAfter(debt: Pick<Debt, "amount">, paid: Money): Money | null {
  const rest = units(debt.amount.amount) - units(paid.amount);
  return rest > 0 ? { amount: fromUnits(rest), currency: debt.amount.currency } : null;
}

/** An entry a suggestion carries (`payload.entry`), as the app writes it; null when unknown. */
export const entryOf = entryInput;

const KIND_ICONS: Partial<Record<string, IconProps["icon"]>> = {
  payment: ICONS.receipt,
  rhythm: ICONS.repeat,
  fact: ICONS.note,
  lifeEvent: ICONS.celebration,
  task: ICONS.done,
  gift: ICONS.celebration,
  askAbout: ICONS.help,
  chatImported: ICONS.import,
};

/** The kinds Heute and the profile show as a row; the others have their own place. */
export const ROW_KINDS = new Set([
  "payment",
  "rhythm",
  "fact",
  "lifeEvent",
  "task",
  "gift",
  "askAbout",
  "chatImported",
]);

/**
 * One suggestion with its buttons. Nothing happens on its own: the person accepts (the app does
 * what it says, then marks it accepted), dismisses it, or says "don't suggest again".
 */
export function SuggestionRow({
  api,
  suggestion,
  contact,
}: {
  api: PrmApi;
  suggestion: PrmSuggestion;
  contact: ContactRecord | null;
}) {
  const { t } = useT();
  const run = usePrm2Run();
  const name = contact?.displayName || t("contacts.nameless");
  const decide = (state: "accepted" | "dismissed" | "never", work?: () => Promise<unknown>, done?: string) =>
    run(async () => {
      await work?.();
      await api.decide(suggestion.id, state);
    }, done);
  const dismiss = (
    <Button size="sm" variant="ghost" onClick={() => void decide("dismissed")}>
      {t("prm2.suggest.dismiss")}
    </Button>
  );

  let title: string;
  let detail: string | null = null;
  let actions: ReactNode;
  if (suggestion.kind === "payment" && contact) {
    return <PaymentRow api={api} suggestion={suggestion} contact={contact} />;
  } else if (suggestion.kind === "rhythm") {
    const days = Number(suggestion.payload.days);
    const weeks = Math.round(days / 7);
    title = t("prm2.suggest.rhythm", { name, count: weeks });
    detail = t("prm2.suggest.rhythmDetail");
    actions = (
      <>
        <Button
          size="sm"
          variant="primary"
          disabled={!contact || !(days > 0)}
          onClick={() =>
            void decide(
              "accepted",
              () => backend().updateContactPrivate(contact!.id, { stayInTouchDays: days }),
              "prm2.toast.rhythm",
            )
          }
        >
          {t("prm2.suggest.yes")}
        </Button>
        {dismiss}
        <Button size="sm" variant="ghost" onClick={() => void decide("never")}>
          {t("prm2.suggest.never")}
        </Button>
      </>
    );
  } else if (suggestion.kind === "chatImported") {
    const entries = (Array.isArray(suggestion.payload.entries) ? suggestion.payload.entries : [])
      .map(entryOf)
      .filter((entry): entry is ContactEntryInput => entry !== null);
    title = t("prm2.suggest.imported", { count: entries.length });
    actions = (
      <>
        <Button
          size="sm"
          variant="primary"
          disabled={entries.length === 0}
          onClick={() =>
            void decide(
              "accepted",
              async () => {
                for (const entry of entries) await backend().createContactEntry(entry);
              },
              "prm.toast.saved",
            )
          }
        >
          {t("prm2.suggest.takeAll")}
        </Button>
        {dismiss}
      </>
    );
  } else {
    const entry = entryOf(suggestion.payload.entry);
    title = entry
      ? `${t(`prm2.suggest.kind.${suggestion.kind}`, { defaultValue: "" }) || t(`prm.kind.${entry.kind}`)}: ${entry.title ?? entry.text ?? ""}`
      : t("prm2.suggest.unknown");
    detail = typeof suggestion.payload.reason === "string" ? suggestion.payload.reason : null;
    actions = (
      <>
        <Button
          size="sm"
          variant="primary"
          disabled={!entry}
          onClick={() => void decide("accepted", () => backend().createContactEntry(entry!), "prm.toast.saved")}
        >
          {t("prm2.suggest.take")}
        </Button>
        {dismiss}
      </>
    );
  }

  return (
    <Row icon={KIND_ICONS[suggestion.kind] ?? ICONS.ai} title={title} detail={detail} ai={suggestion.source === "ai"}>
      {actions}
    </Row>
  );
}

function Row({
  icon,
  title,
  detail,
  ai,
  children,
}: {
  icon: IconProps["icon"];
  title: string;
  detail: string | null;
  ai: boolean;
  children: ReactNode;
}) {
  const { t } = useT();
  return (
    <li className="flex flex-wrap items-start gap-3 py-3">
      <span className="flex size-10 shrink-0 items-center justify-center rounded-xl bg-canvas text-muted" aria-hidden>
        <Icon icon={icon} size="md" />
      </span>
      <div className="flex min-w-[180px] flex-1 flex-col gap-0.5">
        <p className="text-body font-semibold break-words">{title}</p>
        {detail && <p className="text-meta break-words text-muted">{detail}</p>}
        {ai && (
          <p className="flex items-center gap-1 text-meta text-muted">
            <Icon icon={ICONS.ai} size="xs" />
            {t("prm2.suggest.byAi")}
          </p>
        )}
      </div>
      <div className="flex flex-wrap items-center gap-1.5">{children}</div>
    </li>
  );
}

/** A payment notice: tick off the matching debt, take a part off it, or write it down as new. */
function PaymentRow({ api, suggestion, contact }: { api: PrmApi; suggestion: PrmSuggestion; contact: ContactRecord }) {
  const { t, i18n } = useT();
  const run = usePrm2Run();
  const { data: entries = [] } = useContactEntries(contact.id);
  const payment = paymentOf(suggestion);
  if (!payment) return null;
  const debt = matchDebt(payment, entries);
  const name = contact.displayName || t("contacts.nameless");
  const amount = formatMoney(payment.amount, i18n.language);
  const rest = debt ? restAfter(debt, payment.amount) : null;
  const decide = (work: () => Promise<unknown>, state: "accepted" | "dismissed" = "accepted") =>
    run(
      async () => {
        await work();
        await api.decide(suggestion.id, state);
      },
      state === "accepted" ? "prm.toast.saved" : undefined,
    );

  const detail = [
    payment.note && `„${payment.note}“`,
    debt
      ? rest
        ? t("prm2.suggest.payRest", {
            debt: debt.title ?? "",
            rest: formatMoney(rest, i18n.language),
          })
        : t("prm2.suggest.payMatches", { debt: debt.title ?? "" })
      : t("prm2.suggest.payNoDebt"),
  ]
    .filter(Boolean)
    .join(" · ");

  return (
    <Row
      icon={payment.direction === "sent" ? ICONS.upload : ICONS.download}
      title={
        payment.direction === "sent"
          ? t("prm2.suggest.paySent", { name, amount })
          : t("prm2.suggest.payReceived", { name, amount })
      }
      detail={detail}
      ai={false}
    >
      {debt && !rest && (
        <Button
          size="sm"
          variant="primary"
          onClick={() => void decide(() => backend().updateContactEntry(debt, { ...debt, settled: true }))}
        >
          {t("prm2.suggest.settle")}
        </Button>
      )}
      {debt && rest && (
        <Button
          size="sm"
          variant="primary"
          onClick={() =>
            void decide(() =>
              backend().updateContactEntry(debt, {
                ...debt,
                amount: rest,
                text: [debt.text, t("prm2.suggest.partNote", { amount })].filter(Boolean).join("\n"),
              }),
            )
          }
        >
          {t("prm2.suggest.subtract")}
        </Button>
      )}
      {!debt && (
        <Button
          size="sm"
          variant="primary"
          onClick={() =>
            void decide(() =>
              backend().createContactEntry({
                kind: "debt",
                contactIds: [contact.id],
                title: payment.note,
                text: null,
                date: suggestion.createdAt.slice(0, 10) || null,
                // Money I sent without a debt is a loan: now they owe me; money I got, I owe.
                direction: payment.direction === "sent" ? "owesMe" : "iOwe",
                amount: payment.amount,
                settled: false,
              }),
            )
          }
        >
          {t("prm2.suggest.newDebt")}
        </Button>
      )}
      <Button size="sm" variant="ghost" onClick={() => void decide(async () => {}, "dismissed")}>
        {t("prm2.suggest.dismiss")}
      </Button>
    </Row>
  );
}
