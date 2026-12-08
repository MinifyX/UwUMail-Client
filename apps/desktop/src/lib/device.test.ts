import { describe, expect, it } from "vitest";
import { phoneDevice, tabletDevice } from "./device";

describe("phoneDevice", () => {
  it("is an iPhone or Android phone, upright or turned", () => {
    expect(phoneDevice(true, 375, 667)).toBe(true);
    expect(phoneDevice(true, 844, 390)).toBe(true);
    expect(phoneDevice(true, 412, 915)).toBe(true);
  });

  it("is no tablet and no desktop", () => {
    // iPad mini, Android tablet (600 dp), a narrow desktop window.
    expect(phoneDevice(true, 744, 1133)).toBe(false);
    expect(phoneDevice(true, 600, 960)).toBe(false);
    expect(phoneDevice(false, 375, 667)).toBe(false);
  });

  it("is no phone while the screen size is unknown", () => {
    expect(phoneDevice(true, 0, 0)).toBe(false);
  });
});

describe("tabletDevice", () => {
  it("calls an iPad a tablet and an iPhone a phone", () => {
    // iPad Pro 11" portrait: 834 × 1194 points.
    expect(tabletDevice(true, false, 834, 1194)).toBe(true);
    // iPhone 15 portrait: 393 × 852.
    expect(tabletDevice(true, false, 393, 852)).toBe(false);
    // An iPhone turned sideways stays a phone.
    expect(tabletDevice(true, false, 852, 393)).toBe(false);
  });

  it("calls an Android tablet a tablet from 600 dp up", () => {
    expect(tabletDevice(false, true, 1280, 800)).toBe(true);
    expect(tabletDevice(false, true, 411, 869)).toBe(false);
    expect(tabletDevice(false, false, 2560, 1440)).toBe(false);
  });
});
