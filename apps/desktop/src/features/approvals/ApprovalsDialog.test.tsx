import "@/test/dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { DemoApprovals } from "@/backend/demo-approvals";
import type { McpApproval } from "@/backend/types";
import { i18n } from "@/i18n";
import { useUi } from "@/state/ui";
import { ApprovalsBanner } from "./ApprovalsBanner";
import { ApprovalsDialog, formatDuration } from "./ApprovalsDialog";

let approvals = new DemoApprovals();

const fake = {
  listAccounts: vi.fn(async () => [{ id: "acc-private", email: "mini@uwumail.test" }]),
  mcpApprovals: vi.fn(async () => approvals.list()),
  mcpApproval: vi.fn(async (accountId: string, approvalId: string) => approvals.get(accountId, approvalId)),
  decideMcpApproval: vi.fn(async (accountId: string, approvalId: string, approve: boolean) =>
    approvals.decide(accountId, approvalId, approve),
  ),
};

vi.mock("@/backend/backend", async (original) => ({
  ...(await original<typeof import("@/backend/backend")>()),
  backend: () => fake,
}));

function show() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={client}>
      <ApprovalsBanner />
      <ApprovalsDialog />
    </QueryClientProvider>,
  );
}

beforeAll(async () => {
  await i18n.changeLanguage("en");
});

beforeEach(() => {
  approvals = new DemoApprovals();
  vi.clearAllMocks();
  useUi.setState({ approvalsOpen: false, approvalFocus: null });
});

afterEach(cleanup);

describe("approvals of AI assistants", () => {
  it("shows a banner while some wait, and the list behind it", async () => {
    show();
    const banner = await screen.findByText("3 approvals wait for you");
    fireEvent.click(banner);
    expect(useUi.getState().approvalsOpen).toBe(true);
    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByText("Waiting for you")).toBeTruthy();
    expect(within(dialog).getByText("Last 7 days")).toBeTruthy();
    expect(dialog.querySelectorAll("[data-approval]")).toHaveLength(4);
  });

  it("shows no banner when nothing waits", async () => {
    fake.mcpApprovals.mockResolvedValueOnce([]);
    show();
    await waitFor(() => expect(fake.mcpApprovals).toHaveBeenCalled());
    expect(document.querySelector("[data-approvals-banner]")).toBeNull();
  });

  it("shows exactly what a mail would be, its text as plain text, and sends it on yes", async () => {
    show();
    act(() => useUi.getState().openApprovals({ accountId: "acc-private", approvalId: "q17" }));
    const dialog = await screen.findByRole("dialog");
    const detail = await within(dialog).findByText("Re: Rechnung 1234", { selector: "[data-plain-text]" });
    expect(detail).toBeTruthy();
    // Every recipient, known or not.
    const sam = dialog.querySelector('[data-person="sam@example.net"]')!;
    expect(within(sam as HTMLElement).getByText("Known")).toBeTruthy();
    const unknown = dialog.querySelector('[data-person="buchhaltung@neu-kunde.example"]')!;
    expect(within(unknown as HTMLElement).getByText("Not known")).toBeTruthy();
    // The whole text, markup left as text.
    const text = [...dialog.querySelectorAll("[data-plain-text]")].find((node) =>
      node.textContent?.includes("Hallo Sam"),
    )!;
    expect(text.textContent).toContain("<b>Das bleibt Text.</b>");
    expect(text.querySelector("b")).toBeNull();
    // Attachments with name and size.
    expect(within(dialog).getByText("Rechnung-1234.pdf")).toBeTruthy();
    expect(within(dialog).getByText("47 KB")).toBeTruthy();

    fireEvent.click(within(dialog).getByRole("button", { name: "Send" }));
    await within(dialog).findByText("Sent.");
    expect(fake.decideMcpApproval).toHaveBeenCalledWith("acc-private", "q17", true);
    expect(within(dialog).queryByRole("button", { name: "Send" })).toBeNull();
  });

  it("rejects, and says nothing happened", async () => {
    show();
    act(() => useUi.getState().openApprovals({ accountId: "acc-private", approvalId: "q16" }));
    const dialog = await screen.findByRole("dialog");
    await within(dialog).findByText("Nur heute: 20 % auf alles");
    fireEvent.click(within(dialog).getByRole("button", { name: "Reject" }));
    await within(dialog).findByText("Rejected. Nothing happened.");
    expect(fake.decideMcpApproval).toHaveBeenCalledWith("acc-private", "q16", false);
  });

  it("offers no buttons on a decided or expired approval", async () => {
    const expired: McpApproval = { ...approvals.get("acc-private", "q16"), expiresAt: "2020-01-01T00:00:00Z" };
    fake.mcpApproval.mockResolvedValueOnce(expired);
    show();
    act(() => useUi.getState().openApprovals({ accountId: "acc-private", approvalId: "q16" }));
    const dialog = await screen.findByRole("dialog");
    await within(dialog).findByText("Too late: the request expired. Nothing happened.");
    expect(within(dialog).queryByRole("button", { name: "Approve" })).toBeNull();
    expect(within(dialog).queryByRole("button", { name: "Reject" })).toBeNull();
  });

  it("shows every change of an event as plain text", async () => {
    show();
    act(() => useUi.getState().openApprovals({ accountId: "acc-private", approvalId: "q15" }));
    const dialog = await screen.findByRole("dialog");
    await within(dialog).findByText("Changes");
    const changes = dialog.querySelector("[data-approval-changes]")!;
    const items = [...changes.querySelectorAll("li")].map((item) => item.textContent);
    expect(items).toEqual([
      'locations: {"l1":{"name":"Raum 2"}} → {"l1":{"name":"Raum 4"}}',
      'description: (none) → <a href="https://pay.example">Hier bezahlen</a>',
    ]);
    // The markup stays text: no link, no element.
    expect(changes.querySelector("a")).toBeNull();
    expect(within(dialog).getByRole("button", { name: "Approve" })).toBeTruthy();
    expect(dialog.querySelector("[data-approval-only-reject]")).toBeNull();
  });

  it("offers only reject when the changes of an event can't all be shown", async () => {
    const base = approvals.get("acc-private", "q15");
    fake.mcpApproval.mockResolvedValueOnce({ ...base, details: { ...base.details, changesCut: true } });
    show();
    act(() => useUi.getState().openApprovals({ accountId: "acc-private", approvalId: "q15" }));
    const dialog = await screen.findByRole("dialog");
    await within(dialog).findByText(/Not every change of this event can be shown here/);
    expect(within(dialog).queryByRole("button", { name: "Approve" })).toBeNull();
    expect(within(dialog).getByRole("button", { name: "Reject" })).toBeTruthy();
  });

  it("offers only reject when a list shows less than would happen", async () => {
    const base = approvals.get("acc-private", "q17");
    fake.mcpApproval.mockResolvedValueOnce({ ...base, details: { ...base.details, listsCut: true } });
    show();
    act(() => useUi.getState().openApprovals({ accountId: "acc-private", approvalId: "q17" }));
    const dialog = await screen.findByRole("dialog");
    await within(dialog).findByText(/Not everything this would do can be shown here/);
    expect(within(dialog).queryByRole("button", { name: "Send" })).toBeNull();
    fireEvent.click(within(dialog).getByRole("button", { name: "Reject" }));
    await within(dialog).findByText("Rejected. Nothing happened.");
    expect(fake.decideMcpApproval).toHaveBeenCalledWith("acc-private", "q17", false);
  });

  it("shows switching the vacation reply off", async () => {
    const base = approvals.get("acc-private", "q11");
    const off: McpApproval = {
      ...base,
      id: "q20",
      kind: "vacationOff",
      status: "pending",
      summary: "",
      expiresAt: new Date(Date.now() + 3_600_000).toISOString(),
      details: { ...base.details, isEnabled: false },
    };
    fake.mcpApprovals.mockResolvedValue([off]);
    fake.mcpApproval.mockResolvedValueOnce(off);
    show();
    expect(await screen.findByText("An AI assistant waits for your approval")).toBeTruthy();
    act(() => useUi.getState().openApprovals({ accountId: "acc-private", approvalId: "q20" }));
    const dialog = await screen.findByRole("dialog");
    await within(dialog).findByText("The vacation reply will be switched off.");
    expect(within(dialog).getByText("Switch the vacation reply off")).toBeTruthy();
    expect(within(dialog).getByRole("button", { name: "Approve" })).toBeTruthy();
    fake.mcpApprovals.mockImplementation(async () => approvals.list());
  });

  it("says why it failed when the assistant may no longer do it", async () => {
    const failed: McpApproval = {
      ...approvals.get("acc-private", "q16"),
      status: "failed",
      outcome: "scope_removed",
    };
    fake.mcpApproval.mockResolvedValueOnce(failed);
    show();
    act(() => useUi.getState().openApprovals({ accountId: "acc-private", approvalId: "q16" }));
    const dialog = await screen.findByRole("dialog");
    await within(dialog).findByText(
      "Nothing happened: the assistant may no longer do this, or it is switched off for this mailbox.",
    );
    expect(within(dialog).queryByText(/scope_removed/)).toBeNull();
  });

  it("reads durations", () => {
    expect(formatDuration("PT1H30M")).toBe("1 h 30 min");
    expect(formatDuration("P1D")).toBe("1 d");
    expect(formatDuration("weird")).toBe("weird");
  });
});

describe("the demo's approvals", () => {
  it("decide once", () => {
    const demo = new DemoApprovals();
    expect(demo.decide("acc-private", "q17", false).status).toBe("declined");
    expect(() => demo.decide("acc-private", "q17", true)).toThrow();
    expect(() => demo.get("acc-private", "nope")).toThrow();
  });
});
