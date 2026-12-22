import { Button, ICONS } from "@uwusuite/design";
import { useCallback, useEffect, useState, type ReactNode } from "react";
import { mobile, nativeMobile } from "@/backend/mobile";
import { NyuScene } from "@/components/nyu/scenes";
import { useT } from "@/i18n";
import { confirmIdentity, noteVisibility, useAppLock, useLocked } from "@/state/lock";
import { useSettings } from "@/state/settings";

/**
 * Everything the app lock covers. While locked it is `inert`: not only hidden under the lock, but
 * out of reach of the keyboard, focus and the screen reader, which would otherwise read the mail
 * list behind the cover or press its buttons. `display: contents` keeps the layout as it was.
 */
export function BehindLock({ children }: { children: ReactNode }) {
  const locked = useLocked();
  return (
    <div className="contents" inert={locked}>
      {children}
    </div>
  );
}

/**
 * Settings → Security → App lock. Covers UwUMail when it opens and after it
 * was in the background for the chosen time, until the phone confirms it's you.
 */
export function AppLock() {
  const { t } = useT();
  const enabled = useSettings((s) => s.appLock && nativeMobile);
  const after = useSettings((s) => s.appLockAfter);
  const locked = useLocked();
  const [asking, setAsking] = useState(false);

  const unlock = useCallback(async () => {
    setAsking(true);
    const ok = await confirmIdentity(t("mobile.lock.reason"), t("mobile.lock.prompt"));
    setAsking(false);
    if (ok) useAppLock.getState().setLocked(false);
    // The phone's own code was removed since: nothing could ever open the lock, and the phone itself is
    // open anyway. Only on that definite answer, never on a cancel or a Face ID lockout.
    else if (await mobile.noPasscode()) {
      useSettings.getState().update({ appLock: false });
      useAppLock.getState().setLocked(false);
    }
  }, [t]);

  useEffect(() => {
    if (!enabled) return;
    const onVisibility = () => {
      if (noteVisibility(document.visibilityState === "visible", after)) useAppLock.getState().setLocked(true);
    };
    document.addEventListener("visibilitychange", onVisibility);
    return () => document.removeEventListener("visibilitychange", onVisibility);
  }, [enabled, after]);

  // Ask right away instead of making people tap first.
  useEffect(() => {
    if (!locked) return;
    const timer = window.setTimeout(() => void unlock(), 0);
    return () => window.clearTimeout(timer);
  }, [locked, unlock]);

  if (!locked) return null;
  return (
    <div className="fixed inset-0 z-[100] flex flex-col items-center justify-center gap-4 bg-canvas px-8 text-center">
      <NyuScene name="inbox" className="h-auto w-[260px] animate-pop" />
      <p className="text-[18px] font-extrabold">{t("mobile.lock.title")}</p>
      <p className="max-w-[300px] text-[14px] text-muted">{t("mobile.lock.body")}</p>
      <Button variant="primary" size="lg" icon={ICONS.unlocked} busy={asking} onClick={() => void unlock()}>
        {t("mobile.lock.unlock")}
      </Button>
    </div>
  );
}
