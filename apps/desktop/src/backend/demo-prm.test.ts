import { describe, expect, it, vi } from "vitest";
import { DemoEntries, demoDay, demoPrmSeed, dueDay, inverseRelation, seededPrm } from "./demo-prm";
import type { ContactEntry, ContactEntryInput } from "./types";

describe("dueDay", () => {
  it("is null without an interval", () => {
    expect(dueDay({ stayInTouchDays: null, lastContact: { date: "2026-01-01", source: "mail" } })).toBeNull();
  });
  it("is today without a last contact", () => {
    expect(dueDay({ stayInTouchDays: 14, lastContact: null })).toBe(demoDay());
  });
  it("is the last contact plus the interval, across a month end", () => {
    expect(dueDay({ stayInTouchDays: 14, lastContact: { date: "2026-01-25T10:00:00Z", source: "mail" } })).toBe(
      "2026-02-08",
    );
  });
});

describe("seed", () => {
  it("fills the defaults and the due day", () => {
    const seed = demoPrmSeed("en")["contact-leni"];
    const { profile, prm } = seededPrm(seed);
    expect(profile.nicknames).toEqual(["Len"]);
    expect(profile.department).toBeNull();
    expect(prm.stayInTouchDue).toBe(dueDay(prm));
    expect(seededPrm(undefined).prm.stayInTouchDue).toBeNull();
  });
});

describe("inverseRelation", () => {
  it("flips a directed pair and keeps a symmetric one", () => {
    expect(inverseRelation("parent")).toBe("child");
    expect(inverseRelation("child")).toBe("parent");
    expect(inverseRelation("sibling")).toBe("sibling");
  });
});

describe("DemoEntries", () => {
  const setup = () => {
    const touched = vi.fn();
    const changed = vi.fn();
    const known = new Set(["contact-leni", "contact-noah", "c1", "c2"]);
    const entries = new DemoEntries("en", { exists: (id) => known.has(id), touched }, changed);
    return { entries, touched, changed };
  };
  const relation = (from: string, to: string, rel: "parent" | "sibling"): ContactEntryInput => ({
    kind: "relationship",
    contactIds: [from],
    title: null,
    text: null,
    date: null,
    relation: rel,
    relatedContactId: to,
    name: null,
    label: null,
  });
  const rels = (e: DemoEntries, id: string) => e.of(id).filter((x) => x.kind === "relationship");

  it("mirrors a relationship with the inverse and deletes both", () => {
    const { entries } = setup();
    const id = entries.create(relation("c1", "c2", "parent"));
    const mine = rels(entries, "c1")[0] as Extract<ContactEntry, { kind: "relationship" }>;
    const theirs = rels(entries, "c2")[0] as Extract<ContactEntry, { kind: "relationship" }>;
    expect(mine.id).toBe(id);
    expect(theirs).toMatchObject({ relation: "child", relatedContactId: "c1", pairId: id });
    expect(mine.pairId).toBe(theirs.id);
    entries.delete(id);
    expect(rels(entries, "c1")).toEqual([]);
    expect(rels(entries, "c2")).toEqual([]);
  });

  it("keeps the mirror's relation in step on update", () => {
    const { entries } = setup();
    entries.create(relation("c1", "c2", "parent"));
    const mine = rels(entries, "c1")[0]!;
    entries.update(mine, { ...relation("c1", "c2", "sibling") });
    expect(rels(entries, "c2")[0]).toMatchObject({ relation: "sibling" });
  });

  it("rejects an entry for an unknown contact", () => {
    const { entries } = setup();
    expect(() => entries.create(relation("nobody", "c2", "sibling"))).toThrow();
    expect(() => entries.create(relation("c1", "nobody", "sibling"))).toThrow();
  });

  it("touches the contacts for an activity, but not for the seed", () => {
    const { entries, touched, changed } = setup();
    expect(touched).not.toHaveBeenCalled();
    entries.create({
      kind: "activity",
      contactIds: ["c1", "c2"],
      title: "Walk",
      text: null,
      date: "2026-05-01",
      time: null,
      durationMinutes: null,
    });
    expect(touched).toHaveBeenCalledWith("c1", "2026-05-01");
    expect(touched).toHaveBeenCalledWith("c2", "2026-05-01");
    expect(changed).toHaveBeenCalledTimes(1);
  });

  it("returns clones, in the order they were added", () => {
    const { entries } = setup();
    const id = entries.create({ ...relation("c1", "c2", "sibling"), kind: "note", pinned: false } as ContactEntryInput);
    const list = entries.of("c1");
    expect(list.at(-1)?.id).toBe(id);
    list[0]!.title = "changed";
    expect(entries.of("c1")[0]!.title).not.toBe("changed");
  });
});
