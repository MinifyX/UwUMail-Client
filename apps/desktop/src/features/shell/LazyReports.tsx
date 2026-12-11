import { lazy, Suspense } from "react";

// The report overview loads when it is first opened, so the mail starts no slower for it.
const ReportsView = lazy(() => import("../reports/ReportsView").then((module) => ({ default: module.ReportsView })));

/** The report overview in place of the mail (see ReportsView). */
export function LazyReports() {
  return (
    <Suspense fallback={null}>
      <ReportsView />
    </Suspense>
  );
}
