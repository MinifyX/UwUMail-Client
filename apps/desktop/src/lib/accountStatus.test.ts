import { QueryClient, QueryObserver } from "@tanstack/react-query";
import { describe, expect, it } from "vitest";
import type { Account } from "@/backend/types";
import { accountStatusChanged, queryKeys } from "./queries";

const account = (state: "idle" | "offline" | "syncing") => ({ id: "a", status: { state } }) as unknown as Account;

/** A query shown on screen, counting how often it was asked. */
function shown(client: QueryClient, queryKey: readonly unknown[], fail = false) {
  const asked = { count: 0 };
  const observer = new QueryObserver(client, {
    queryKey,
    queryFn: async () => {
      asked.count += 1;
      if (fail) throw new Error("offline");
      return [];
    },
    retry: false,
    staleTime: Infinity,
  });
  observer.subscribe(() => {});
  return asked;
}

const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

describe("accountStatusChanged", () => {
  it("asks again what failed, and what was asked while the mailbox was offline, once it is back", async () => {
    const client = new QueryClient();
    client.setQueryData(queryKeys.accounts, [account("offline")]);
    const failed = shown(client, ["space", "tasks"], true);
    const contacts = shown(client, queryKeys.contacts);
    const news = shown(client, ["news", "items"]);
    await settle();
    expect([failed.count, contacts.count, news.count]).toEqual([1, 1, 1]);

    // Syncing is not back yet.
    accountStatusChanged(client, "a", { state: "syncing" });
    await settle();
    expect([failed.count, contacts.count]).toEqual([1, 1]);

    accountStatusChanged(client, "a", { state: "idle" });
    await settle();
    // The failed one and the contacts (left out while offline) again; a list that loaded fine stays.
    expect([failed.count, contacts.count, news.count]).toEqual([2, 2, 1]);

    // An ordinary sync later (the list of mailboxes says idle by then) asks nothing again: a list
    // failing for good isn't retried on every sync.
    client.setQueryData(queryKeys.accounts, [account("idle")]);
    accountStatusChanged(client, "a", { state: "idle" });
    await settle();
    expect([failed.count, contacts.count]).toEqual([2, 2]);
  });

  it("asks again once a mailbox is idle for the first time after the start, never offline before", async () => {
    const client = new QueryClient();
    client.setQueryData(queryKeys.accounts, [{ id: "b", status: { state: "syncing" } } as unknown as Account]);
    const shipments = shown(client, queryKeys.shipments);
    await settle();
    accountStatusChanged(client, "b", { state: "idle" });
    await settle();
    expect(shipments.count).toBe(2);
    accountStatusChanged(client, "b", { state: "idle" });
    await settle();
    expect(shipments.count).toBe(2);
  });
});
