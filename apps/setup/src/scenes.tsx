import { Nyu, NyuScene } from "@uwusuite/design";

// The installer's moments, with the package's painted Nyu (poses in /nyu/, see main.tsx).

const SIZE = "mx-auto h-40 w-auto";

/** Nyu waits while the installer works. */
export function WorkingScene() {
  return <Nyu pose="wartet" motion="bob" className={SIZE} />;
}

export function GoodbyeScene() {
  return <NyuScene name="goodbye" className={SIZE} />;
}

export function WelcomeScene() {
  return <Nyu pose="brief" className={SIZE} />;
}

export function DoneScene() {
  return <NyuScene name="done" className={SIZE} />;
}

/** A real error shows no Nyu (UwUSuite Design 2.0). */
export function ErrorScene() {
  return null;
}

export function PuzzledScene() {
  return <Nyu pose="guckt" className={SIZE} />;
}
