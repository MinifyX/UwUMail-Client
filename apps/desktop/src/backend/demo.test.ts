import { describe, expect, it } from "vitest";
import { parseRulesScript } from "@/lib/sieveRules";
import { DemoBackend } from "./demo";
import { demoRulesScript } from "./demo-rules";

/** A wall time `days` from today's midnight, like the calendar page asks for ranges. */
function day(days: number, time = "00:00:00") {
  const now = new Date();
  const date = new Date(Date.UTC(now.getFullYear(), now.getMonth(), now.getDate() + days));
  return `${date.toISOString().slice(0, 10)}T${time}`;
}

describe("DemoBackend calendar", () => {
  it("has calendars for the UwUMail server account and the Microsoft sign-in", async () => {
    const demo = new DemoBackend();
    const calendars = await demo.calendars();
    expect(calendars.map((c) => c.accountId)).toEqual([
      "acc-private",
      "acc-private",
      "acc-private",
      "acc-private",
      "acc-private",
      "acc-studio",
    ]);
    expect(calendars.filter((c) => c.isDefault).map((c) => c.accountId)).toEqual(["acc-private", "acc-studio"]);
    expect(calendars.some((c) => !c.mayWrite)).toBe(true);
    const accounts = await demo.calendarAccounts();
    expect(accounts.find((a) => a.accountId === "acc-private")?.source).toBe("jmap");
    expect(accounts.find((a) => a.accountId === "acc-studio")).toMatchObject({ source: "microsoft", problem: null });
    const created = await demo.createCalendar({ accountId: "acc-studio", name: "Team", color: null });
    expect(created.accountId).toBe("acc-studio");
    await expect(demo.signInAgain("acc-studio")).rejects.toThrow();
  });

  it("has a birthdays calendar from the contacts, with the age, and takes birthday events over", async () => {
    const demo = new DemoBackend();
    const birthdays = (await demo.calendars()).find((c) => c.isBirthdays)!;
    expect(birthdays.mayWrite).toBe(false);
    await expect(demo.deleteCalendar(birthdays.id)).rejects.toThrow();
    const year = new Date().getFullYear();
    const events = await demo.calendarEvents(`${year}-04-01T00:00:00`, `${year}-05-01T00:00:00`, "UTC");
    const leni = events.find((e) => e.birthday?.contactId === "contact-leni" && e.birthday.kind === "birth")!;
    expect(leni).toMatchObject({
      calendarId: birthdays.id,
      readOnly: true,
      allDay: true,
      start: `${year}-04-12T00:00:00`,
    });
    expect(leni.birthday!.age).toBe(year - 1996);
    expect(leni.title).toBe(`Leni Wanders (${year - 1996})`);

    expect((await demo.birthdayFeatures()).find((f) => f.accountId === "acc-private")).toMatchObject({
      server: true,
      import: true,
    });
    const scan = await demo.scanBirthdays("acc-private");
    const mia = scan.candidates.find((c) => c.name === "Mia Mood")!;
    const oma = scan.candidates.find((c) => c.name === "Oma Hilde")!;
    expect(mia).toMatchObject({ match: "matched", birthday: expect.stringMatching(/^1999-/) });
    expect(oma.match).toBe("unmatched");
    const result = await demo.importBirthdays("acc-private", [
      { eventId: mia.eventId, contactId: "contact-mia" },
      { eventId: oma.eventId, newContactName: "Oma Hilde" },
    ]);
    expect(result.failed).toEqual([]);
    expect(result.imported.map((i) => i.created)).toEqual([false, true]);
    const contacts = await demo.contacts();
    expect(contacts.find((c) => c.id === "contact-mia")?.birthday).toBe(mia.birthday);
    expect(contacts.some((c) => c.displayName === "Oma Hilde")).toBe(true);
    expect((await demo.scanBirthdays("acc-private")).candidates.some((c) => c.eventId === mia.eventId)).toBe(false);
  });

  it("expands the weekly series and shows all-day events up to the next midnight", async () => {
    const demo = new DemoBackend();
    const events = await demo.calendarEvents(day(0), day(56), "Europe/Berlin");
    const yoga = events.filter((e) => e.title === "Yoga");
    expect(yoga).toHaveLength(8);
    expect(new Set(yoga.map((e) => e.eventId)).size).toBe(1);
    expect(yoga[0]!.id).toBe(`${yoga[0]!.eventId}#${yoga[0]!.recurrenceId}`);
    expect(yoga[0]!.recurrence).toMatchObject({ frequency: "weekly", interval: 1 });
    expect(yoga[1]!.start.slice(11)).toBe("18:00:00");

    const allDay = events.filter((e) => e.allDay);
    expect(allDay.length).toBeGreaterThan(0);
    for (const event of allDay) {
      expect(event.start.endsWith("T00:00:00") && event.end.endsWith("T00:00:00")).toBe(true);
      expect(event.timeZone).toBeNull();
    }
    expect(events.find((e) => e.calendarId === "acc-private:holidays")?.readOnly).toBe(true);
    await expect(demo.calendarEvents(day(0), day(500), "Europe/Berlin")).rejects.toThrow(/400/);
  });

  it("creates, changes and deletes events and single occurrences", async () => {
    const demo = new DemoBackend();
    const heard: string[] = [];
    demo.subscribe((event) => heard.push(event.type));
    const input = {
      calendarId: "acc-private:personal",
      title: "Standup",
      description: "",
      location: "",
      allDay: false,
      start: day(1, "09:00:00"),
      end: day(1, "09:15:00"),
      timeZone: "Europe/Berlin",
      recurrence: { frequency: "daily" as const, interval: 1, byDay: null, until: null, count: 5 },
    };
    const id = await demo.createEvent(input);
    expect(heard).toContain("calendar:changed");
    const standups = () =>
      demo.calendarEvents(day(0), day(30), "Europe/Berlin").then((all) => all.filter((e) => e.eventId === id));
    expect(await standups()).toHaveLength(5);

    await demo.updateEvent(id, { ...input, title: "Daily", recurrence: { ...input.recurrence, count: 3 } });
    expect((await standups()).map((e) => e.title)).toEqual(["Daily", "Daily", "Daily"]);

    await demo.deleteEvent((await standups())[1]!.id, "occurrence");
    expect(await standups()).toHaveLength(2);
    await demo.deleteEvent((await standups())[0]!.id, "series");
    expect(await standups()).toHaveLength(0);

    await expect(demo.createEvent({ ...input, calendarId: "acc-private:holidays" })).rejects.toThrow(/read-only/);
    await expect(demo.createEvent({ ...input, end: day(0, "08:00:00") })).rejects.toThrow(/before/);
  });

  it("moves a series by as much as the edited occurrence moved", async () => {
    const demo = new DemoBackend();
    const input = {
      calendarId: "acc-private:personal",
      title: "Standup",
      description: "",
      location: "",
      allDay: false,
      start: day(1, "09:00:00"),
      end: day(1, "09:15:00"),
      timeZone: "Europe/Berlin",
      recurrence: { frequency: "daily" as const, interval: 1, byDay: null, until: null, count: 5 },
    };
    const id = await demo.createEvent(input);
    const standups = () =>
      demo.calendarEvents(day(0), day(30), "Europe/Berlin").then((all) => all.filter((e) => e.eventId === id));
    // The third one moves half an hour later: the whole series does, from its own first day.
    const third = (await standups())[2]!;
    await demo.updateEvent(id, { ...input, start: day(3, "09:30:00"), end: day(3, "09:45:00") }, third.start);
    expect((await standups()).map((e) => e.start)).toEqual([1, 2, 3, 4, 5].map((n) => day(n, "09:30:00")));

    // A whole day later, as an all-day event.
    const first = (await standups())[0]!;
    await demo.updateEvent(id, { ...input, allDay: true, start: day(2), end: day(3), timeZone: null }, first.start);
    expect((await standups()).map((e) => e.start)).toEqual([2, 3, 4, 5, 6].map((n) => day(n)));
  });

  it("manages calendars", async () => {
    const demo = new DemoBackend();
    const created = await demo.createCalendar({ name: " Uni ", color: "#3b82f6" });
    expect(created).toMatchObject({ name: "Uni", accountId: "acc-private", mayWrite: true, isDefault: false });
    await demo.updateCalendar(created.id, { isVisible: false, color: null });
    await demo.setDefaultCalendar(created.id);
    const calendars = await demo.calendars();
    expect(calendars.find((c) => c.id === created.id)).toMatchObject({
      isVisible: false,
      color: null,
      isDefault: true,
    });
    expect(calendars.filter((c) => c.isDefault && c.accountId === "acc-private")).toHaveLength(1);
    await demo.deleteCalendar(created.id);
    expect((await demo.calendars()).some((c) => c.id === created.id)).toBe(false);
    await expect(demo.deleteCalendar("acc-private:holidays")).rejects.toThrow();
  });
});

describe("DemoBackend mail rules", () => {
  it("keeps one script for the UwUMail server account", async () => {
    const demo = new DemoBackend();
    expect(await demo.ruleAccounts()).toEqual(["acc-private"]);
    const rules = await demo.mailRules();
    expect(rules.active).toBe(true);
    expect(rules.script).toContain("# uwumail-rules: ");
    expect(rules.script).toContain('fileinto :mailboxid "acc-private:receipts"');
    const json = rules.script!.split("\n").find((line) => line.startsWith("# uwumail-rules: "))!;
    expect(JSON.parse(json.slice("# uwumail-rules: ".length)).rules).toHaveLength(2);

    await demo.saveMailRules('require ["fileinto"];\nif true {\n    stop;\n}\n', "acc-private");
    expect((await demo.mailRules("acc-private")).script).toContain("if true");
    await expect(demo.mailRules("acc-studio")).rejects.toThrow(/UwUMail server/);
  });

  it("opens as rules in the rules editor, not as a script edited elsewhere", () => {
    for (const lang of ["de", "en"] as const) {
      const parsed = parseRulesScript(demoRulesScript(lang));
      expect(parsed.kind).toBe("rules");
      if (parsed.kind === "rules") expect(parsed.set.rules.map((rule) => rule.id)).toEqual(["r-receipts", "r-bugs"]);
    }
  });

  it("reports what the server can't run", async () => {
    const demo = new DemoBackend();
    expect(await demo.validateMailRules("if true {\n    keep;\n}\n")).toBeNull();
    expect(await demo.validateMailRules('if true {\n    vacation "away";\n}\n')).toMatch(/vacation/);
    expect(await demo.validateMailRules("if true {\n    keep;\n")).toMatch(/missing/);
    // Braces inside strings and comments don't count.
    expect(await demo.validateMailRules('# {\nif header :contains "subject" "}" {\n    keep;\n}\n')).toBeNull();
    await expect(demo.saveMailRules("}")).rejects.toThrow();
  });
});

describe("DemoBackend folders", () => {
  it("creates, nests, renames and deletes folders like the engine", async () => {
    const demo = new DemoBackend();
    const id = await demo.createFolder({ accountId: "acc-private", name: "  Reisen ", parentId: null });
    const child = await demo.createFolder({ name: "Japan", parentId: id });

    let folders = await demo.listFolders("acc-private");
    expect(folders.find((f) => f.id === id)).toMatchObject({ name: "Reisen", parentId: null, role: null });
    expect(folders.find((f) => f.id === child)).toMatchObject({ accountId: "acc-private", parentId: id });

    await expect(demo.createFolder({ accountId: "acc-private", name: "reisen", parentId: null })).rejects.toThrow(
      /already/,
    );
    await expect(demo.createFolder({ accountId: "acc-private", name: "a/b", parentId: null })).rejects.toThrow();
    await expect(demo.createFolder({ accountId: "acc-private", name: "   ", parentId: null })).rejects.toThrow();
    await expect(demo.createFolder({ accountId: "acc-private", name: "x\ny", parentId: null })).rejects.toThrow();
    await expect(demo.createFolder({ name: "Nowhere", parentId: null })).rejects.toThrow(/mailbox/);

    await demo.renameFolder(id, "Urlaub");
    folders = await demo.listFolders("acc-private");
    expect(folders.find((f) => f.id === child)?.path).toBe("Urlaub/Japan");

    await expect(demo.deleteFolder(id)).rejects.toThrow(/folders inside/);
    await expect(demo.renameFolder("acc-private:inbox", "Post")).rejects.toThrow();
    await expect(demo.deleteFolder("acc-private:trash")).rejects.toThrow();
    await demo.deleteFolder(child);
    await demo.deleteFolder(id);
    expect((await demo.listFolders("acc-private")).some((f) => f.id === id)).toBe(false);
  });

  it("moves a deleted folder's mail into the trash", async () => {
    const demo = new DemoBackend();
    const before = await demo.listFolders("acc-private");
    const receipts = before.find((f) => f.id === "acc-private:projects-uwumail-bugs")!;
    const trashBefore = before.find((f) => f.role === "trash")!.total;
    expect(receipts.total).toBeGreaterThan(0);

    await demo.deleteFolder(receipts.id);
    const after = await demo.listFolders("acc-private");
    expect(after.find((f) => f.role === "trash")!.total).toBe(trashBefore + receipts.total);
  });

  it("empties only the trash and junk and says how many went", async () => {
    const demo = new DemoBackend();
    await expect(demo.emptyFolder("acc-private:inbox")).rejects.toThrow(/trash/);
    const inbox = await demo.listThreads({
      view: { kind: "folder", accountId: "acc-private", folderId: "acc-private:inbox" },
      filter: "all",
      conversations: false,
      limit: 2,
    });
    await demo.trash(inbox.threads.map((thread) => thread.id.slice(2)));
    const trash = (await demo.listFolders("acc-private")).find((f) => f.role === "trash")!;
    expect(trash.total).toBe(2);
    expect(await demo.emptyFolder(trash.id)).toBe(2);
    expect(await demo.emptyFolder(trash.id)).toBe(0);
    expect((await demo.listFolders("acc-private")).find((f) => f.role === "trash")!.total).toBe(0);
  });
});

/** One mailbox's inbox, one mail per row. */
const inbox = (accountId: string) => ({
  view: { kind: "folder" as const, accountId, folderId: `${accountId}:inbox` },
  filter: "all" as const,
  conversations: false,
  limit: 50,
});

describe("DemoBackend assistant", () => {
  it("has the server's assistant for the UwUMail account and this device's for the other", async () => {
    const demo = new DemoBackend();
    const scopes = await demo.assistScopes();
    expect(scopes.map((scope) => [scope.id, scope.accountIds])).toEqual([
      ["acc-private", ["acc-private"]],
      ["device", ["acc-support", "acc-studio", "acc-studio-team"]],
    ]);
    expect((await demo.assistProviders("acc-private"))[0]!.scope).toBe("server");
    expect((await demo.assistProviders("device"))[0]!.kind).toBe("ollama");
    expect((await demo.assistFeatures("acc-studio"))?.summarize).toBe(true);
    await expect(demo.createAssistProvider("device", { name: "C", kind: "chatgpt" })).rejects.toThrow();
  });

  it("finds events in a mail and loses its features without a provider", async () => {
    const demo = new DemoBackend();
    const { threads } = await demo.listThreads(inbox("acc-private"));
    const { messages } = await demo.getThread(threads[0]!.id, false);
    // The UwUMail account's server gets the mail only once the person agreed.
    const refused = await demo.extractEvents(messages[0]!.id, false).catch((error: unknown) => error);
    expect(refused).toMatchObject({ code: "consent_required", consent: { destination: "server:acc-private" } });
    expect(await demo.assistDestination("acc-private", "extractEvents")).toMatchObject({ granted: false });
    await demo.grantAssistConsent("server:acc-private", "uwumail.example");
    const result = await demo.extractEvents(messages[0]!.id, false);
    expect(Array.isArray(result.events)).toBe(true);
    expect((await demo.assistConsents()).map((consent) => consent.destination)).toEqual(["server:acc-private"]);
    await demo.revokeAssistConsent("server:acc-private");
    await expect(demo.extractEvents(messages[0]!.id, false)).rejects.toMatchObject({ code: "consent_required" });
    // This device's Ollama runs on this computer: nothing to agree to.
    expect(await demo.assistDestination("device", "summarize")).toBeNull();
    await demo.deleteAssistProvider("device", "d1");
    expect(await demo.assistFeatures("acc-studio")).toBeNull();
  });

  it("puts keywords on mail and shows them in the list", async () => {
    const demo = new DemoBackend();
    const { threads } = await demo.listThreads(inbox("acc-studio"));
    const { messages } = await demo.getThread(threads[0]!.id, false);
    await demo.setKeywords([messages[0]!.id], { travel: true });
    const again = await demo.listThreads(inbox("acc-studio"));
    expect(again.threads.find((thread) => thread.id === threads[0]!.id)?.keywords).toContain("travel");
  });
});

describe("DemoBackend shared mailboxes", () => {
  it("nests the studio's shared mailbox and keeps a removed one away", async () => {
    const demo = new DemoBackend();
    const accounts = await demo.listAccounts();
    expect(accounts.map((a) => [a.id, a.parentId ?? null])).toEqual([
      ["acc-private", null],
      ["acc-support", "acc-private"],
      ["acc-studio", null],
      ["acc-studio-team", "acc-studio"],
    ]);
    const { threads } = await demo.listThreads(inbox("acc-studio-team"));
    expect(threads.length).toBeGreaterThan(0);

    await demo.removeAccount("acc-studio-team");
    expect((await demo.findSharedMailboxes("acc-studio")).added).toEqual([]);
    expect((await demo.listAccounts()).some((a) => a.parentId === "acc-studio")).toBe(false);

    const added = await demo.addSharedMailbox("acc-studio", "team@pixelstudio.example", "Team");
    expect(added.parentId).toBe("acc-studio");
    await expect(demo.addSharedMailbox("acc-studio", "team@pixelstudio.example")).rejects.toThrow(/already/);
    await expect(demo.addSharedMailbox("acc-private", "x@pixelstudio.example")).rejects.toThrow();
  });

  it("takes shared mailboxes along with their account unless asked to keep them", async () => {
    const demo = new DemoBackend();
    await demo.removeAccount("acc-studio", { keepShared: true });
    expect((await demo.listAccounts()).map((a) => [a.id, a.parentId ?? null])).toEqual([
      ["acc-private", null],
      ["acc-support", "acc-private"],
      ["acc-studio-team", null],
    ]);
    const again = new DemoBackend();
    await again.removeAccount("acc-studio");
    expect((await again.listAccounts()).map((a) => a.id)).toEqual(["acc-private", "acc-support"]);
  });
});

describe("DemoBackend assignments", () => {
  it("assigns mail to one person at a time and marks it done", async () => {
    const demo = new DemoBackend();
    const { threads } = await demo.listThreads(inbox("acc-support"));
    const thread = threads.find((each) => each.keywords?.includes("zugewiesen:leni_wanders"))!;
    const { messages } = await demo.getThread(thread.id, false);
    const ids = messages.map((m) => m.id);
    await demo.setAssignee(ids, "zugewiesen:mini");
    await demo.setDone(ids, true);
    const again = (await demo.listThreads(inbox("acc-support"))).threads.find((each) => each.id === thread.id);
    expect(again?.keywords).toEqual(["erledigt", "zugewiesen:mini"]);
    await demo.setAssignee(ids, null);
    await demo.setDone(ids, false);
    const cleared = (await demo.listThreads(inbox("acc-support"))).threads.find((each) => each.id === thread.id);
    expect(cleared?.keywords ?? []).toEqual([]);
  });
});
