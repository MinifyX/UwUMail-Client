import clsx from "clsx";
import { UUMailMark } from "./UUMailMark";

interface LogoSymbolProps {
  /** Sets the height (`h-11`); the width follows. */
  className?: string;
  title?: string;
  /** Accepted for compatibility; the UUMail mark is calm and doesn't change mood. */
  mood?: string;
  /** Changing this number makes the mark hop once, e.g. when new mail arrives. */
  hop?: number;
}

/**
 * UUMail's mark on its own: update hints, the About page, swipe and pull gestures, and the
 * flying mark of the "sent" toast. It replaces the suite's envelope-cat.
 */
export function LogoSymbol({ className, title, hop = 0 }: LogoSymbolProps) {
  return (
    <span key={hop} className={clsx("siaou-logo inline-flex text-pink-solid", hop > 0 && "siaou-logo-hop", className)}>
      <UUMailMark title={title ?? ""} className="h-full w-auto" />
    </span>
  );
}
