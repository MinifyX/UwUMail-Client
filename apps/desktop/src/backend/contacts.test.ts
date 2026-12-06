import { describe, expect, it } from "vitest";
import type { ContactInput } from "./types";
import { cardFromInput, patchFromInput, toContactRecord, type JmapCard } from "./contacts";
import { ENTRY_KINDS, entryCreate, entryPatch, toContactEntry } from "./prm";
import type { ContactEntry, ContactEntryInput, ContactProfile } from "./types";

const card = (patch: Partial<JmapCard> = {}): JmapCard => ({
  id: "k1",
  addressBookIds: { b1: true },
  kind: "individual",
  name: {
    components: [
      { kind: "given", value: "Mina" },
      { kind: "surname", value: "Sommer" },
    ],
    full: "Mina Sommer",
  },
  emails: {
    e1: { address: "mina@example.org", contexts: { private: true }, pref: 1, label: "kept" },
  },
  phones: {
    p1: { number: "+49 30 5550123", features: { mobile: true, voice: true } },
  },
  organizations: { o1: { name: "Nyu & Co" } },
  ...patch,
});

const input = (patch: Partial<ContactInput> = {}): ContactInput => ({
  ...inputOf(card()),
  ...patch,
});

function inputOf(from: JmapCard): ContactInput {
  const record = toContactRecord(from, "a");
  return {
    addressBookId: record.addressBookId,
    given: record.given,
    surname: record.surname,
    organization: record.organization,
    title: record.title,
    emails: record.emails,
    phones: record.phones,
    addresses: record.addresses,
    birthday: record.birthday,
    birthdayChanged: false,
    note: record.note,
  };
}

describe("reading cards", () => {
  it("reads the parts the view shows", () => {
    const record = toContactRecord(
      card({
        titles: { t1: { name: "Baker" } },
        notes: { n1: { note: "Likes rye" } },
        addresses: {
          a1: {
            contexts: { work: true },
            components: [
              { kind: "name", value: "Musterweg" },
              { kind: "separator", value: " " },
              { kind: "number", value: "5" },
              { kind: "postcode", value: "12345" },
              { kind: "locality", value: "Musterstadt" },
              { kind: "country", value: "Germany" },
            ],
          },
        },
        anniversaries: { b1: { kind: "birth", date: { "@type": "PartialDate", year: 1996, month: 4, day: 12 } } },
      }),
      "a",
    );
    expect(record).toMatchObject({
      id: "k1",
      accountId: "a",
      addressBookId: "b1",
      displayName: "Mina Sommer",
      given: "Mina",
      surname: "Sommer",
      organization: "Nyu & Co",
      title: "Baker",
      note: "Likes rye",
      birthday: "1996-04-12",
      emails: [{ id: "e1", address: "mina@example.org", kind: "home" }],
      phones: [{ id: "p1", number: "+49 30 5550123", kind: "mobile" }],
      addresses: [
        {
          id: "a1",
          street: "Musterweg 5",
          postcode: "12345",
          locality: "Musterstadt",
          country: "Germany",
          kind: "work",
        },
      ],
      isGroup: false,
    });
  });

  it("splits a full name without parts at its last space", () => {
    const record = toContactRecord(card({ name: { full: "Anna Lena Beispiel" } }), "a");
    expect([record.given, record.surname]).toEqual(["Anna Lena", "Beispiel"]);
  });

  it("names a contact without a name by its company, then its address", () => {
    expect(toContactRecord(card({ name: undefined }), "a").displayName).toBe("Nyu & Co");
    expect(toContactRecord(card({ name: undefined, organizations: undefined }), "a").displayName).toBe(
      "mina@example.org",
    );
  });

  it("reads Apple's year 1604 and a year 0 as no year", () => {
    const apple = card({
      anniversaries: { k: { kind: "birth", date: { "@type": "PartialDate", year: 1604, month: 4, day: 12 } } },
    });
    expect(toContactRecord(apple, "a").birthday).toBe("--04-12");
    const zero = card({
      anniversaries: { k: { kind: "birth", date: { "@type": "PartialDate", year: 0, month: 4, day: 12 } } },
    });
    expect(toContactRecord(zero, "a").birthday).toBe("--04-12");
  });

  it("reads a birthday without a year", () => {
    const record = toContactRecord(
      card({ anniversaries: { x: { kind: "birth", date: { "@type": "PartialDate", month: 9, day: 30 } } } }),
      "a",
    );
    expect(record.birthday).toBe("--09-30");
  });

  it("shows only photos inside the card, never links to other sites", () => {
    const inside = "data:image/png;base64,iVBORw0KGgo=";
    expect(toContactRecord(card({ media: { m1: { kind: "photo", uri: inside } } }), "a").photo).toBe(inside);
    expect(
      toContactRecord(card({ media: { m1: { kind: "photo", uri: "https://tracker.example/me.png" } } }), "a").photo,
    ).toBeNull();
  });
});

describe("writing cards", () => {
  it("makes a new card with a full name vCard can use", () => {
    const created = cardFromInput({
      ...input(),
      emails: [
        { id: "", address: " neu@example.org ", kind: "work" },
        { id: "", address: "", kind: "other" },
      ],
      phones: [],
      birthday: "--09-30",
    });
    expect(created).toMatchObject({
      "@type": "Card",
      addressBookIds: { b1: true },
      name: { full: "Mina Sommer" },
      organizations: { o1: { name: "Nyu & Co" } },
      emails: { e1: { address: "neu@example.org", contexts: { work: true } } },
      anniversaries: { b1: { kind: "birth", date: { "@type": "PartialDate", month: 9, day: 30 } } },
    });
    expect(created.phones).toBeUndefined();
  });

  it("names a card without a name by its company", () => {
    const created = cardFromInput(input({ given: "", surname: "" }));
    expect(created.name).toEqual({ full: "Nyu & Co" });
  });

  it("sends nothing when nothing changed", () => {
    expect(patchFromInput(card(), input())).toEqual({});
  });

  it("keeps what the editor doesn't show when an entry changes", () => {
    const patch = patchFromInput(card(), input({ emails: [{ id: "e1", address: "mina@example.net", kind: "home" }] }));
    expect(patch).toEqual({
      emails: { e1: { address: "mina@example.net", contexts: { private: true }, pref: 1, label: "kept" } },
    });
  });

  it("keeps other phone features when the kind changes", () => {
    const patch = patchFromInput(card(), input({ phones: [{ id: "p1", number: "+49 30 5550123", kind: "work" }] }));
    expect(patch).toEqual({
      phones: { p1: { number: "+49 30 5550123", features: { voice: true }, contexts: { work: true } } },
    });
  });

  it("changes, removes and adds single entries with patches", () => {
    expect(patchFromInput(card(), input({ organization: "Nyu GmbH" }))).toEqual({
      "organizations/o1/name": "Nyu GmbH",
    });
    expect(patchFromInput(card(), input({ organization: "" }))).toEqual({ "organizations/o1": null });
    expect(patchFromInput(card(), input({ note: "New" }))).toEqual({ notes: { n1: { note: "New" } } });
  });

  it("rebuilds the name and keeps its other parts", () => {
    const withTitle = card({
      name: {
        components: [
          { kind: "title", value: "Dr." },
          { kind: "given", value: "Mina" },
          { kind: "surname", value: "Sommer" },
        ],
        full: "Dr. Mina Sommer",
      },
    });
    expect(patchFromInput(withTitle, input({ surname: "Winter" }))).toEqual({
      name: {
        components: [
          { kind: "title", value: "Dr." },
          { kind: "given", value: "Mina" },
          { kind: "surname", value: "Winter" },
        ],
        full: "Dr. Mina Winter",
      },
    });
  });

  it("changes the birthday only when the editor touched it", () => {
    const born = card({ anniversaries: { x: { kind: "birth", date: { "@type": "PartialDate", month: 1, day: 2 } } } });
    const from = inputOf(born);
    expect(patchFromInput(born, { ...from, birthday: "2000-01-02" })).toEqual({});
    expect(patchFromInput(born, { ...from, birthday: "2000-01-02", birthdayChanged: true })).toEqual({
      "anniversaries/x/date": { "@type": "PartialDate", year: 2000, month: 1, day: 2 },
    });
    expect(patchFromInput(born, { ...from, birthday: null, birthdayChanged: true })).toEqual({
      "anniversaries/x": null,
    });
  });

  it("reads and writes the wedding anniversary next to the birthday", () => {
    const wed = card({
      anniversaries: {
        b: { kind: "birth", date: { "@type": "PartialDate", month: 2, day: 29 } },
        w: { kind: "wedding", date: { "@type": "Timestamp", utc: "2021-06-12T00:00:00Z" } },
      },
    });
    const record = toContactRecord(wed, "a");
    expect(record.birthday).toBe("--02-29");
    expect(record.anniversary).toBe("2021-06-12");
    const from = { ...inputOf(wed), anniversary: record.anniversary };
    expect(patchFromInput(wed, { ...from, anniversary: "2022-06-12" })).toEqual({});
    expect(patchFromInput(wed, { ...from, anniversary: "--06-12", anniversaryChanged: true })).toEqual({
      "anniversaries/w/date": { "@type": "PartialDate", month: 6, day: 12 },
    });
    expect(patchFromInput(wed, { ...from, anniversary: null, anniversaryChanged: true })).toEqual({
      "anniversaries/w": null,
    });
    // Both new on a card without dates: one new map, no overlapping paths.
    expect(
      patchFromInput(card(), {
        ...input(),
        birthday: "--04-12",
        birthdayChanged: true,
        anniversary: "2021-06-12",
        anniversaryChanged: true,
      }),
    ).toEqual({
      anniversaries: {
        b1: { kind: "birth", date: { "@type": "PartialDate", month: 4, day: 12 } },
        w1: { kind: "wedding", date: { "@type": "PartialDate", year: 2021, month: 6, day: 12 } },
      },
    });
    expect(cardFromInput(input({ birthday: "1996-04-12", anniversary: "--06-12" })).anniversaries).toEqual({
      b1: { kind: "birth", date: { "@type": "PartialDate", year: 1996, month: 4, day: 12 } },
      w1: { kind: "wedding", date: { "@type": "PartialDate", month: 6, day: 12 } },
    });
  });

  it("keeps birthday reminders in uwuReminders, off by default", () => {
    expect(toContactRecord(card(), "a").reminders).toEqual([]);
    expect(cardFromInput(input()).uwuReminders).toBeUndefined();
    const week = { daysBefore: 7, time: "09:00" };
    const day = { daysBefore: 0, time: "09:00" };
    const reminded = card({ uwuReminders: [week, day, { daysBefore: 99, time: "25:00" }, "kaputt"] });
    expect(toContactRecord(reminded, "a").reminders).toEqual([day, week]);
    const from = { ...inputOf(reminded), reminders: [day, week] };
    expect(patchFromInput(reminded, { ...from, reminders: [week, day] })).toEqual({});
    expect(patchFromInput(reminded, { ...from, reminders: [day] })).toEqual({ uwuReminders: [day] });
    expect(patchFromInput(reminded, { ...from, reminders: [] })).toEqual({ uwuReminders: null });
    expect(patchFromInput(reminded, { ...from, reminders: undefined })).toEqual({});
    expect(cardFromInput(input({ reminders: [week, day] })).uwuReminders).toEqual([day, week]);
  });

  it("moves a card to another address book", () => {
    expect(patchFromInput(card(), input({ addressBookId: "b2" }))).toEqual({ addressBookIds: { b2: true } });
  });
});

describe("contact photos", () => {
  it("puts a new card's picture into its media", () => {
    const photo = "data:image/jpeg;base64,/9j/4AAQ";
    expect(cardFromInput(input({ photo })).media).toEqual({
      p1: { kind: "photo", uri: photo, mediaType: "image/jpeg" },
    });
    expect(cardFromInput(input({ photo: null })).media).toBeUndefined();
    expect(cardFromInput(input()).media).toBeUndefined();
  });

  it("replaces the shown photo and keeps the other media", () => {
    const withMedia = card({
      media: {
        logo: { kind: "logo", uri: "https://nyu.example/logo.png" },
        m1: { kind: "photo", uri: "data:image/png;base64,iVBORw0KGgo=", mediaType: "image/png", pref: 1 },
        old: { kind: "photo", uri: "cid:photo@example.org" },
      },
    });
    const photo = "data:image/jpeg;base64,/9j/4AAQ";
    expect(patchFromInput(withMedia, input({ photo }))).toEqual({
      "media/m1": { kind: "photo", uri: photo, mediaType: "image/jpeg", pref: 1 },
      "media/old": null,
    });
  });

  it("adds a photo next to other media, or as the first media", () => {
    const photo = "data:image/jpeg;base64,/9j/4AAQ";
    const withLogo = card({ media: { p1: { kind: "logo", uri: "https://nyu.example/logo.png" } } });
    expect(patchFromInput(withLogo, input({ photo }))).toEqual({
      "media/p2": { kind: "photo", uri: photo, mediaType: "image/jpeg" },
    });
    expect(patchFromInput(card(), input({ photo }))).toEqual({
      media: { p1: { kind: "photo", uri: photo, mediaType: "image/jpeg" } },
    });
  });

  it("replaces a linked photo with the cropped one", () => {
    const linked = card({
      media: { m1: { kind: "photo", uri: "https://photos.example/me.png", mediaType: "image/png" } },
    });
    const photo = "data:image/jpeg;base64,/9j/4AAQ";
    expect(patchFromInput(linked, input({ photo }))).toEqual({
      "media/m1": { kind: "photo", uri: photo, mediaType: "image/jpeg" },
    });
  });

  it("removes every photo and nothing else when the picture goes", () => {
    const withMedia = card({
      media: {
        s1: { kind: "sound", uri: "https://nyu.example/name.ogg" },
        m1: { kind: "photo", uri: "data:image/png;base64,iVBORw0KGgo=" },
        m2: { kind: "photo", uri: "cid:photo@example.org" },
      },
    });
    expect(patchFromInput(withMedia, input({ photo: null }))).toEqual({ "media/m1": null, "media/m2": null });
  });

  it("leaves the picture alone when the editor didn't touch it", () => {
    const inside = "data:image/png;base64,iVBORw0KGgo=";
    const withPhoto = card({ media: { m1: { kind: "photo", uri: inside } } });
    expect(patchFromInput(withPhoto, input())).toEqual({});
    expect(patchFromInput(withPhoto, input({ photo: inside }))).toEqual({});
  });

  it("removes a Microsoft or Google photo, which lives apart from the card", () => {
    const remote = card({ uwuRemotePhoto: true });
    expect(toContactRecord(remote, "a").remotePhoto).toBe(true);
    expect(toContactRecord(card(), "a").remotePhoto).toBeUndefined();
    expect(patchFromInput(remote, input({ photo: null }))).toEqual({ media: null });
    expect(patchFromInput(card(), input({ photo: null }))).toEqual({});
    expect(patchFromInput(remote, input())).toEqual({});
  });
});

describe("PRM", () => {
  const prmCard = (patch: Partial<JmapCard> = {}) =>
    card({
      uwuFavorite: true,
      uwuArchived: true,
      uwuTags: ["Family", 7, "Running"],
      uwuStayInTouchDays: 14,
      uwuLastContact: { date: "2026-11-01", source: "mail" },
      uwuStayInTouchDue: "2026-11-15",
      nicknames: { n1: { name: "Min" } },
      speakToAs: { pronouns: { p1: { pronouns: "she/her" } } },
      onlineServices: { s1: { service: "Mastodon", user: "@mina", uri: "https://social.example/@mina" } },
      links: { l1: { uri: "https://mina.example" } },
      organizations: { o1: { name: "Nyu & Co", units: [{ name: "Design" }] } },
      ...patch,
    });

  it("maps the uwu* properties to profile and prm", () => {
    const record = toContactRecord(prmCard(), "a");
    expect(record.profile).toEqual({
      nicknames: ["Min"],
      pronouns: "she/her",
      socialProfiles: [{ service: "Mastodon", user: "@mina", uri: "https://social.example/@mina" }],
      websites: ["https://mina.example"],
      department: "Design",
    });
    expect(record.prm).toMatchObject({
      favorite: true,
      archived: true,
      tags: ["Family", "Running"],
      stayInTouchDays: 14,
      lastContact: { date: "2026-11-01", source: "mail" },
      stayInTouchDue: "2026-11-15",
    });
  });

  it("has no prm without uwuFavorite, and drops an unknown last-contact source", () => {
    const plain = toContactRecord(card({ uwuTags: ["x"] }), "a");
    expect(plain.prm).toBeUndefined();
    expect(plain.profile).toBeUndefined();
    const odd = toContactRecord(prmCard({ uwuLastContact: { date: "2026-11-01", source: "sms" } }), "a");
    expect(odd.prm?.lastContact).toBeNull();
  });

  const profile = (patch: Partial<ContactProfile> = {}): ContactProfile => ({
    ...(toContactRecord(prmCard(), "a").profile as ContactProfile),
    ...patch,
  });

  it("sends no patch when profile and prm are unchanged", () => {
    const clean = prmCard({ uwuTags: ["Family", "Running"] });
    const record = toContactRecord(clean, "a");
    const same = input({ profile: record.profile, prm: { tags: ["Family", "Running"], howMet: null, food: null } });
    expect(patchFromInput(clean, same)).toEqual({});
  });

  it("patches only the changed private fields, with cleaned tags", () => {
    const patch = patchFromInput(
      prmCard(),
      input({ prm: { tags: [" Family ", "Family", "", "Work"], howMet: null, food: " no nuts " } }),
    );
    expect(patch).toEqual({ uwuTags: ["Family", "Work"], uwuFood: "no nuts" });
  });

  it("patches the changed profile fields only", () => {
    const patch = patchFromInput(
      prmCard(),
      input({ profile: profile({ nicknames: ["Min", "M"], pronouns: null, department: "Studio" }) }),
    );
    expect(patch).toEqual({
      nicknames: { n1: { name: "Min" }, n2: { name: "M" } },
      "speakToAs/pronouns": null,
      "organizations/o1/units": [{ name: "Studio" }],
    });
  });

  it("creates a card with profile and prm", () => {
    const created = cardFromInput(
      input({
        profile: profile({
          nicknames: ["Min"],
          pronouns: "she/her",
          socialProfiles: [],
          websites: ["https://mina.example"],
        }),
        prm: { tags: ["Family"], howMet: null, food: null },
      }),
    );
    expect(created).toMatchObject({
      uwuTags: ["Family"],
      nicknames: { n1: { name: "Min" } },
      speakToAs: { pronouns: { p1: { pronouns: "she/her" } } },
      links: { l1: { uri: "https://mina.example" } },
      organizations: { o1: { name: "Nyu & Co", units: [{ name: "Design" }] } },
    });
    expect(created).not.toHaveProperty("uwuFood");
  });
});

describe("PRM entries", () => {
  const base = { id: "e1", contactIds: ["k1"], createdAt: "t", updatedAt: "t" };

  it("rejects junk, unknown kinds and a debt without an amount", () => {
    expect(toContactEntry({})).toBeNull();
    expect(toContactEntry({ id: "e1", kind: "hologram" })).toBeNull();
    expect(toContactEntry({ kind: "note" })).toBeNull();
    expect(toContactEntry({ ...base, kind: "debt", amount: "5" })).toBeNull();
    expect(ENTRY_KINDS).toContain("debt");
  });

  it("reads an entry and falls back for odd values", () => {
    expect(toContactEntry({ ...base, kind: "note", title: "", pinned: true })).toMatchObject({
      kind: "note",
      title: null,
      pinned: true,
    });
    expect(toContactEntry({ ...base, kind: "pet", name: "Mochi", species: "dragon" })).toMatchObject({
      species: "other",
    });
    expect(toContactEntry({ ...base, kind: "reminder", repeat: { frequency: "day", interval: 1 } })).toMatchObject({
      repeat: null,
    });
  });

  it("creates without the server's fields and trims text", () => {
    const create = entryCreate({
      ...base,
      kind: "task",
      title: "  Book  ",
      text: " ",
      date: null,
      done: true,
      doneAt: "x",
    } as ContactEntryInput);
    expect(create).toEqual({ kind: "task", contactIds: ["k1"], title: "Book", text: null, date: null, done: true });
  });

  it("patches only what changed and keeps the fixed parts of a paired relationship", () => {
    const note = toContactEntry({ ...base, kind: "note", title: "A", text: "t", pinned: false }) as ContactEntry;
    const noteInput = { ...note, title: "A", text: "t", pinned: true } as ContactEntryInput;
    expect(entryPatch(note, noteInput)).toEqual({ pinned: true });
    expect(entryPatch(note, { ...noteInput, pinned: false } as ContactEntryInput)).toEqual({});

    const rel = toContactEntry({
      ...base,
      kind: "relationship",
      relation: "parent",
      relatedContactId: "k2",
      pairId: "e2",
    }) as ContactEntry;
    const next = {
      ...rel,
      relation: "child",
      relatedContactId: "k3",
      name: "X",
      contactIds: ["k9"],
    } as ContactEntryInput;
    expect(entryPatch(rel, next)).toEqual({ relation: "child" });
  });
});
