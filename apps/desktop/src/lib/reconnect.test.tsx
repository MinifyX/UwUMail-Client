import "@/test/dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderHook } from "@testing-library/react";
import type { ReactNode } from "react";
import { describe, expect, it, vi } from "vitest";
import type { Account } from "@/backend/types";
import { queryKeys } from "@/lib/queries";
import { RESUME_SYNC_AFTER, reconnectOffline, useReconnectWhenBack } from "./reconnect";

const syncNow = vi.fn(() => Promise.resolve());
vi.mock("@/backend/backend", async (original) => ({
  ...(await original<typeof import("@/backend/backend")>()),
  backend: () => ({ syncNow }),
}));

const account = (state: string) => ({ status: { state } }) as unknown as Account;

describe("reconnectOffline", () => {
  it("syncs right away only while an account is offline", () => {
    const sync = vi.fn(() => Promise.resolve());
    reconnectOffline([account("idle"), account("syncing")], sync);
    reconnectOffline(undefined, sync);
    expect(sync).not.toHaveBeenCalled();
    reconnectOffline([account("idle"), account("offline")], sync);
    expect(sync).toHaveBeenCalledOnce();
  });
});

describe("useReconnectWhenBack", () => {
  it("retries offline accounts when the window comes to the front, until unmounted", () => {
    const client = new QueryClient();
    client.setQueryData(queryKeys.accounts, [account("offline")]);
    const wrapper = ({ children }: { children: ReactNode }) => (
      <QueryClientProvider client={client}>{children}</QueryClientProvider>
    );
    const { unmount } = renderHook(() => useReconnectWhenBack(), { wrapper });
    window.dispatchEvent(new Event("focus"));
    expect(syncNow).toHaveBeenCalledOnce();
    unmount();
    window.dispatchEvent(new Event("focus"));
    expect(syncNow).toHaveBeenCalledOnce();
  });
});

describe("useReconnectWhenBack on a phone", () => {
  const show = (state: "hidden" | "visible") => {
    Object.defineProperty(document, "visibilityState", { value: state, configurable: true });
    document.dispatchEvent(new Event("visibilitychange"));
  };

  it("syncs when the app comes back after a while, though every mailbox still looks online", () => {
    vi.useFakeTimers();
    syncNow.mockClear();
    const client = new QueryClient();
    client.setQueryData(queryKeys.accounts, [account("idle")]);
    const wrapper = ({ children }: { children: ReactNode }) => (
      <QueryClientProvider client={client}>{children}</QueryClientProvider>
    );
    const { unmount } = renderHook(() => useReconnectWhenBack(true), { wrapper });
    // A quick app switch: no full sync.
    show("hidden");
    vi.advanceTimersByTime(5_000);
    show("visible");
    expect(syncNow).not.toHaveBeenCalled();
    show("hidden");
    vi.advanceTimersByTime(RESUME_SYNC_AFTER);
    show("visible");
    expect(syncNow).toHaveBeenCalledOnce();
    unmount();
    vi.useRealTimers();
  });
});
