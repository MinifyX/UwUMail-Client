import "@/test/dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import type { Message, ShipmentRecognition, ThreadDetail } from "@/backend/types";
import { backend, loadBackend } from "@/backend/backend";
import { i18n } from "@/i18n";
import { useToasts } from "@/state/toasts";
import { useUi } from "@/state/ui";
import { RecognizeParcelDialogs, useRecognize } from "../shipments/RecognizeParcel";
import { MobileReader } from "./MobileReader";

vi.mock("../mail/MessageBody", async (original) => ({
  ...(await original<typeof import("../mail/MessageBody")>()),
  MessageBody: () => null,
}));

const mail: Message = {
  id: "m1",
  threadId: "t1",
  accountId: "acc",
  folderId: "inbox",
  from: { name: "Paketdienst", email: "ankuendigung@carrier.example" },
  to: [{ email: "mini@uwumail.example" }],
  cc: [],
  replyTo: [],
  subject: "Ihre Sendung ist unterwegs",
  date: "2026-12-23T03:34:00Z",
  flags: { seen: true, flagged: false, answered: false, draft: false },
  snippet: "",
  bodyHtml: null,
  bodyText: "Frohe Weihnachten",
  hasRemoteContent: false,
  attachments: [],
};
const detail: ThreadDetail = {
  thread: {
    id: "t1",
    accountIds: ["acc"],
    subject: mail.subject,
    participants: [mail.from],
    snippet: "",
    lastDate: mail.date,
    messageCount: 1,
    unreadCount: 0,
    flagged: false,
    hasAttachments: false,
    hasDraft: false,
  },
  messages: [mail],
};

let recognition: ShipmentRecognition = {
  shipment: null,
  created: false,
  suggestion: { carrier: "dpd", merchant: "Beispielshop" },
  learnedSender: "ankuendigung@carrier.example",
};
// The demo backend for everything else; the mail, its mailbox's parcel switch and the parcel calls are this test's.
function fake(thread: ThreadDetail) {
  const demo = backend();
  return {
    getThread: vi.spyOn(demo, "getThread").mockResolvedValue(thread),
    blockSender: vi
      .spyOn(demo, "blockSender")
      .mockImplementation(async (entry) => ({ entry, serverId: null }) as Awaited<ReturnType<typeof demo.blockSender>>),
    shipmentAccounts: vi
      .spyOn(demo, "shipmentAccounts")
      .mockResolvedValue([{ accountId: "acc", on: true, switchable: true, recognize: true }]),
    recognizeShipment: vi.spyOn(demo, "recognizeShipment").mockImplementation(async () => recognition),
    undoRecognizeShipment: vi.spyOn(demo, "undoRecognizeShipment").mockResolvedValue(),
    createShipment: vi.spyOn(demo, "createShipment").mockResolvedValue("s1"),
  };
}

function show(thread = detail) {
  const calls = fake(thread);
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={client}>
      <MobileReader threadId="t1" />
      <RecognizeParcelDialogs />
    </QueryClientProvider>,
  );
  return calls;
}

async function openMenu() {
  fireEvent.click(await screen.findByRole("button", { name: "More" }));
  return screen.findByRole("dialog", { name: "Actions for this mail" });
}

// The first render loads the reader and the demo data, which takes a while on a cold run.
describe("MobileReader", { timeout: 20_000 }, () => {
  beforeAll(async () => {
    await loadBackend();
    await i18n.changeLanguage("en");
  });
  afterEach(() => {
    cleanup();
    vi.restoreAllMocks();
    useUi.setState({ selectedThreadId: null, visibleThreadIds: [] });
    useToasts.setState({ toasts: [] });
  });

  it("has four big icons at the bottom, named but without text", async () => {
    show();
    const bar = await screen.findByRole("toolbar", { name: "Actions" });
    const buttons = within(bar).getAllByRole("button");
    expect(buttons.map((button) => button.getAttribute("aria-label"))).toEqual(["Delete", "Archive", "Move", "Reply"]);
    expect(bar.textContent).toBe("");
  });

  it("puts the date under the sender, where chips beside it can't push it out", async () => {
    show();
    const time = await screen.findByText((_, element) => element?.tagName === "TIME");
    const sender = screen.getByText("ankuendigung@carrier.example");
    // Same column as the sender's name and address, not the chips' row on the right.
    expect(time.closest("div")).toBe(sender.closest("p")!.parentElement);
    expect(time.closest("article")!.className).not.toContain("rounded");
  });

  it("steps through the list from the top, and not past its ends", async () => {
    useUi.setState({ selectedThreadId: "t1", visibleThreadIds: ["t1", "t2"] });
    show();
    const previous = await screen.findByRole("button", { name: "Previous mail" });
    expect(previous).toHaveProperty("disabled", true);
    fireEvent.click(screen.getByRole("button", { name: "Next mail" }));
    expect(useUi.getState().selectedThreadId).toBe("t2");
  });

  it("has every action in the one menu, in groups, delete last", async () => {
    show();
    const menu = await openMenu();
    const rows = within(menu)
      .getAllByRole("button")
      .map((button) => button.textContent)
      .filter((text) => text && text !== "");
    for (const name of ["Reply", "Reply all", "Forward", "Archive", "Move", "Spam", "Recognize as parcel"])
      expect(rows).toContain(name);
    expect(rows.at(-1)).toBe("Delete");
    // The bottom bar's actions are all in it.
    expect(rows.indexOf("Reply")).toBeLessThan(rows.indexOf("Archive"));
  });

  it("opens 'Add parcel' filled in from the mail when no number was found", async () => {
    const fake = show();
    fireEvent.click(within(await openMenu()).getByText("Recognize as parcel"));
    const question = await screen.findByRole("dialog", { name: "Recognize as parcel?" });
    fireEvent.click(within(question).getByRole("button", { name: "Recognize" }));
    await waitFor(() => expect(fake.recognizeShipment).toHaveBeenCalledWith("acc", "m1", true));
    const form = await screen.findByRole("dialog", { name: "Add shipment" });
    expect(within(form).getByDisplayValue("Beispielshop")).toBeTruthy();
    expect(within(form).getByDisplayValue("DPD")).toBeTruthy();
    fireEvent.change(within(form).getByLabelText("Tracking number"), { target: { value: "00340434161234567890" } });
    fireEvent.click(within(form).getByRole("button", { name: "Add" }));
    await waitFor(() =>
      expect(fake.createShipment).toHaveBeenCalledWith(
        expect.objectContaining({ accountId: "acc", number: "00340434161234567890", messageId: "m1" }),
      ),
    );
    // The form closes only after that; left open, it would close the next test's question.
    await waitFor(() => expect(useRecognize.getState().adding).toBeNull());
  });

  it("can be taken back from the toast", async () => {
    recognition = {
      shipment: { id: "s9", title: null, merchant: "Shop" } as ShipmentRecognition["shipment"],
      created: true,
      suggestion: null,
      learnedSender: null,
    };
    const fake = show();
    fireEvent.click(within(await openMenu()).getByText("Recognize as parcel"));
    const question = await screen.findByRole("dialog", { name: "Recognize as parcel?" });
    // The sender's later mail only counts when asked.
    fireEvent.click(within(question).getByRole("switch"));
    fireEvent.click(within(question).getByRole("button", { name: "Recognize" }));
    await waitFor(() => expect(useToasts.getState().toasts).toHaveLength(1));
    expect(fake.recognizeShipment).toHaveBeenCalledWith("acc", "m1", false);
    const toast = useToasts.getState().toasts[0]!;
    expect(toast.message).toBe("Recognized as parcel: Shop");
    toast.action!.run();
    await waitFor(() => expect(fake.undoRecognizeShipment).toHaveBeenCalledWith("acc", "m1", false));
  });

  it("offers to forget a taught sender when 'Add parcel' is cancelled", async () => {
    recognition = {
      shipment: null,
      created: false,
      suggestion: null,
      learnedSender: "ankuendigung@carrier.example",
    };
    const fake = show();
    fireEvent.click(within(await openMenu()).getByText("Recognize as parcel"));
    const question = await screen.findByRole("dialog", { name: "Recognize as parcel?" });
    fireEvent.click(within(question).getByRole("button", { name: "Recognize" }));
    const form = await screen.findByRole("dialog", { name: "Add shipment" });
    fireEvent.click(within(form).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(useToasts.getState().toasts).toHaveLength(1));
    useToasts.getState().toasts[0]!.action!.run();
    await waitFor(() => expect(fake.undoRecognizeShipment).toHaveBeenCalledWith("acc", "m1", true));
  });

  it("acts on an older mail when its header is held: blocks that sender", async () => {
    const older: Message = {
      ...mail,
      id: "m0",
      from: { name: "Shop", email: "news@shop.example" },
      flags: { ...mail.flags, seen: false },
    };
    const fake = show({ ...detail, messages: [older, mail] });
    // The long press's way in for keyboards and screen readers.
    fireEvent.click(await screen.findByRole("button", { name: "Actions for this mail from Shop" }));
    const menu = await screen.findByRole("dialog", { name: "Actions for this mail from Shop" });
    fireEvent.click(within(menu).getByText("Block news@shop.example"));
    await waitFor(() => expect(fake.blockSender).toHaveBeenCalledWith("news@shop.example", "acc"));
  });
});
