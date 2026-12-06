import "@/test/dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { DemoEntries, EMPTY_PRM, EMPTY_PROFILE } from "@/backend/demo-prm";
import type { ContactPrivate, ContactPrm, ContactRecord } from "@/backend/types";
import { i18n } from "@/i18n";
import { useSettings } from "@/state/settings";
import { useUi } from "@/state/ui";
import { ContactsShell } from "./ContactsShell";
import { EntrySheet } from "./EntrySheet";
import { useContactsUi } from "./state";

const person = (id: string, name: string, prm: Partial<ContactPrm> = {}): ContactRecord => ({
  id,
  accountId: "acc",
  addressBookId: "b1",
  displayName: name,
  given: name.split(" ")[0]!,
  surname: name.split(" ")[1] ?? "",
  organization: "",
  title: "",
  emails: [{ id: "e1", address: `${id}@example.org`, kind: "home" }],
  phones: [],
  addresses: [],
  birthday: null,
  note: "",
  photo: null,
  isGroup: false,
  profile: EMPTY_PROFILE,
  prm: { ...EMPTY_PRM, ...prm },
});

let contacts: ContactRecord[] = [];
let entries: DemoEntries;
const reset = () => {
  contacts = [
    person("k1", "Mina Sommer", { tags: ["climbing"] }),
    person("k2", "Otto Beispiel", { favorite: true, stayInTouchDays: 14, stayInTouchDue: "2026-01-01" }),
    person("k3", "Lena Alt", { archived: true }),
  ];
  entries = new DemoEntries("en", { exists: () => true, touched: () => {} }, () => {});
};

const fake = {
  listAccounts: vi.fn(async () => [{ id: "acc", name: "Private", email: "acc@example.org" }]),
  contactsAccounts: vi.fn(async () => [
    { accountId: "acc", source: "jmap", carddavUrl: null, problem: null, checked: true, prm: true, prmCalendars: true },
  ]),
  contactsAvailable: vi.fn(async () => true),
  calendarsAvailable: vi.fn(async () => false),
  addressBooks: vi.fn(async () => [
    { id: "b1", accountId: "acc", name: "Friends", isDefault: true, sortOrder: 0, mayWrite: true, mayDelete: true },
  ]),
  contacts: vi.fn(async () => structuredClone(contacts)),
  birthdayFeatures: vi.fn(async () => []),
  updateContactPrivate: vi.fn(async (id: string, patch: Partial<ContactPrivate>) => {
    contacts = contacts.map((c) => (c.id === id ? { ...c, prm: { ...c.prm!, ...patch } } : c));
  }),
  contactEntries: vi.fn(async (id: string) => entries.of(id)),
  createContactEntry: vi.fn(async (input: Parameters<DemoEntries["create"]>[0]) => entries.create(input)),
  updateContactEntry: vi.fn(async (...args: Parameters<DemoEntries["update"]>) => entries.update(...args)),
  deleteContactEntry: vi.fn(async (id: string) => entries.delete(id)),
  contactMails: vi.fn(async (id: string) => ({
    mails:
      id === "k1"
        ? [
            {
              id: "M1",
              localId: "77",
              subject: "Climbing on Sunday?",
              fromName: "Mina Sommer",
              fromEmail: "k1@example.org",
              receivedAt: "2026-11-30T10:00:00Z",
              preview: "Shall we go?",
            },
          ]
        : [],
    next: null,
  })),
};

vi.mock("@/backend/backend", async (original) => ({
  ...(await original<typeof import("@/backend/backend")>()),
  backend: () => fake,
}));

function renderContacts() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={client}>
      <ContactsShell />
      <EntrySheet />
    </QueryClientProvider>,
  );
}

const rows = () =>
  within(screen.getByRole("list", { name: /Contacts|Haven't been in touch/ }))
    .getAllByRole("button")
    .map((row) => row.textContent ?? "");

async function openContact(name: string) {
  const list = await screen.findByRole("list", { name: "Contacts" });
  fireEvent.click(await within(list).findByRole("button", { name: new RegExp(name) }));
  return screen.findByRole("tablist", { name: "Contact views" });
}

async function dialog(title: string) {
  const heading = await screen.findByRole("heading", { name: title });
  return heading.closest("dialog")!;
}

describe("people data in contacts", () => {
  beforeAll(async () => {
    await i18n.changeLanguage("en");
    useSettings.getState().update({ tone: "neutral" });
  });
  beforeEach(() => {
    vi.clearAllMocks();
    reset();
    act(() => useUi.getState().setSection("contacts"));
  });
  afterEach(() => {
    cleanup();
    act(() =>
      useContactsUi.setState({
        search: "",
        selectedId: null,
        entrySheet: null,
        view: "all",
        archive: false,
        onlyFavorites: false,
        tags: [],
      }),
    );
  });

  it("puts favorites first, stars a contact and filters by favorites and tags", async () => {
    renderContacts();
    await waitFor(() => expect(rows()).toHaveLength(2));
    expect(rows()[0]).toContain("Otto Beispiel");

    await openContact("Mina Sommer");
    fireEvent.click(screen.getByRole("button", { name: "Favorite" }));
    await waitFor(() => expect(fake.updateContactPrivate).toHaveBeenCalledWith("k1", { favorite: true }));

    const filters = screen.getByRole("group", { name: "Filters" });
    fireEvent.click(within(filters).getByRole("button", { name: "#climbing" }));
    await waitFor(() => expect(rows()).toEqual([expect.stringContaining("Mina Sommer")]));
    fireEvent.click(within(filters).getByRole("button", { name: "#climbing" }));
    fireEvent.click(within(filters).getByRole("button", { name: /Only favorites/ }));
    await waitFor(() => expect(rows()).toHaveLength(2));
  });

  it("hides archived contacts until the archive is shown and archives from the menu", async () => {
    renderContacts();
    await waitFor(() => expect(rows()).toHaveLength(2));
    expect(rows().join()).not.toContain("Lena Alt");
    const filters = screen.getByRole("group", { name: "Filters" });
    fireEvent.click(within(filters).getByRole("button", { name: /Archive/ }));
    await waitFor(() => expect(rows()).toEqual([expect.stringContaining("Lena Alt")]));
    fireEvent.click(within(filters).getByRole("button", { name: /Archive/ }));

    await openContact("Mina Sommer");
    fireEvent.click(screen.getByRole("button", { name: "More" }));
    fireEvent.click(await screen.findByRole("menuitem", { name: "Archive" }));
    await waitFor(() => expect(fake.updateContactPrivate).toHaveBeenCalledWith("k1", { archived: true }));
    await waitFor(() => expect(rows().join()).not.toContain("Mina Sommer"));
  });

  it("lists who is overdue and logs an activity from there", async () => {
    renderContacts();
    await waitFor(() => expect(rows()).toHaveLength(2));
    fireEvent.click(within(screen.getByRole("group", { name: "Filters" })).getByRole("button", { name: /touch/ }));
    const list = await screen.findByRole("list", { name: "Haven't been in touch" });
    await waitFor(() => expect(within(list).getAllByRole("listitem")).toHaveLength(1));

    fireEvent.click(within(list).getByRole("button", { name: "Log an activity with Otto Beispiel" }));
    const sheet = await dialog("Add Activity");
    fireEvent.change(within(sheet).getByLabelText("Title"), { target: { value: "Coffee" } });
    fireEvent.click(within(sheet).getByRole("button", { name: "Save" }));
    await waitFor(() =>
      expect(fake.createContactEntry).toHaveBeenCalledWith(
        expect.objectContaining({ kind: "activity", contactIds: ["k2"], title: "Coffee" }),
      ),
    );
  });

  it("adds a note and a relationship that shows on the other card too", async () => {
    renderContacts();
    await openContact("Mina Sommer");

    fireEvent.click(await screen.findByRole("button", { name: "Add Note" }));
    let sheet = await dialog("Add Note");
    fireEvent.change(within(sheet).getByLabelText("Note"), { target: { value: "Loves the north face." } });
    fireEvent.click(within(sheet).getByRole("button", { name: "Save" }));
    expect(await screen.findByText("Loves the north face.")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "Add Relationship" }));
    sheet = await dialog("Add Relationship");
    fireEvent.change(within(sheet).getByLabelText("Relationship"), { target: { value: "parent" } });
    fireEvent.change(within(sheet).getByLabelText("Person"), { target: { value: "k2" } });
    fireEvent.click(within(sheet).getByRole("button", { name: "Save" }));
    await waitFor(() => expect(fake.createContactEntry).toHaveBeenCalledTimes(2));
    expect(entries.of("k2")).toEqual([
      expect.objectContaining({ kind: "relationship", relation: "child", relatedContactId: "k1" }),
    ]);

    // Otto is Mina's parent, so his card names Mina as his child.
    fireEvent.click(await screen.findByRole("button", { name: "Open Otto Beispiel" }));
    expect(await screen.findByRole("button", { name: "Open Mina Sommer" })).toBeTruthy();
    expect(screen.getByText("Child")).toBeTruthy();
  });

  it("shows the mail with a contact in the history and opens it", async () => {
    renderContacts();
    const tabs = await openContact("Mina Sommer");
    fireEvent.click(within(tabs).getByRole("tab", { name: "History" }));
    fireEvent.click(await screen.findByText("Climbing on Sunday?"));
    expect(useUi.getState().section).toBe("mail");
  });
});
