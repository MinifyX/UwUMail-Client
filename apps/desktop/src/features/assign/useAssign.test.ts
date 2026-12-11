import { describe, expect, it } from "vitest";
import { keepsMarks } from "./useAssign";

describe("keepsMarks", () => {
  it("offers marks in Microsoft 365 mailboxes but not in personal Microsoft accounts", () => {
    expect(keepsMarks({ auth: "microsoft", protocol: "imap", email: "team@contoso.example" })).toBe(true);
    expect(keepsMarks({ auth: "microsoft", protocol: "imap", email: "mini@Outlook.com" })).toBe(false);
    expect(keepsMarks({ auth: "microsoft", protocol: "imap", email: "mini@hotmail.de" })).toBe(false);
    expect(keepsMarks({ auth: "password", protocol: "imap", email: "mini@outlook.com" })).toBe(true);
    expect(keepsMarks(undefined)).toBe(false);
  });
});
