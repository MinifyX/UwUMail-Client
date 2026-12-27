import { QueryClient } from "@tanstack/react-query";
import { expect, it, vi } from "vitest";
import { BackendError } from "@/backend/backend";
import { useToasts } from "@/state/toasts";
import { sendToUwudocs } from "./useUwudocs";

const send = vi.hoisted(() => vi.fn());
vi.mock("@/backend/backend", async (original) => ({
  ...(await original<typeof import("@/backend/backend")>()),
  backend: () => ({ sendToUwudocs: send }),
}));

it("offers to file something again, but not once the service itself refuses a second copy", async () => {
  send.mockRejectedValue(new BackendError("already_filed", "filed"));
  const last = () => useToasts.getState().toasts.at(-1);
  await sendToUwudocs(new QueryClient(), "Papra", "e1");
  expect(last()?.action).toBeDefined();
  await sendToUwudocs(new QueryClient(), "Papra", "e1", undefined, true);
  expect(last()).toMatchObject({ tone: "info", action: undefined });
});
