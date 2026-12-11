import "@/test/dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { i18n } from "@/i18n";
import type { Account, AccountVacation, Vacation } from "@/backend/types";
import { Vacations } from "./Vacations";

const account = (id: string, email: string, auth: Account["auth"], protocol: Account["protocol"]): Account => ({
  id,
  name: email,
  email,
  displayName: "Mini",
  color: "pink",
  auth,
  status: { state: "idle" },
  protocol,
  protocols: [protocol],
});

const off: Vacation = { enabled: false, from: null, to: null, subject: null, text: "", external: null };
let saved: { accountId: string; vacation: Vacation }[] = [];
const fake = {
  listAccounts: async () => [
    account("u", "mini@example.net", "password", "jmap"),
    account("g", "mini@example.com", "google", "imap"),
  ],
  vacations: async (): Promise<AccountVacation[]> => [
    { accountId: "u", support: "jmap", vacation: off, error: null },
    { accountId: "g", support: "google", vacation: null, error: null },
  ],
  saveVacation: async (accountId: string, vacation: Vacation): Promise<AccountVacation> => {
    saved.push({ accountId, vacation });
    return { accountId, support: "jmap", vacation, error: null };
  },
};

vi.mock("@/backend/backend", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@/backend/backend")>()),
  backend: () => fake,
}));

describe("out-of-office replies", () => {
  beforeAll(async () => {
    await i18n.changeLanguage("en");
  });
  afterEach(() => {
    cleanup();
    saved = [];
  });

  it("switches a mailbox's reply on and says where the others are set", async () => {
    render(
      <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
        <Vacations />
      </QueryClientProvider>,
    );
    expect(await screen.findByText("Gmail sets it in Gmail's settings.")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: /mini@example\.net/ }));
    fireEvent.click(screen.getByRole("switch", { name: "Turn on the out-of-office reply" }));
    // On without a text: nothing to send yet.
    expect((screen.getByRole("button", { name: "Save" }) as HTMLButtonElement).disabled).toBe(true);
    fireEvent.change(screen.getByLabelText("Text"), { target: { value: "Back in January." } });
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(saved).toHaveLength(1));
    expect(saved[0]).toEqual({
      accountId: "u",
      vacation: { ...off, enabled: true, text: "Back in January." },
    });
    expect(await screen.findByText("On")).toBeTruthy();
  });
});
