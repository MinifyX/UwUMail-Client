import { useRef } from "react";

/**
 * A long press opens the same menu a right click does — a touch screen has no second button, and
 * an iPad running the desktop layout would otherwise have no way into the row menus (archive a
 * thread, mark a feed read).
 *
 * The press counts when the finger stays put for `ms`; moving it ends the press, so scrolling
 * never opens a menu. A mouse is left alone: its right click already works.
 */
export function useLongPressContextMenu(
  onMenu: (x: number, y: number) => void,
  { ms = 500, touch = true }: { ms?: number; touch?: boolean } = {},
) {
  const timer = useRef<number | null>(null);
  const start = useRef<{ x: number; y: number } | null>(null);
  const fired = useRef(false);

  const stop = () => {
    if (timer.current !== null) window.clearTimeout(timer.current);
    timer.current = null;
    start.current = null;
  };

  const handlers = {
    onTouchStart: (event: React.TouchEvent) => {
      if (!touch || event.touches.length !== 1) return;
      const point = event.touches[0];
      if (!point) return;
      fired.current = false;
      start.current = { x: point.clientX, y: point.clientY };
      timer.current = window.setTimeout(() => {
        fired.current = true;
        timer.current = null;
        if (start.current) onMenu(start.current.x, start.current.y);
      }, ms);
    },
    onTouchMove: (event: React.TouchEvent) => {
      const point = event.touches[0];
      const from = start.current;
      if (!point) return;
      if (!from) return;
      // Moving is scrolling, not pressing.
      if (Math.abs(point.clientX - from.x) > 10 || Math.abs(point.clientY - from.y) > 10) stop();
    },
    onTouchEnd: () => stop(),
    onTouchCancel: () => stop(),
  };

  if (!touch) {
    return { handlers: {} as Partial<typeof handlers>, consumed: () => false };
  }
  return { handlers, consumed: () => fired.current };
}
