import { lazy, Suspense } from "react";

// The parcels load when they are first opened, so the mail starts no slower for them.
const ShipmentsView = lazy(() =>
  import("../shipments/ShipmentsView").then((module) => ({ default: module.ShipmentsView })),
);

const ReceiptsView = lazy(() =>
  import("../receipts/ReceiptsView").then((module) => ({ default: module.ReceiptsView })),
);

/** The receipts in place of the mail (see ReceiptsView). */
export function LazyReceipts() {
  return (
    <Suspense fallback={null}>
      <ReceiptsView />
    </Suspense>
  );
}

/** The parcels in place of the mail (see ShipmentsView). */
export function LazyShipments() {
  return (
    <Suspense fallback={null}>
      <ShipmentsView />
    </Suspense>
  );
}
