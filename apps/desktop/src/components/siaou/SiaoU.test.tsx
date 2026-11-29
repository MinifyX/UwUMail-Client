import "@/test/dom";
import { act, cleanup, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { DEFAULT_SETTINGS, useSettings } from "@/state/settings";
import { CAMEOS, playSiaoU, useSiaoUCameo } from "./cameo";
import { useApplySiaoULevel } from "./level";
import { SiaoUStage } from "./SiaoUStage";
import { SiaoUThinking } from "./SiaoUThinking";

function prefersReducedMotion(reduce: boolean) {
  vi.stubGlobal(
    "matchMedia",
    (query: string) =>
      ({
        matches: reduce && query.includes("reduce"),
        media: query,
        addEventListener: () => {},
        removeEventListener: () => {},
      }) as unknown as MediaQueryList,
  );
}

beforeEach(() => {
  useSiaoUCameo.setState({ current: null, played: {} });
  prefersReducedMotion(false);
});

afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.unstubAllGlobals();
  useSettings.setState({ nyuAnimations: DEFAULT_SETTINGS.nyuAnimations, motion: DEFAULT_SETTINGS.motion });
});

describe("the stage", () => {
  it("shows a cameo that takes no clicks, is hidden from assistive tech and goes away by itself", async () => {
    const { container } = render(<SiaoUStage />);
    act(() => void playSiaoU("sent"));
    const stage = await vi.waitFor(() => {
      const found = container.querySelector<HTMLElement>(".siaou-stage");
      if (!found) throw new Error("no stage yet");
      return found;
    });
    expect(stage.dataset.cameo).toBe("sent");
    expect(stage.getAttribute("aria-hidden")).toBe("true");
    expect(stage.classList.contains("siaou-stage-still")).toBe(false);
    expect(stage.style.getPropertyValue("--siaou-cameo-ms")).toBe(`${CAMEOS.sent.duration}ms`);

    vi.useFakeTimers();
    // A new cameo restarts the clock; this one ends after its own time.
    act(() => void playSiaoU("archived"));
    await act(async () => {
      await vi.advanceTimersByTimeAsync(CAMEOS.archived.duration - 1);
    });
    expect(container.querySelector(".siaou-stage")?.getAttribute("data-cameo")).toBe("archived");
    await act(async () => {
      await vi.advanceTimersByTimeAsync(1);
    });
    expect(container.querySelector(".siaou-stage")).toBeNull();
    expect(useSiaoUCameo.getState().current).toBeNull();
  });

  it("shows a still picture when motion is reduced", async () => {
    prefersReducedMotion(true);
    const { container } = render(<SiaoUStage />);
    act(() => void playSiaoU("trashed"));
    const stage = await vi.waitFor(() => {
      const found = container.querySelector<HTMLElement>(".siaou-stage");
      if (!found) throw new Error("no stage yet");
      return found;
    });
    expect(stage.classList.contains("siaou-stage-still")).toBe(true);
  });

  it("stays empty when SiaoU's animations are off", () => {
    useSettings.setState({ nyuAnimations: "off" });
    const { container } = render(<SiaoUStage />);
    act(() => void playSiaoU("sent"));
    expect(useSiaoUCameo.getState().current).toBeNull();
    expect(container.innerHTML).toBe("");
  });
});

describe("SiaoU thinking", () => {
  it("thinks while allowed and gives way to the plain indicator when off", () => {
    const { rerender } = render(<SiaoUThinking fallback={<span>dots</span>} />);
    expect(screen.getByTestId("siaou-thinking").getAttribute("aria-hidden")).toBe("true");
    expect(screen.queryByText("dots")).toBeNull();
    act(() => useSettings.setState({ nyuAnimations: "off" }));
    rerender(<SiaoUThinking fallback={<span>dots</span>} />);
    expect(screen.queryByTestId("siaou-thinking")).toBeNull();
    expect(screen.getByText("dots")).toBeTruthy();
  });
});

function ApplyLevel() {
  useApplySiaoULevel();
  return null;
}

describe("the level on <html>", () => {
  it("marks the page, so the styles stop SiaoU's movement", () => {
    render(<ApplyLevel />);
    expect(document.documentElement.dataset.nyu).toBe("full");
    act(() => useSettings.setState({ nyuAnimations: "reduced" }));
    expect(document.documentElement.dataset.nyu).toBe("reduced");
    act(() => useSettings.setState({ nyuAnimations: "on", motion: "off" }));
    expect(document.documentElement.dataset.nyu).toBe("reduced");
    act(() => useSettings.setState({ nyuAnimations: "off" }));
    expect(document.documentElement.dataset.nyu).toBe("off");
  });
});
