// The PRM of the demo: the private part and the vCard extras of the demo contacts, their entries,
// and the rules the server keeps (mirrored relationships, last contact, stay-in-touch). Made up.

import { BackendError } from "./backend";
import type { ContactEntry, ContactEntryInput, ContactPrm, ContactProfile, Relation } from "./types";

type Lang = "de" | "en";

/** "YYYY-MM-DD" of today plus `days` (local time, like the demo calendar). */
export function demoDay(days = 0): string {
  const date = new Date();
  date.setDate(date.getDate() + days);
  return `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, "0")}-${String(date.getDate()).padStart(2, "0")}`;
}

export const EMPTY_PROFILE: ContactProfile = {
  nicknames: [],
  pronouns: null,
  socialProfiles: [],
  websites: [],
  department: null,
};

export const EMPTY_PRM: ContactPrm = {
  favorite: false,
  archived: false,
  tags: [],
  stayInTouchDays: null,
  howMet: null,
  food: null,
  lastContact: null,
  stayInTouchDue: null,
  vcardBlobId: null,
};

/** When the next contact is due, as the server works it out: from the last one, or today without one. */
export function dueDay(prm: Pick<ContactPrm, "stayInTouchDays" | "lastContact">): string | null {
  if (!prm.stayInTouchDays) return null;
  if (!prm.lastContact) return demoDay();
  const date = new Date(`${prm.lastContact.date.slice(0, 10)}T12:00:00`);
  date.setDate(date.getDate() + prm.stayInTouchDays);
  return `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, "0")}-${String(date.getDate()).padStart(2, "0")}`;
}

function withDue(prm: ContactPrm): ContactPrm {
  return { ...prm, stayInTouchDue: dueDay(prm) };
}

/** The extras of the sample contacts, by id. */
export function demoPrmSeed(
  lang: Lang,
): Record<string, { profile?: Partial<ContactProfile>; prm?: Partial<ContactPrm> }> {
  const de = lang === "de";
  return {
    "contact-leni": {
      profile: {
        nicknames: ["Len"],
        pronouns: de ? "sie/ihr" : "she/her",
        socialProfiles: [{ service: "Mastodon", user: "@leni@social.example", uri: "https://social.example/@leni" }],
        websites: ["https://leni.example"],
      },
      prm: {
        favorite: true,
        tags: de ? ["Familie", "Laufen"] : ["Family", "Running"],
        stayInTouchDays: 14,
        howMet: {
          date: "2014-09-01",
          context: de ? "Erster Tag an der Uni, Mensa" : "First day at uni, cafeteria",
          introducedBy: null,
          introducedByName: null,
        },
        food: de ? "Vegetarisch, keine Pilze. Liebt Zimtschnecken." : "Vegetarian, no mushrooms. Loves cinnamon buns.",
        lastContact: { date: demoDay(-8), source: "activity" },
      },
    },
    "contact-noah": {
      prm: {
        tags: de ? ["Familie", "Gaming"] : ["Family", "Gaming"],
        stayInTouchDays: 30,
        lastContact: { date: demoDay(-45), source: "mail" },
      },
    },
    "contact-mia": { prm: { favorite: true, tags: de ? ["Laufen"] : ["Running"] } },
    "contact-emma": { profile: { department: de ? "Design-Team" : "Design team" }, prm: { tags: ["Studio"] } },
    "contact-lukas": { prm: { archived: true } },
  };
}

/** Applies the seed to a sample contact. */
export function seededPrm(seed: ReturnType<typeof demoPrmSeed>[string] | undefined) {
  return {
    profile: { ...EMPTY_PROFILE, ...seed?.profile },
    prm: withDue({ ...EMPTY_PRM, ...seed?.prm }),
  };
}

/** Relations that read the other way round from the other card; all others are the same both ways. */
const INVERSE: Partial<Record<Relation, Relation>> = {
  parent: "child",
  child: "parent",
  grandparent: "grandchild",
  grandchild: "grandparent",
  auntUncle: "nieceNephew",
  nieceNephew: "auntUncle",
  godparent: "godchild",
  godchild: "godparent",
  boss: "report",
  report: "boss",
  mentor: "mentee",
  mentee: "mentor",
};
export const inverseRelation = (relation: Relation): Relation => INVERSE[relation] ?? relation;

function sampleEntries(lang: Lang): ContactEntryInput[] {
  const de = lang === "de";
  const leni = ["contact-leni"];
  return [
    {
      kind: "note",
      contactIds: leni,
      title: null,
      text: de ? "Sucht gerade eine neue Wohnung in der Altstadt." : "Looking for a new flat in the old town.",
      date: demoDay(-3),
      pinned: true,
    },
    {
      kind: "note",
      contactIds: leni,
      title: null,
      text: de ? "Hat im Frühjahr den Halbmarathon geschafft." : "Finished the half marathon in spring.",
      date: demoDay(-60),
      pinned: false,
    },
    {
      kind: "relationship",
      contactIds: leni,
      title: null,
      text: null,
      date: null,
      relation: "sibling",
      relatedContactId: "contact-noah",
      name: null,
      label: null,
    },
    {
      kind: "relationship",
      contactIds: leni,
      title: null,
      text: null,
      date: null,
      relation: "partner",
      relatedContactId: null,
      name: "Sam",
      label: null,
    },
    {
      kind: "pet",
      contactIds: leni,
      title: null,
      text: de ? "Schläft am liebsten auf Laptops." : "Prefers sleeping on laptops.",
      date: null,
      name: "Mochi",
      species: "cat",
    },
    {
      kind: "activity",
      contactIds: ["contact-leni", "contact-noah"],
      title: de ? "Kaffee im Park" : "Coffee in the park",
      text: de ? "Pläne für den Sommer besprochen." : "Talked about summer plans.",
      date: demoDay(-8),
      time: "15:00",
      durationMinutes: 90,
    },
    {
      kind: "activity",
      contactIds: leni,
      title: de ? "Laufen am Fluss" : "Run by the river",
      text: null,
      date: demoDay(-40),
      time: null,
      durationMinutes: null,
    },
    {
      kind: "lifeEvent",
      contactIds: leni,
      title: de ? "Neuer Job als Fotografin" : "New job as a photographer",
      text: null,
      date: demoDay(-120),
      category: "work",
    },
    {
      kind: "reminder",
      contactIds: leni,
      title: de ? "Jahrestag mit Sam" : "Anniversary with Sam",
      text: null,
      date: "2019-03-21",
      time: "09:00",
      repeat: { frequency: "year", interval: 1 },
      emailAlert: false,
    },
    {
      kind: "reminder",
      contactIds: leni,
      title: de ? "Fotos vom Ausflug schicken" : "Send the trip photos",
      text: null,
      date: demoDay(5),
      time: null,
      repeat: null,
      emailAlert: true,
    },
    {
      kind: "task",
      contactIds: leni,
      title: de ? "Buch zurückgeben" : "Return the book",
      text: null,
      date: demoDay(7),
      done: false,
    },
    {
      kind: "task",
      contactIds: leni,
      title: de ? "Umzugskartons bringen" : "Bring moving boxes",
      text: null,
      date: demoDay(-20),
      done: true,
    },
    {
      kind: "gift",
      contactIds: leni,
      title: de ? "Kletterkurs" : "Climbing course",
      text: null,
      date: null,
      direction: "idea",
      url: "https://kletterhalle.example/kurse",
      price: { amount: "49.00", currency: "EUR" },
      occasion: de ? "Geburtstag" : "Birthday",
    },
    {
      kind: "gift",
      contactIds: leni,
      title: de ? "Pflanze für die Küche" : "Plant for the kitchen",
      text: null,
      date: demoDay(-200),
      direction: "given",
      url: null,
      price: null,
      occasion: de ? "Einzug" : "Housewarming",
    },
    {
      kind: "gift",
      contactIds: leni,
      title: de ? "Selbstgemachte Marmelade" : "Home-made jam",
      text: null,
      date: demoDay(-90),
      direction: "received",
      url: null,
      price: null,
      occasion: null,
    },
    {
      kind: "debt",
      contactIds: leni,
      title: de ? "Konzertkarte" : "Concert ticket",
      text: null,
      date: demoDay(-12),
      direction: "owesMe",
      amount: { amount: "35.00", currency: "EUR" },
      settled: false,
    },
    {
      kind: "debt",
      contactIds: leni,
      title: de ? "Pizza" : "Pizza",
      text: null,
      date: demoDay(-70),
      direction: "iOwe",
      amount: { amount: "14.50", currency: "EUR" },
      settled: true,
    },
    {
      kind: "activity",
      contactIds: ["contact-noah"],
      title: de ? "Spieleabend" : "Game night",
      text: null,
      date: demoDay(-50),
      time: "20:00",
      durationMinutes: 180,
    },
  ];
}

let nextEntry = 1;

/** The entries of the demo contacts, kept in memory like the address book. */
export class DemoEntries {
  private list: ContactEntry[] = [];

  constructor(
    lang: Lang,
    private readonly contacts: {
      exists(id: string): boolean;
      touched(id: string, date: string): void;
    },
    private readonly changed: () => void,
  ) {
    for (const entry of sampleEntries(lang)) this.add(entry, true);
  }

  of(contactId: string): ContactEntry[] {
    return this.list.filter((entry) => entry.contactIds.includes(contactId)).map((entry) => structuredClone(entry));
  }

  private add(input: ContactEntryInput, quiet = false): string {
    if (input.contactIds.length === 0 || input.contactIds.some((id) => !this.contacts.exists(id))) {
      throw new BackendError("invalid_input", "An entry needs its contacts.");
    }
    const now = new Date().toISOString();
    const entry = {
      ...structuredClone(input),
      id: `entry-${nextEntry++}`,
      createdAt: now,
      updatedAt: now,
    } as ContactEntry;
    if (entry.kind === "task") entry.doneAt = entry.done ? now : null;
    if (entry.kind === "debt") entry.settledAt = entry.settled ? now : null;
    this.list.push(entry);
    if (entry.kind === "relationship" && entry.relatedContactId) {
      if (!this.contacts.exists(entry.relatedContactId))
        throw new BackendError("invalid_input", "That contact is gone.");
      const mirror: ContactEntry = {
        ...entry,
        id: `entry-${nextEntry++}`,
        contactIds: [entry.relatedContactId],
        relation: inverseRelation(entry.relation),
        relatedContactId: entry.contactIds[0]!,
        name: null,
        pairId: entry.id,
      };
      entry.pairId = mirror.id;
      this.list.push(mirror);
    }
    if (entry.kind === "activity" && entry.date && !quiet) {
      for (const id of entry.contactIds) this.contacts.touched(id, entry.date);
    }
    if (!quiet) this.changed();
    return entry.id;
  }

  create(input: ContactEntryInput): string {
    return this.add(input);
  }

  update(before: ContactEntry, input: ContactEntryInput) {
    const index = this.list.findIndex((entry) => entry.id === before.id);
    if (index < 0) throw new BackendError("not_found", "This entry is gone.");
    const old = this.list[index]!;
    if (old.kind !== input.kind) throw new BackendError("invalid_input", "The kind of an entry stays.");
    const now = new Date().toISOString();
    const next = {
      ...old,
      ...structuredClone(input),
      id: old.id,
      createdAt: old.createdAt,
      updatedAt: now,
    } as ContactEntry;
    if (next.kind === "task" && old.kind === "task" && next.done !== old.done) next.doneAt = next.done ? now : null;
    if (next.kind === "debt" && old.kind === "debt" && next.settled !== old.settled)
      next.settledAt = next.settled ? now : null;
    if (next.kind === "relationship" && old.kind === "relationship") {
      next.contactIds = old.contactIds;
      next.pairId = old.pairId ?? null;
      if (old.pairId) {
        next.relatedContactId = old.relatedContactId;
        next.name = old.name;
        // The mirror follows the relation.
        this.list = this.list.map((entry) =>
          entry.id === old.pairId && entry.kind === "relationship"
            ? { ...entry, relation: inverseRelation(next.relation), updatedAt: now }
            : entry,
        );
      }
    }
    this.list = this.list.map((entry) => (entry.id === old.id ? next : entry));
    if (next.kind === "activity" && next.date) for (const id of next.contactIds) this.contacts.touched(id, next.date);
    this.changed();
  }

  delete(id: string) {
    const entry = this.list.find((item) => item.id === id);
    if (!entry) return;
    const pair = entry.kind === "relationship" ? entry.pairId : null;
    this.list = this.list.filter((item) => item.id !== id && item.id !== pair);
    this.changed();
  }

  /** A deleted contact takes its entries along; shared activities only lose it. */
  contactGone(contactId: string) {
    const gone = new Set(
      this.list
        .filter(
          (entry) =>
            entry.kind === "relationship" &&
            (entry.contactIds.includes(contactId) || entry.relatedContactId === contactId),
        )
        .map((entry) => entry.id),
    );
    this.list = this.list
      .filter((entry) => !gone.has(entry.id))
      .map((entry) => ({ ...entry, contactIds: entry.contactIds.filter((id) => id !== contactId) }))
      .filter((entry) => entry.contactIds.length > 0);
  }
}
