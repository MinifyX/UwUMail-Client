import { describe, expect, it } from "vitest";
import { isSendingService } from "./sendingServices";

describe("isSendingService", () => {
  it("knows the services and nothing else", () => {
    expect(isSendingService("No-Reply@Sendcloud.com")).toBe(true);
    expect(isSendingService("call@shop.example")).toBe(false);
  });
});
