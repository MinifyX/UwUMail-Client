import "@/test/dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import type { Account, UwuDocsPatch, UwuDocsStatus } from "@/backend/types";
import { nextFiling } from "@/backend/demo-uwudocs";
import { i18n } from "@/i18n";
import { AccountUwudocs } from "./AccountUwudocs";

const NONE: UwuDocsStatus = {
  connected: false,
  kind: null,
  url: null,
  organizationId: null,
  lastError: null,
  lastSentAt: null,
};
let status = NONE;
let kinds = ["uwudocs", "paperless", "papra"];
const setUwudocs = vi.fn(async (_accountId: string, patch: UwuDocsPatch) => (status = nextFiling(status, patch)));

vi.mock("@/backend/backend", async (original) => ({
  ...(await original<typeof import("@/backend/backend")>()),
  backend: () => ({ uwudocsStatus: async () => status, setUwudocs }),
}));
vi.mock("../masked/useMasked", () => ({
  useServerAccountFeatures: () => ({ data: [{ accountId: "a1", uwudocs: kinds }] }),
}));

const account = { id: "a1", email: "mini@example.org" } as Account;
const show = () =>
  render(
    <QueryClientProvider client={new QueryClient()}>
      <AccountUwudocs account={account} />
    </QueryClientProvider>,
  );
const type = (label: RegExp, value: string) => fireEvent.change(screen.getByLabelText(label), { target: { value } });
const submit = (name: string) => fireEvent.submit(screen.getByRole("button", { name }).closest("form")!);

describe("a mailbox's document service", () => {
  beforeAll(async () => void (await i18n.changeLanguage("en")));
  beforeEach(() => {
    vi.clearAllMocks();
    status = NONE;
    kinds = ["uwudocs", "paperless", "papra"];
  });
  afterEach(cleanup);

  it("connects Papra with address, token and organization, and forgets a token when the service changes", async () => {
    show();
    fireEvent.click(await screen.findByText("Paperless-ngx"));
    type(/^API token/, "paperless-token");
    fireEvent.click(screen.getByText("Papra"));
    expect((screen.getByLabelText(/^API token/) as HTMLInputElement).value).toBe("");
    type(/^Address/, " https://papra.example.com ");
    type(/^API token/, "papra-token");
    type(/^Organization ID/, "org_1");
    submit("Connect");
    await screen.findByText(/Connected to Papra/);
    expect(setUwudocs).toHaveBeenCalledWith("a1", {
      kind: "papra",
      url: "https://papra.example.com",
      token: "papra-token",
      organizationId: "org_1",
    });
    // Its address can't change alone: that would send the stored token elsewhere.
    expect(screen.queryByLabelText(/address/i)).toBeNull();
  });

  it("keeps the keyboard's place when the button it pressed goes away", async () => {
    show();
    fireEvent.click(await screen.findByText("Paperless-ngx"));
    type(/^Address/, "https://paperless.example.com");
    type(/^API token/, "token");
    screen.getByRole("button", { name: "Connect" }).focus();
    submit("Connect");
    await screen.findByText(/Connected to Paperless-ngx/);
    await waitFor(() => expect(document.activeElement?.id).toBe("uwudocs-a1-title"));
  });

  it("offers only the code where the server knows UwUDocs alone, and changes its address later", async () => {
    kinds = ["uwudocs"];
    show();
    await screen.findByLabelText(/^Pairing code/);
    expect(screen.queryByText("Papra")).toBeNull();
    type(/^Pairing code/, "uwudocs1:abc");
    submit("Connect");
    await screen.findByText(/Connected to UwUDocs/);
    expect(setUwudocs).toHaveBeenLastCalledWith("a1", { code: "uwudocs1:abc" });
    type(/^New address/, "https://docs.example.org");
    submit("Save address");
    await waitFor(() => expect(setUwudocs).toHaveBeenLastCalledWith("a1", { url: "https://docs.example.org" }));
  });
});
