/**
 * For an action whose button goes away or is disabled while it runs, which drops the focus to the
 * page: call it before, and what it returns when done. The focus goes back to the button, or to
 * `next` where that can't take it. Someone who moved on in the meantime keeps their place.
 */
export function keepFocus(next?: () => HTMLElement | null | undefined): () => void {
  const from = document.activeElement;
  // WebKit doesn't focus a button on a click: there is nothing to give back then.
  if (!(from instanceof HTMLElement) || from === document.body) return () => {};
  const lost = () => document.activeElement === document.body;
  return () =>
    void requestAnimationFrame(() => {
      if (lost()) from.focus();
      const target = lost() ? next?.() : null;
      if (!target) return;
      if (target.tabIndex < 0) target.tabIndex = -1;
      target.focus({ preventScroll: true });
    });
}
