import { describe, expect, it } from "vitest";
import { assigneeKeyword, assigneeName, assigneeOf, assigneesIn, isDone } from "./assignment";

describe("assignment keywords", () => {
  it("round-trips names, umlauts and odd characters included", () => {
    expect(assigneeKeyword("  Mia   Schmidt ")).toBe("zugewiesen:mia_schmidt");
    expect(assigneeKeyword("Jürgen")).toBe("zugewiesen:j+c3+bcrgen");
    for (const name of ["Mia Schmidt", "Jürgen Weiß", "A_b+c (Team)", "Zoë"]) {
      const keyword = assigneeKeyword(name)!;
      expect(keyword).toMatch(/^[\x21-\x7e]+$/);
      expect(keyword).not.toMatch(/[(){%*"\\\]]/);
      expect(assigneeName(keyword)!.toLowerCase()).toBe(name.toLowerCase());
    }
  });

  it("refuses empty and overlong names", () => {
    expect(assigneeKeyword("   ")).toBeNull();
    expect(assigneeKeyword("ä".repeat(10))).toBeNull();
  });

  it("reads assignee and done from keywords", () => {
    const keywords = ["erledigt", "rechnungen", "zugewiesen:ben"];
    expect(assigneeOf(keywords)).toBe("Ben");
    expect(isDone(keywords)).toBe(true);
    expect(assigneeOf(["rechnungen"])).toBeNull();
    expect(assigneesIn([keywords, ["zugewiesen:ana"], undefined, ["zugewiesen:ben"]])).toEqual(["Ana", "Ben"]);
  });
});
