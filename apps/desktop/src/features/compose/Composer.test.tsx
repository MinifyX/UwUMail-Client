import "@/test/dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, expect, it, vi } from "vitest";
import { i18n } from "@/i18n";
import { useSettings } from "@/state/settings";
import { useToasts } from "@/state/toasts";
import { useUi } from "@/state/ui";
import { Composer } from "./Composer";
import { loadLocalDrafts } from "./localDraft";

const fake = vi.hoisted(() => ({ send: vi.fn(), saveDraft: vi.fn() }));

vi.mock("@/backend/backend", async (original) => ({
  ...(await original<typeof import("@/backend/backend")>()),
  // Whatever else the composer asks for stays unanswered.
  backend: () =>
    new Proxy(fake as Record<string, unknown>, {
      get: (target, name: string) =>
        target[name] ?? (name === "subscribe" ? () => () => {} : () => new Promise(() => {})),
    }),
}));
vi.mock("@/components/nyu/cameo", () => ({ playNyu: vi.fn() }));

const restore = {
  mode: "new" as const,
  accountId: "a",
  to: [{ email: "friend@example.org" }],
  cc: [],
  bcc: [],
  subject: "Hello",
  html: "<p>Hi</p>",
};

beforeAll(async () => {
  await i18n.changeLanguage("en");
});

beforeEach(() => {
  localStorage.clear();
  fake.send.mockReset();
  fake.saveDraft.mockReset().mockReturnValue(new Promise(() => {}));
  useSettings.setState({ undoSendSeconds: 0 });
  useUi.getState().openCompose({ mode: "new", restore });
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Composer />
    </QueryClientProvider>,
  );
});

afterEach(() => {
  cleanup();
  useUi.getState().closeCompose();
});

const sendByKey = () => fireEvent.keyDown(screen.getByRole("dialog"), { key: "Enter", ctrlKey: true });

it("sends one mail however often Ctrl+Enter is pressed, and again after a failure", async () => {
  let fail = (_: Error) => {};
  fake.send.mockReturnValue(new Promise((_, reject) => (fail = reject)));
  sendByKey();
  sendByKey();
  await waitFor(() => expect(fake.send).toHaveBeenCalled());
  sendByKey();
  // Neither closing nor throwing away takes the window from a mail that may still fail.
  fireEvent.click(screen.getByRole("button", { name: "Close" }));
  fireEvent.keyDown(screen.getByRole("dialog"), { key: "d", ctrlKey: true, shiftKey: true });
  expect(useUi.getState().compose).not.toBeNull();
  expect(fake.send).toHaveBeenCalledTimes(1);
  await act(async () => fail(new Error("Offline")));
  await screen.findByText(/Offline/);
  sendByKey();
  await waitFor(() => expect(fake.send).toHaveBeenCalledTimes(2));
});

it("leaves another draft alone that was opened while sending, and keeps the failed mail", async () => {
  let fail = (_: Error) => {};
  fake.send.mockReturnValue(new Promise((_, reject) => (fail = reject)));
  sendByKey();
  await waitFor(() => expect(fake.send).toHaveBeenCalled());
  vi.spyOn(Date, "now").mockReturnValue(1);
  act(() => useUi.getState().openCompose({ mode: "new" }));
  vi.restoreAllMocks();
  await act(async () => fail(new Error("Offline")));
  expect(useUi.getState().compose?.key).toBe(1);
  expect(loadLocalDrafts()).toMatchObject([{ subject: "Hello", savedToServer: false }]);
  expect(useToasts.getState().toasts.some((toast) => toast.message.includes("Offline"))).toBe(true);
});

it("takes the focus along when it is minimised and reopened", () => {
  const minimise = screen.getAllByRole("button", { name: "Minimize" })[0]!;
  minimise.focus();
  fireEvent.click(minimise);
  const bar = screen.getByRole("button", { name: /Hello/ });
  expect(document.activeElement).toBe(bar);
  fireEvent.click(bar);
  expect(screen.getByRole("dialog").contains(document.activeElement)).toBe(true);
});

it("attaches the readable files and names the others", async () => {
  vi.spyOn(FileReader.prototype, "readAsDataURL").mockImplementation(function (this: FileReader, file) {
    const failed = (file as File).name === "gone.txt";
    if (!failed) Object.defineProperty(this, "result", { value: "data:;base64,YQ==" });
    queueMicrotask(() => (failed ? this.onerror : this.onload)?.call(this, {} as ProgressEvent<FileReader>));
  });
  const input = document.querySelector("input[type=file]")!;
  fireEvent.change(input, { target: { files: [new File(["a"], "kept.txt"), new File(["b"], "gone.txt")] } });
  await screen.findByText("kept.txt");
  expect(screen.queryByText("gone.txt")).toBeNull();
  expect(useToasts.getState().toasts.at(-1)?.message).toContain("gone.txt");
  vi.restoreAllMocks();
});
