import { describe, expect, it } from "vitest";
import type { DomainReport } from "@/backend/types";
import { digestLines, nextDigest } from "./reportDigest";

const at = (text: string) => new Date(text).getTime();

describe("nextDigest", () => {
  it("is the next morning at 8 for daily", () => {
    expect(nextDigest("daily", at("2026-12-11T07:00:00"))).toBe(at("2026-12-11T08:00:00"));
    expect(nextDigest("daily", at("2026-12-11T08:00:00"))).toBe(at("2026-12-12T08:00:00"));
  });
  it("is the next Monday at 8 for weekly", () => {
    // 11.12.2026 is a Friday.
    expect(nextDigest("weekly", at("2026-12-11T13:00:00"))).toBe(at("2026-12-14T08:00:00"));
    expect(nextDigest("weekly", at("2026-12-14T08:00:00"))).toBe(at("2026-12-21T08:00:00"));
    expect(nextDigest("weekly", at("2026-12-14T07:59:00"))).toBe(at("2026-12-14T08:00:00"));
  });
});

const domain = (patch: Partial<DomainReport>): DomainReport => ({
  domain: "example.com",
  policy: null,
  messages: 0,
  passed: 0,
  dkimPassed: 0,
  spfPassed: 0,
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

describe("digestLines", () => {
  it("puts the domain with failures first and leaves out ones without data", () => {
    const lines = digestLines({
      days: 7,
      pending: 0,
      unreadable: 0,
      domains: [
        domain({ domain: "example.org", messages: 100, passed: 100 }),
        domain({ domain: "example.net" }),
        domain({
          domain: "example.com",
          messages: 100,
          passed: 90,
          sources: [
            {
              ip: "192.0.2.1",
              messages: 10,
              passed: 0,
              dkim: "fail",
              spf: "fail",
              disposition: "none",
              headerFrom: [],
              envelopeFrom: [],
              dkimDomains: [],
              reporters: [],
            },
          ],
        }),
      ],
    });
    expect(lines?.map((line) => [line.domain, line.rate, line.failingSources])).toEqual([
      ["example.com", 0.9, 1],
      ["example.org", 1, 0],
    ]);
  });
  it("leaves out domains that aren't host names: they come from strangers' mail", () => {
    const seen = (name: string) => domain({ domain: name, messages: 1, passed: 1 });
    const lines = digestLines({
      days: 7,
      pending: 0,
      unreadable: 0,
      domains: [seen("mail.example.org"), seen("free text, not a domain"), seen("localhost"), seen("a..example")],
    });
    expect(lines?.map((line) => line.domain)).toEqual(["mail.example.org"]);
  });
  it("is null when no reports came", () => {
    expect(digestLines({ days: 7, pending: 0, unreadable: 0, domains: [domain({})] })).toBeNull();
  });
});
