import { describe, expect, it, vi } from "vitest";
import type { Account } from "@/backend/types";
import { reconnectOffline } from "./reconnect";

const account = (state: string) => ({ status: { state } }) as unknown as Account;

describe("reconnectOffline", () => {
  it("syncs right away only while an account is offline", () => {
    const syncNow = vi.fn(() => Promise.resolve());
    reconnectOffline([account("idle"), account("syncing")], syncNow);
    reconnectOffline(undefined, syncNow);
    expect(syncNow).not.toHaveBeenCalled();
    reconnectOffline([account("idle"), account("offline")], syncNow);
    expect(syncNow).toHaveBeenCalledOnce();
  });
});
