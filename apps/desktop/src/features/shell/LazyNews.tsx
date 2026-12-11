import { lazy, Suspense } from "react";

// News loads when it is first opened, so the mail starts no slower for it.
const NewsView = lazy(() => import("../news/NewsView").then((module) => ({ default: module.NewsView })));

/** News in place of the mail (see NewsView). */
export function LazyNews() {
  return (
    <Suspense fallback={null}>
      <NewsView />
    </Suspense>
  );
}
