import { describe, expect, it } from "vitest";
import type { DomainReport, ReportAccount, ReportSource } from "@/backend/types";
import { useUi } from "@/state/ui";
import {
  aligned,
  dmarcOf,
  promptAccount,
  reasonsFor,
  reportsAvailable,
  sortDomains,
  sortSources,
  summarize,
} from "./reports";

const account = (patch: Partial<ReportAccount>): ReportAccount => ({
  accountId: "a",
  separate: null,
  recent: 0,
  share: 0,
  inboxFolderId: "a:inbox",
  ...patch,
});

const source = (patch: Partial<ReportSource>): ReportSource => ({
  ip: "192.0.2.1",
  messages: 10,
  passed: 10,
  dkim: "pass",
  spf: "pass",
  disposition: "none",
  headerFrom: ["example.com"],
  envelopeFrom: ["example.com"],
  dkimDomains: ["example.com"],
  reporters: ["Example"],
  ...patch,
});

const domain = (patch: Partial<DomainReport>): DomainReport => ({
  domain: "example.com",
  policy: null,
  messages: 1000,
  passed: 1000,
  dkimPassed: 1000,
  spfPassed: 1000,
  quarantined: 0,
  rejected: 0,
  reporters: [],
  sources: [],
  daily: [],
  tls: null,
  forensic: [],
  lastReport: null,
  messageIds: [],
  ...patch,
});

describe("the question per mailbox", () => {
  it("asks about a mailbox not asked yet with at least three reports", () => {
    expect(promptAccount([account({ recent: 2 }), account({ accountId: "b", recent: 3 })])?.accountId).toBe("b");
  });
  it("doesn't ask again once answered", () => {
    expect(promptAccount([account({ recent: 9, separate: false })])).toBeNull();
    expect(promptAccount([account({ recent: 9, separate: true })])).toBeNull();
    expect(promptAccount(undefined)).toBeNull();
  });
  it("shows the overview once a mailbox collects its reports", () => {
    expect(reportsAvailable(undefined)).toBeUndefined();
    expect(reportsAvailable([account({ separate: false })])).toBe(false);
    expect(reportsAvailable([account({ separate: false }), account({ separate: true })])).toBe(true);
  });
});

describe("the verdict per domain", () => {
  it("is good when everything passed", () => {
    expect(summarize(domain({})).verdict).toBe("good");
  });
  it("is minor for a few failures, bad from 2 %", () => {
    const few = summarize(domain({ passed: 995, sources: [source({ passed: 5 })] }));
    expect(few).toMatchObject({ verdict: "minor", failed: 5, failingSources: 1 });
    expect(summarize(domain({ passed: 980 })).verdict).toBe("bad");
  });
  it("counts TLS failures and failure reports", () => {
    expect(summarize(domain({ tls: { successful: 99, failed: 1, failures: [], reporters: [] } })).verdict).toBe(
      "minor",
    );
    expect(summarize(domain({ tls: { successful: 10, failed: 10, failures: [], reporters: [] } })).verdict).toBe("bad");
    const forensic = [{ date: "", sourceIp: null, from: null, subject: null, authFailure: null, messageId: "m" }];
    expect(summarize(domain({ forensic })).verdict).toBe("minor");
  });
  it("is empty without any data", () => {
    expect(summarize(domain({ messages: 0, passed: 0 }))).toMatchObject({ verdict: "empty", rate: null });
  });
  it("puts the domains that need something first", () => {
    const sorted = sortDomains([
      domain({ domain: "fine.example.com", messages: 5000, passed: 5000 }),
      domain({ domain: "bad.example.com", passed: 900 }),
      domain({ domain: "minor.example.com", passed: 999 }),
    ]);
    expect(sorted.map((d) => d.domain)).toEqual(["bad.example.com", "minor.example.com", "fine.example.com"]);
  });
});

describe("the sources", () => {
  it("sort failures first, then by mail", () => {
    const sorted = sortSources([
      source({ ip: "192.0.2.1", messages: 900, passed: 900 }),
      source({ ip: "192.0.2.2", messages: 10, passed: 5 }),
      source({ ip: "192.0.2.3", messages: 50, passed: 0 }),
    ]);
    expect(sorted.map((s) => s.ip)).toEqual(["192.0.2.3", "192.0.2.2", "192.0.2.1"]);
  });
  it("say pass, fail or mixed for DMARC", () => {
    expect(dmarcOf({ messages: 4, passed: 4 })).toBe("pass");
    expect(dmarcOf({ messages: 4, passed: 0 })).toBe("fail");
    expect(dmarcOf({ messages: 4, passed: 1 })).toBe("mixed");
  });
  it("align relaxed by organizational domain", () => {
    expect(aligned("mail.example.com", "Example.com.")).toBe(true);
    expect(aligned("example.net", "example.com")).toBe(false);
  });
  it("explain why a source fails", () => {
    expect(reasonsFor(source({}))).toEqual([]);
    expect(
      reasonsFor(
        source({
          passed: 0,
          dkim: "fail",
          spf: "fail",
          dkimDomains: ["mailer.example.net"],
          envelopeFrom: ["bounces.example.net"],
        }),
      ),
    ).toEqual([
      { kind: "dkimForeign", domain: "mailer.example.net" },
      { kind: "spfForeign", domain: "bounces.example.net" },
    ]);
    expect(reasonsFor(source({ passed: 0, dkim: "fail", spf: "fail", dkimDomains: [] }))).toEqual([
      { kind: "noDkim" },
      { kind: "spfFail" },
    ]);
    expect(reasonsFor(source({ passed: 3, dkim: "mixed", spf: "pass" }))).toEqual([{ kind: "dkimFail" }]);
  });
});

describe("showing reports in the list", () => {
  it("ends with another view or section, stays when going back to the mail", () => {
    const ui = useUi.getState();
    ui.openWithReports({ kind: "folder", accountId: "a", folderId: "a:inbox" });
    expect(useUi.getState()).toMatchObject({ showReports: true, section: "mail" });
    useUi.getState().setSection("mail");
    expect(useUi.getState().showReports).toBe(true);
    useUi.getState().setView({ kind: "unified", role: "inbox" });
    expect(useUi.getState().showReports).toBe(false);
    useUi.getState().openWithReports({ kind: "folder", accountId: "a", folderId: "a:inbox" });
    useUi.getState().setSection("calendar");
    expect(useUi.getState().showReports).toBe(false);
  });
});
