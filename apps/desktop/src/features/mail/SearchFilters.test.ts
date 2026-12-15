import { describe, expect, it } from "vitest";
import { i18n } from "@/i18n";
import { parseSearch } from "@/lib/searchQuery";
import { describeSearch } from "./SearchFilters";

describe("describeSearch", () => {
  it("says the search as one sentence", async () => {
    await i18n.changeLanguage("de");
    const t = i18n.t.bind(i18n) as Parameters<typeof describeSearch>[1];
    expect(describeSearch(parseSearch("is:unread has:attachment from:Leni after:2026-12-01 Rechnung"), t)).toBe(
      "Ungelesene Mails von „Leni“, mit Anhang, mit „Rechnung“, ab dem 1.12.2026",
    );
    expect(describeSearch(parseSearch("is:flagged"), t)).toBe("Markierte Mails");
  });
});
