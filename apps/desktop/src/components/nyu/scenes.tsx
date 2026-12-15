import { NyuScene as PackageScene, type NyuProps, type NyuSceneName } from "@uwusuite/design";

/** The scenes the app shows; their poses come from @uwusuite/design (docs/nyu.md there). */
export const SCENE_NAMES = [
  "inbox",
  "search",
  "emptyFolder",
  "pick",
  "noPreview",
  "welcome",
  "done",
  "loadError",
  "offline",
  "startup",
  "noAccount",
  "goodbye",
] as const satisfies readonly NyuSceneName[];

export type SceneName = (typeof SCENE_NAMES)[number];

/** Nyu for empty states and light errors. Decorative only. */
export function NyuScene({
  name,
  className,
  motion,
}: {
  name: SceneName;
  className?: string;
  motion?: NyuProps["motion"];
}) {
  return <PackageScene name={name} className={className} motion={motion} />;
}
