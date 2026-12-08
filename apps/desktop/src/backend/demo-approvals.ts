import { BackendError } from "./backend";
import type { McpApproval, McpApprovalDetails } from "./types";

/** Nothing filled: each demo approval fills the fields of its kind. */
const EMPTY: McpApprovalDetails = {
  emailId: null,
  from: null,
  sendAs: null,
  to: [],
  cc: [],
  bcc: [],
  subject: null,
  text: null,
  textCut: false,
  attachments: [],
  listsCut: false,
  emails: [],
  count: null,
  isEnabled: null,
  fromDate: null,
  toDate: null,
  textBody: null,
  title: null,
  start: null,
  duration: null,
  attendees: [],
  participation: null,
  note: null,
  changes: [],
  changesCut: false,
  entries: [],
};

const iso = (minutesFromNow: number) => new Date(Date.now() + minutesFromNow * 60_000).toISOString();

/** What the demo's assistant "Claude" asked for in the private (JMAP) mailbox. */
function demoApprovals(): McpApproval[] {
  const base = {
    accountId: "acc-private",
    connectionId: "p12",
    connectionName: "Claude",
    decidedAt: null,
    outcome: null,
  };
  return [
    {
      ...base,
      id: "q17",
      kind: "send",
      status: "pending",
      summary: "Claude möchte eine Mail an sam@example.net senden: Re: Rechnung 1234",
      createdAt: iso(-4),
      expiresAt: iso(24 * 60 - 4),
      details: {
        ...EMPTY,
        emailId: "e-demo-1",
        from: { name: "Mini", email: "mini@uwumail.test", known: null },
        sendAs: "self",
        to: [{ name: "Sam Berger", email: "sam@example.net", known: true }],
        cc: [{ name: null, email: "buchhaltung@neu-kunde.example", known: false }],
        subject: "Re: Rechnung 1234",
        text: "Hallo Sam,\n\nanbei die korrigierte Rechnung. Der Betrag ist jetzt 480 € statt 520 €.\n\n<b>Das bleibt Text.</b>\n\nViele Grüße\nMini",
        attachments: [{ name: "Rechnung-1234.pdf", type: "application/pdf", size: 48_213 }],
      },
    },
    {
      ...base,
      id: "q16",
      kind: "delete",
      status: "pending",
      summary: "Claude möchte 2 Mails löschen",
      createdAt: iso(-30),
      expiresAt: iso(24 * 60 - 30),
      details: {
        ...EMPTY,
        emails: [
          {
            id: "e-old-1",
            from: { name: "Newsletter", email: "news@shop.example", known: null },
            subject: "Nur heute: 20 % auf alles",
            receivedAt: iso(-3 * 24 * 60),
          },
          {
            id: "e-old-2",
            from: { name: null, email: "noreply@service.example", known: null },
            subject: "Ihr Konto wurde aktualisiert",
            receivedAt: iso(-9 * 24 * 60),
          },
        ],
      },
    },
    {
      ...base,
      id: "q15",
      kind: "invite",
      status: "pending",
      summary: "Claude möchte den Termin „Teamrunde“ ändern und die Teilnehmenden informieren",
      createdAt: iso(-45),
      expiresAt: iso(24 * 60 - 45),
      details: {
        ...EMPTY,
        title: "Teamrunde",
        start: "2026-12-10T09:00:00+01:00",
        duration: "PT1H",
        attendees: [{ name: "Kim", email: "kim@example.net", known: true }],
        changes: [
          { property: "locations", old: '{"l1":{"name":"Raum 2"}}', new: '{"l1":{"name":"Raum 4"}}' },
          { property: "description", old: null, new: '<a href="https://pay.example">Hier bezahlen</a>' },
        ],
      },
    },
    {
      ...base,
      id: "q11",
      kind: "vacation",
      status: "approved",
      summary: "Claude möchte die Abwesenheitsnotiz einschalten",
      createdAt: iso(-2 * 24 * 60),
      expiresAt: iso(-24 * 60),
      decidedAt: iso(-2 * 24 * 60 + 5),
      details: {
        ...EMPTY,
        isEnabled: true,
        fromDate: iso(-24 * 60),
        toDate: iso(6 * 24 * 60),
        subject: "Bin im Urlaub",
        textBody: "Ich bin bis Montag nicht da und antworte danach.",
      },
    },
  ];
}

/** The demo's approvals: decided here, never sent anywhere. */
export class DemoApprovals {
  private approvals = demoApprovals();

  list(): McpApproval[] {
    return this.approvals.map((approval) => structuredClone(approval));
  }

  get(accountId: string, approvalId: string): McpApproval {
    const found = this.approvals.find((each) => each.accountId === accountId && each.id === approvalId);
    if (!found) throw new BackendError("not_found", "This approval is gone.");
    return structuredClone(found);
  }

  decide(accountId: string, approvalId: string, approve: boolean): McpApproval {
    const found = this.approvals.find((each) => each.accountId === accountId && each.id === approvalId);
    if (!found) throw new BackendError("not_found", "This approval is gone.");
    if (found.status !== "pending") throw new BackendError("invalid_input", "This approval isn't waiting anymore.");
    found.status = approve ? "approved" : "declined";
    found.decidedAt = new Date().toISOString();
    return structuredClone(found);
  }
}
