import { describe, expect, it, vi } from "vitest";
import { copyText } from "./clipboard";

function withClipboard(value: unknown) {
  Object.defineProperty(navigator, "clipboard", { value, configurable: true, writable: true });
}

describe("copyText", () => {
  it("uses the clipboard when the app may", async () => {
    const writeText = vi.fn(async () => {});
    withClipboard({ writeText });
    await copyText("hello");
    expect(writeText).toHaveBeenCalledWith("hello");
  });

  it("falls back to a selected field when the clipboard refuses", async () => {
    // What an Android web view does without the clipboard permission.
    withClipboard({ writeText: vi.fn(async () => Promise.reject(new Error("denied"))) });
    const exec = vi.fn(() => true);
    Object.defineProperty(document, "execCommand", { value: exec, configurable: true, writable: true });
    await copyText("hello");
    expect(exec).toHaveBeenCalledWith("copy");
    // The temporary field does not stay in the page.
    expect(document.querySelector("textarea")).toBeNull();
  });

  it("falls back when there is no clipboard at all", async () => {
    withClipboard(undefined);
    const exec = vi.fn(() => true);
    Object.defineProperty(document, "execCommand", { value: exec, configurable: true, writable: true });
    await copyText("hello");
    expect(exec).toHaveBeenCalledWith("copy");
  });

  it("says so when even the field is refused", async () => {
    withClipboard(undefined);
    Object.defineProperty(document, "execCommand", { value: vi.fn(() => false), configurable: true, writable: true });
    await expect(copyText("hello")).rejects.toThrow(/copy refused/);
    expect(document.querySelector("textarea")).toBeNull();
  });
});
