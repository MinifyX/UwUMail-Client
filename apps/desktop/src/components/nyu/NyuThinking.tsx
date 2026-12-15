import { Nyu } from "@uwusuite/design";
import clsx from "clsx";
import type { ReactNode } from "react";
import { useNyuLevel } from "./level";

interface NyuThinkingProps {
  /**
   * `md` (default): Nyu waiting, bobbing, for "thinking…" rows next to a text.
   * `sm`: icon size, e.g. in a busy button: always the fallback, a plain spinner (docs/nyu.md).
   */
  size?: "sm" | "md";
  /** What shows while Nyu's animations are off (the setting "off"). */
  fallback?: ReactNode;
  className?: string;
}

/** Nyu waits while the AI works. Decorative; put the words ("Thinking…") next to it. Still when reduced. */
export function NyuThinking({ size = "md", fallback = null, className }: NyuThinkingProps) {
  const level = useNyuLevel();
  if (level === "off" || size === "sm") return <>{fallback}</>;
  return (
    <span data-testid="nyu-thinking" aria-hidden className={clsx("nyu-host inline-flex shrink-0", className)}>
      <Nyu pose="wartet" size={32} motion={level === "full" ? "bob" : "none"} />
    </span>
  );
}
