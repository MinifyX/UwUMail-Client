import { afterEach, describe, expect, it, vi } from "vitest";
import { DEFAULT_SETTINGS, useSettings } from "@/state/settings";
import { currentSiaoULevel, resolveSiaoULevel } from "./level";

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

afterEach(() => {
  vi.unstubAllGlobals();
  useSettings.setState({ nyuAnimations: DEFAULT_SETTINGS.nyuAnimations, motion: DEFAULT_SETTINGS.motion });
});

describe("SiaoU's level", () => {
  it("follows the setting while motion is allowed", () => {
    expect(resolveSiaoULevel("on", "system", false)).toBe("full");
    expect(resolveSiaoULevel("reduced", "system", false)).toBe("reduced");
    expect(resolveSiaoULevel("off", "on", false)).toBe("off");
  });

  it("is capped at reduced by the system's reduced motion or the animations switched off", () => {
    expect(resolveSiaoULevel("on", "system", true)).toBe("reduced");
    expect(resolveSiaoULevel("on", "off", false)).toBe("reduced");
    // Animations switched on explicitly override the system.
    expect(resolveSiaoULevel("on", "on", true)).toBe("full");
    expect(resolveSiaoULevel("off", "system", true)).toBe("off");
  });

  it("reads the settings and prefers-reduced-motion outside React", () => {
    prefersReducedMotion(false);
    expect(currentSiaoULevel()).toBe("full");
    prefersReducedMotion(true);
    expect(currentSiaoULevel()).toBe("reduced");
    useSettings.setState({ nyuAnimations: "off" });
    expect(currentSiaoULevel()).toBe("off");
    useSettings.setState({ nyuAnimations: "on", motion: "on" });
    expect(currentSiaoULevel()).toBe("full");
  });
});
