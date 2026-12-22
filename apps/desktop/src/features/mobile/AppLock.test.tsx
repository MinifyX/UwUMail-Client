import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const noPasscode = vi.fn(async () => false);
vi.mock("@/backend/mobile", () => ({
  nativeMobile: true,
  mobile: { unlock: async () => false, noPasscode },
}));

const { AppLock, BehindLock } = await import("./AppLock");
const { useHotkeys } = await import("@/lib/hotkeys");
const { useAppLock, whenUnlocked } = await import("@/state/lock");
const { useSettings } = await import("@/state/settings");

function Shell({ archive }: { archive: () => void }) {
  useHotkeys({ e: archive });
  return <button type="button">Rechnung von Leni</button>;
}

describe("behind the app lock", () => {
  afterEach(cleanup);
  beforeEach(() => {
    useSettings.setState({ appLock: true });
    useAppLock.setState({ locked: true, prompting: false, leftAt: null });
  });

  it("the app is inert, so neither focus nor the screen reader reach it", () => {
    render(
      <BehindLock>
        <Shell archive={() => {}} />
      </BehindLock>,
    );
    const button = screen.getByText("Rechnung von Leni");
    expect(button.closest("[inert]")).not.toBeNull();

    act(() => useAppLock.getState().setLocked(false));
    expect(button.closest("[inert]")).toBeNull();
  });

  it("shortcuts do nothing until it is unlocked", () => {
    const archive = vi.fn();
    render(<Shell archive={archive} />);
    fireEvent.keyDown(window, { key: "e" });
    expect(archive).not.toHaveBeenCalled();

    act(() => useAppLock.getState().setLocked(false));
    fireEvent.keyDown(window, { key: "e" });
    expect(archive).toHaveBeenCalledOnce();
  });

  it("the lock only counts where it is switched on", () => {
    useSettings.setState({ appLock: false });
    const archive = vi.fn();
    render(<Shell archive={archive} />);
    fireEvent.keyDown(window, { key: "e" });
    expect(archive).toHaveBeenCalledOnce();
  });

  // A share or a mailto link on a locked start opened the composer sheet, which made the lock's
  // Unlock button inert: the app stayed locked until it was killed.
  it("launch actions wait until it is unlocked", async () => {
    let done = false;
    void whenUnlocked().then(() => (done = true));
    await Promise.resolve();
    expect(done).toBe(false);
    act(() => useAppLock.getState().setLocked(false));
    await Promise.resolve();
    expect(done).toBe(true);
  });

  it("a launch action on return waits even when it comes before visibilitychange", async () => {
    useSettings.setState({ appLockAfter: 1 });
    useAppLock.setState({ locked: false, leftAt: 1_000 });
    let done = false;
    void whenUnlocked(1_000 + 60_000).then(() => (done = true));
    await Promise.resolve();
    expect(done).toBe(false);
    expect(useAppLock.getState().locked).toBe(true);
    act(() => useAppLock.getState().setLocked(false));
    await Promise.resolve();
    expect(done).toBe(true);
  });

  it("stays locked when unlocking fails, unless the phone has no screen lock any more", async () => {
    noPasscode.mockResolvedValueOnce(false);
    render(<AppLock />);
    await waitFor(() => expect(noPasscode).toHaveBeenCalledOnce());
    expect(useAppLock.getState().locked).toBe(true);
    expect(useSettings.getState().appLock).toBe(true);

    noPasscode.mockResolvedValueOnce(true);
    fireEvent.click(screen.getByRole("button"));
    await waitFor(() => expect(useAppLock.getState().locked).toBe(false));
    expect(useSettings.getState().appLock).toBe(false);
  });
});
