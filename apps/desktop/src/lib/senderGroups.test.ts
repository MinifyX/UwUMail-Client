import { describe, expect, it } from "vitest";
import { groupOf, matchesRule, ruleFor } from "./senderGroups";

describe("sender group rules", () => {
  it("match the address, or the domain with its subdomains but no look-alikes", () => {
    expect(matchesRule("alerts@monitoring.example", "Alerts@Monitoring.example")).toBe(true);
    expect(matchesRule("@storage.example", "nas@eu.storage.example")).toBe(true);
    expect(matchesRule("@storage.example", "nas@evil-storage.example")).toBe(false);
    expect(matchesRule("@storage.example", "nas@storage.example.org")).toBe(false);
    expect(ruleFor(" NAS@Storage.example ", "domain")).toBe("@storage.example");
    expect(ruleFor("NAS@Storage.example", "address")).toBe("nas@storage.example");
  });

  it("find a sender's group and rule", () => {
    const groups = [{ id: "g", name: "Systeme", icon: "server", rules: ["@storage.example"], unread: 0 }];
    expect(groupOf(groups, "nas@storage.example")?.rule).toBe("@storage.example");
    expect(groupOf(groups, "leni@wanders.example")).toBeNull();
  });
});
