import { lazy, Suspense } from "react";

// Space loads when it is first opened, so the mail starts no slower for it.
const SpaceView = lazy(() => import("../space/SpaceView").then((module) => ({ default: module.SpaceView })));

/** Space in place of the mail (see SpaceView). */
export function LazySpace() {
  return (
    <Suspense fallback={null}>
      <SpaceView />
    </Suspense>
  );
}
