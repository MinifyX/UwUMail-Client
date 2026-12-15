import clsx from "clsx";
import { nyuSvg, type NyuMood } from "@uwusuite/design/nyu-svg";

interface LogoSymbolProps {
  /** Sets the height (`h-11`); the width follows. */
  className?: string;
  title?: string;
  mood?: NyuMood;
  /** Changing this number makes Nyu hop once, e.g. when new mail arrives. */
  hop?: number;
}

/**
 * UwUMail's app icon symbol, the envelope cat: the wordmark, the update hint, the About page, the
 * swipe and pull gestures, the flying Nyu of the "sent" toast. Painted Nyu is too detailed this small.
 */
export function LogoSymbol({ className, title, mood, hop = 0 }: LogoSymbolProps) {
  // A fixed string from the package's catalogue, no user input.
  return (
    <span
      key={hop}
      className={clsx("nyu-logo inline-flex [&>svg]:h-full [&>svg]:w-auto", hop > 0 && "nyu-logo-hop", className)}
      role={title ? "img" : undefined}
      aria-label={title}
      aria-hidden={!title}
      dangerouslySetInnerHTML={{ __html: nyuSvg({ shell: "mail", mood, label: "" }) }}
    />
  );
}
