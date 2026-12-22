import "./styles/app.css";
import "./i18n";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { loadNyuPoses } from "@uwusuite/design";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./app/App";
import { loadBackend } from "./backend/backend";
import { nativeMobile } from "./backend/mobile";
import { applyUiFont, loadMailFont } from "./lib/fonts";
import { keepMenusInView } from "./lib/menuInView";
import { blockPinchZoom, blocksZoom } from "./lib/noZoom";
import { refuseForeignDrops } from "./lib/noForeignDrops";
import { reloadOnReturn } from "./lib/queries";
import { useSettings } from "./state/settings";
import { ErrorBoundary } from "./components/ErrorBoundary";
import { startAccountSync, watchSyncAccountChoice } from "./state/accountSync";

const queryClient = new QueryClient({
  defaultOptions: {
    // Phones: the lists that may have loaded without an absent mailbox reload on return when stale.
    queries: { staleTime: 30_000, refetchOnWindowFocus: nativeMobile && reloadOnReturn, retry: 1 },
  },
});

// The chosen font before the first paint; mails get it as a data: file, loaded right away.
const chooseFont = (font: Parameters<typeof applyUiFont>[0]) => {
  applyUiFont(font);
  loadMailFont(font).catch(() => undefined);
};
chooseFont(useSettings.getState().font);
useSettings.subscribe((state, previous) => {
  if (state.font !== previous.font) chooseFont(state.font);
});

// No zooming on phones and tablets (see styles/app.css).
if (blocksZoom) blockPinchZoom(document);
// Menus that would open partly off the screen (mostly on phones) move back in.
keepMenusInView();
// Files and links dragged in from outside never replace the app (see lib/noForeignDrops).
refuseForeignDrops(document);

// Nyu's painted poses are copied into /nyu/ by the release build (private Nyu repo); without them
// there is simply no Nyu. Not awaited: Nyu on screen appears once they have loaded.
void loadNyuPoses("/nyu/", { app: "brief" });

await loadBackend();
// The settings that follow the account come from its UwUMail server, see state/accountSync.
void startAccountSync();
watchSyncAccountChoice();

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <ErrorBoundary>
      <QueryClientProvider client={queryClient}>
        <App />
      </QueryClientProvider>
    </ErrorBoundary>
  </StrictMode>,
);
