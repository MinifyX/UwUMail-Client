import { describe, expect, it } from "vitest";
import { refuseForeignDrops, refusesDrop } from "./noForeignDrops";

const drop = (target: Element, types: string[], taken = false) => {
  const event = new Event("drop", { bubbles: true, cancelable: true }) as DragEvent;
  Object.defineProperty(event, "dataTransfer", { value: { types, dropEffect: "copy" } });
  if (taken) target.addEventListener("drop", (e) => e.preventDefault(), { once: true });
  target.dispatchEvent(event);
  return event.defaultPrevented;
};

describe("refuseForeignDrops", () => {
  refuseForeignDrops(document);
  const div = document.body.appendChild(document.createElement("div"));
  const input = document.body.appendChild(document.createElement("input"));

  it("refuses files and links dropped on the page", () => {
    expect(drop(div, ["Files"])).toBe(true);
    expect(drop(div, ["text/uri-list"])).toBe(true);
  });

  it("refuses files on a field but leaves text to it", () => {
    expect(drop(input, ["Files"])).toBe(true);
    expect(drop(input, ["text/plain"])).toBe(false);
  });

  it("leaves drops a target took alone", () => {
    const event = { defaultPrevented: true, dataTransfer: { types: ["Files"] }, target: div } as unknown as DragEvent;
    expect(refusesDrop(event)).toBe(false);
  });
});
