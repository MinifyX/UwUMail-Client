import "@/test/dom";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { i18n } from "@/i18n";
import { useSettings } from "@/state/settings";
import { useUpdates } from "@/state/updates";
import { UpdateSettings } from "./UpdateSettings";

const fake = vi.hoisted(() => ({
  checkForUpdates: vi.fn(),
  installUpdate: vi.fn(),
}));

vi.mock("@/backend/backend", () => ({ backend: () => fake }));
vi.mock("@/backend/mobile", () => ({ nativeAndroid: false }));

describe("the update settings", () => {
  beforeAll(async () => {
    await i18n.changeLanguage("en");
    useSettings.getState().update({ tone: "neutral" });
  });
  beforeEach(() => {
    vi.clearAllMocks();
    useUpdates.setState({ ready: null, dismissed: false });
    fake.installUpdate.mockResolvedValue(undefined);
  });
  afterEach(cleanup);

  it("offers to install a version it found, right where the check was started", async () => {
    fake.checkForUpdates.mockResolvedValue({ version: "0.14.0", notes: JSON.stringify({ en: "- Faster" }) });
    render(<UpdateSettings />);
    fireEvent.click(screen.getByRole("button", { name: "Check for updates" }));

    expect(await screen.findByText("UwUMail 0.14.0 is ready")).toBeTruthy();
    expect(screen.getByText("- Faster")).toBeTruthy();
    expect(useUpdates.getState().ready?.version).toBe("0.14.0");

    fireEvent.click(screen.getByRole("button", { name: "Restart now" }));
    expect(fake.installUpdate).toHaveBeenCalledTimes(1);
  });

  it("shows an update that is already waiting without a new check", () => {
    useUpdates.setState({ ready: { version: "0.14.0" } });
    render(<UpdateSettings />);
    expect(screen.getByRole("button", { name: "Restart now" })).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Check for updates" })).toBeNull();
  });

  it("says so in place when UwUMail is up to date", async () => {
    fake.checkForUpdates.mockResolvedValue(null);
    render(<UpdateSettings />);
    fireEvent.click(screen.getByRole("button", { name: "Check for updates" }));
    expect(await screen.findByText("UwUMail is up to date")).toBeTruthy();
  });

  it("shows why a check failed", async () => {
    fake.checkForUpdates.mockRejectedValue(new Error("offline"));
    render(<UpdateSettings />);
    fireEvent.click(screen.getByRole("button", { name: "Check for updates" }));
    expect((await screen.findByRole("alert")).textContent).toBe("Couldn't check for updates. offline");
  });
});
