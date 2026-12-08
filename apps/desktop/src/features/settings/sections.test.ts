import { describe, expect, it } from "vitest";
import { visibleSections, type SectionAvailability } from "./SettingsDialog";

/**
 * Local folders are a computer feature: they read and write files in the data directory and
 * never sync. This held them to a wrong flag once (`phoneOnly` instead of `desktopOnly`),
 * which put them on phones and hid them from computers — the exact opposite. These tests are
 * the guard against that happening again.
 */
function availability(patch: Partial<SectionAvailability>): SectionAvailability {
  return { mobile: false, hasRules: false, hasAssist: false, hasMasked: false, hasProfile: false, ...patch };
}

const ids = (patch: Partial<SectionAvailability>) => visibleSections(availability(patch)).map((s) => s.id);

describe("settings sections", () => {
  it("offers local folders on a computer", () => {
    expect(ids({ mobile: false })).toContain("localFolders");
  });

  it("never offers local folders on a phone", () => {
    expect(ids({ mobile: true })).not.toContain("localFolders");
  });

  it("keeps the phone-only sections off the computer", () => {
    expect(ids({ mobile: false })).not.toContain("security");
    expect(ids({ mobile: true })).toContain("security");
  });

  it("shows rules, masked and profile only when the mailbox has them, the assistant always", () => {
    const without = ids({});
    expect(without).not.toContain("rules");
    // The assistant page says itself what is missing (no provider yet); hiding the entry left
    // people without a way in on a fresh install.
    expect(without).toContain("assistant");
    expect(without).not.toContain("labels");
    expect(without).not.toContain("masked");
    expect(without).not.toContain("profile");

    const withFeatures = ids({ hasRules: true, hasAssist: true, hasMasked: true, hasProfile: true });
    expect(withFeatures).toEqual(expect.arrayContaining(["rules", "assistant", "labels", "masked", "profile"]));
  });

  it("always offers the plain sections", () => {
    expect(ids({})).toEqual(expect.arrayContaining(["appearance", "mail", "compose", "accounts", "about"]));
  });
});
