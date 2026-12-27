import { beforeEach, describe, expect, it, vi } from "vitest";
import { type Backend, BackendError } from "@/backend/backend";
import type { DraftContent } from "@/backend/types";
import { useUi } from "@/state/ui";
import { clearLocalDraft, loadLocalDrafts, markLocalDraftSaved, saveLocalDraft } from "./localDraft";
import { reopenSavedDraft, restoreLocalDrafts } from "./openDraft";

const KEY = "uwumail.phoneDraft";

const fake = {
  openDraft: vi.fn<(messageId: string) => Promise<DraftContent>>(),
  saveDraft: vi.fn<Backend["saveDraft"]>(),
};
const loadLocalDraft = () => loadLocalDrafts().at(-1) ?? null;

vi.mock("@/backend/backend", async (original) => ({
  ...(await original<typeof import("@/backend/backend")>()),
  backend: () => fake,
}));

function writeDraft(localId = "1") {
  saveLocalDraft({
    localId,
    mode: "reply",
    accountId: "a",
    to: [{ email: "friend@example.org" }],
    cc: [],
    bcc: [{ email: "secret@example.org" }],
    subject: "Private",
    html: "<p>Only for me</p><blockquote>The quoted mail</blockquote>",
    inReplyTo: "m1",
    savedToServer: false,
  });
}

beforeEach(() => {
  localStorage.clear();
  fake.openDraft.mockReset();
  fake.saveDraft.mockReset();
  useUi.getState().closeCompose();
});

describe("the draft kept on this device", () => {
  it("keeps only the draft's id once it is in the Drafts folder", () => {
    writeDraft();
    markLocalDraftSaved("1", "key@example.org", "m7");
    const raw = localStorage.getItem(KEY)!;
    expect(raw).not.toContain("friend@example.org");
    expect(raw).not.toContain("secret@example.org");
    expect(raw).not.toContain("Private");
    expect(raw).not.toContain("quoted mail");
    expect(loadLocalDraft()).toMatchObject({ messageId: "m7", draftKey: "key@example.org", savedToServer: true });
  });

  it("keeps the whole copy when the account names no id", () => {
    writeDraft();
    markLocalDraftSaved("1", "key@example.org");
    expect(loadLocalDraft()).toMatchObject({ subject: "Private", savedToServer: true, draftKey: "key@example.org" });
  });

  it("keeps the whole copy while it isn't saved", () => {
    writeDraft();
    expect(loadLocalDraft()).toMatchObject({ subject: "Private", savedToServer: false });
  });

  it("brings back nothing for an empty copy", () => {
    saveLocalDraft({
      localId: "1",
      mode: "new",
      accountId: "a",
      to: [],
      cc: [],
      bcc: [],
      subject: "",
      html: "<p><br></p>",
    });
    expect(loadLocalDraft()).toBeNull();
  });
});

describe("a draft kept as its id", () => {
  it("opens again from the account, as a bar", async () => {
    fake.openDraft.mockResolvedValue({
      accountId: "a",
      fromEmail: null,
      draftKey: "key@example.org",
      to: [{ email: "friend@example.org" }],
      cc: [],
      bcc: [],
      subject: "Private",
      html: "<p>Only for me</p>",
      inReplyTo: null,
      attachments: [],
    });
    await reopenSavedDraft("m7", "1");
    expect(fake.openDraft).toHaveBeenCalledWith("m7");
    const ui = useUi.getState();
    expect(ui.compose?.restore).toMatchObject({ subject: "Private", draftKey: "key@example.org", savedToServer: true });
    expect(ui.composeMinimized).toBe(true);
  });

  it("is forgotten when the draft is gone", async () => {
    writeDraft();
    markLocalDraftSaved("1", "key@example.org", "m7");
    fake.openDraft.mockRejectedValue(new BackendError("not_found", "This draft no longer exists."));
    await reopenSavedDraft("m7", "1");
    expect(loadLocalDraft()).toBeNull();
    expect(useUi.getState().compose).toBeNull();
  });

  it("stays for next time when the account can't be reached", async () => {
    writeDraft();
    markLocalDraftSaved("1", "key@example.org", "m7");
    fake.openDraft.mockRejectedValue(new BackendError("connection_failed", "Offline"));
    await reopenSavedDraft("m7", "1");
    expect(loadLocalDraft()).toMatchObject({ messageId: "m7" });
  });
});

describe("several drafts at once", () => {
  const ids = () => loadLocalDrafts().map((draft) => draft.localId);

  it("keep their own copy each", () => {
    writeDraft("1");
    writeDraft("2");
    // The first one reaches the Drafts folder while the second is being written.
    markLocalDraftSaved("1", "key@example.org", "m7");
    expect(ids()).toEqual(["2"]);
    writeDraft("3");
    clearLocalDraft("3");
    expect(ids()).toEqual(["2"]);
  });

  it("all come back: the newest as a bar, the others in the Drafts folder", async () => {
    writeDraft("1");
    writeDraft("2");
    writeDraft("3");
    fake.saveDraft.mockResolvedValueOnce({ draftKey: "k", savedAt: "2026-01-01T00:00:00Z", messageId: "m1" });
    fake.saveDraft.mockRejectedValueOnce(new BackendError("connection_failed", "Offline"));
    restoreLocalDrafts(false);
    const ui = useUi.getState();
    expect(ui.compose?.restore?.localId).toBe("3");
    expect(ui.composeMinimized).toBe(true);
    // The one that couldn't be filed waits for the next start.
    await vi.waitFor(() => expect(ids()).toEqual(["2", "3"]));
    expect(fake.saveDraft).toHaveBeenCalledTimes(2);
  });

  it("read the single draft of an older version", () => {
    localStorage.setItem(
      KEY,
      JSON.stringify({ mode: "new", accountId: "a", to: [], cc: [], bcc: [], subject: "Old", html: "" }),
    );
    expect(loadLocalDrafts()).toMatchObject([{ subject: "Old" }]);
  });
});
