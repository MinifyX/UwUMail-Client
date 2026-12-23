import { describe, expect, it, vi } from "vitest";
import { clampZoom, FIT_ID, fitAndZoom, fitScale } from "./mailZoom";

describe("fitScale", () => {
  it("leaves a mail alone that fits", () => {
    expect(fitScale(375, 375)).toBe(1);
    expect(fitScale(375, 300)).toBe(1);
    expect(fitScale(0, 600)).toBe(1);
  });

  it("scales a wide mail down to the reader's width", () => {
    expect(fitScale(300, 600)).toBe(0.5);
  });

  it("doesn't shrink a mail past readability", () => {
    expect(fitScale(100, 10_000)).toBe(0.25);
  });
});

describe("clampZoom", () => {
  it("keeps the reader's zoom between the fitted size and four times the real size", () => {
    expect(clampZoom(1, 0.5)).toBe(1);
    expect(clampZoom(1, 9)).toBe(4);
    expect(clampZoom(0.5, 9)).toBe(8);
  });
});

describe("fitAndZoom", () => {
  it("keeps a fitted mail to vertical swipes and lets it pan sideways only while zoomed in", () => {
    vi.stubGlobal(
      "ResizeObserver",
      class {
        observe() {}
        disconnect() {}
      },
    );
    document.body.innerHTML = `<div id="root"><div id="${FIT_ID}">Hi</div></div>`;
    const root = document.getElementById("root")!;
    const heard: boolean[] = [];
    const stop = fitAndZoom(
      document,
      root,
      () => {},
      (pannable) => heard.push(pannable),
    );
    const pinch = (deltaY: number) =>
      document.dispatchEvent(new WheelEvent("wheel", { deltaY, ctrlKey: true, cancelable: true }));
    pinch(-200);
    expect(root.style.overflowX).toBe("auto");
    expect(root.style.touchAction).toBe("pan-x pan-y");
    pinch(2000);
    expect(root.style.overflowX).toBe("clip");
    expect(root.style.touchAction).toBe("pan-y");
    expect(heard).toEqual([true, false]);
    stop();
    vi.unstubAllGlobals();
  });

  it("fits a mail whose child overflows its wrapper, rather than cutting it off", () => {
    vi.stubGlobal(
      "ResizeObserver",
      class {
        constructor(private callback: () => void) {}
        observe() {
          this.callback();
        }
        disconnect() {}
      },
    );
    document.body.innerHTML = `<div id="root"><div id="${FIT_ID}"><div style="max-width:200px"><img width="400"></div></div></div>`;
    const root = document.getElementById("root")!;
    const fit = document.getElementById(FIT_ID)!;
    // jsdom has no layout: the wrapper is as wide as the reader, the picture sticks out past it.
    Object.defineProperty(root, "clientWidth", { value: 200 });
    Object.defineProperty(fit, "offsetWidth", { value: 200 });
    Object.defineProperty(fit, "scrollWidth", { value: 400 });
    const stop = fitAndZoom(document, root, () => {});
    expect(fit.style.getPropertyValue("zoom")).toBe("0.5");
    expect(root.style.overflowX).toBe("clip");
    stop();
    vi.unstubAllGlobals();
  });
});
