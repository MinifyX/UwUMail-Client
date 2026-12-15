import { lazy, Suspense } from "react";

// The spam filter loads when it is first opened, so the mail starts no slower for it.
const SpamView = lazy(() => import("../spam/SpamView").then((module) => ({ default: module.SpamView })));

/** The spam filter in place of the mail, or as a page of the phone's settings (see SpamView). */
export function LazySpam({ embedded = false }: { embedded?: boolean }) {
  return (
    <Suspense fallback={null}>
      <SpamView embedded={embedded} />
    </Suspense>
  );
}
