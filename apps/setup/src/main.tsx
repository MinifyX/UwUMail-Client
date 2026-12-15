import "./styles.css";
import { applyAppearance, loadNyuPoses, resolveAppearance } from "@uwusuite/design";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";

document.documentElement.lang = navigator.language.toLowerCase().startsWith("de") ? "de" : "en";
// Installers are always light (the package's docs/window.md); contrast and motion follow the system.
applyAppearance(resolveAppearance({ theme: "light" }));

// Nyu's painted poses come with the release build (private Nyu repo); without them, no Nyu.
void loadNyuPoses("/nyu/", { app: "brief" });

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
