import clsx from "clsx";

interface UUMailMarkProps {
  /** Sets the height (`h-11`); the width follows. */
  className?: string;
  title?: string;
}

/**
 * UUMail's own mark: a resting envelope with a small sun, drawn from brand/uumail-symbol.svg.
 * It replaces the suite's envelope-cat in every place that names the app.
 */
export function UUMailMark({ className, title }: UUMailMarkProps) {
  return (
    <span className={clsx("inline-flex", className)}>
      <svg
        viewBox="56 40 400 388"
        width="100%"
        height="100%"
        role={title ? "img" : "presentation"}
        aria-label={title || undefined}
        aria-hidden={title ? undefined : true}
        fill="none"
        xmlns="http://www.w3.org/2000/svg"
      >
        <g
          stroke="currentColor"
          strokeWidth="16"
          strokeLinecap="round"
          strokeLinejoin="round"
          transform="translate(256 265) scale(0.94) translate(-256 -265)"
        >
          <path d="M104 206 L104 354 Q104 378 128 378 H384 Q408 378 408 354 V206 L278 300 Q256 315 234 300 Z" />
          <path d="M142 168 H370 Q382 168 382 180 V282 Q382 294 370 294 H142 Q130 294 130 282 V180 Q130 168 142 168 Z" />
          <path d="M150 234 H250 M274 234 H362 M150 264 H330" />
          <path d="M104 206 L234 300 Q256 315 278 300 L408 206" />
          <circle cx="404" cy="120" r="30" />
        </g>
      </svg>
    </span>
  );
}

interface UUMailWordmarkProps {
  className?: string;
  title?: string;
  /** Changing this number replays the little hop, e.g. when new mail arrives. */
  hop?: number;
}

/** The UUMail wordmark: our own mark next to the product name. */
export function UUMailWordmark({ className, title, hop = 0 }: UUMailWordmarkProps) {
  return (
    <span className={clsx("inline-flex items-center gap-2 font-extrabold tracking-[-0.02em]", className)}>
      <span key={hop} className={clsx("inline-flex", hop > 0 && "siaou-logo-hop")}>
        <UUMailMark className="h-[1.35em] w-auto shrink-0 text-pink-solid" />
      </span>
      <span>{title ?? "UUMail"}</span>
    </span>
  );
}
