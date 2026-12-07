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
    const banner = await screen.findByText("2 approvals wait for you");
    fireEvent.click(banner);
    expect(useUi.getState().approvalsOpen).toBe(true);
    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByText("Waiting for you")).toBeTruthy();
    expect(within(dialog).getByText("Last 7 days")).toBeTruthy();
    expect(dialog.querySelectorAll("[data-approval]")).toHaveLength(3);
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
