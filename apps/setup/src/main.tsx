import "./styles.css";
import { applyAppearance, resolveAppearance } from "@uwusuite/design";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";

const lang = navigator.language.toLowerCase();
document.documentElement.lang = lang.startsWith("de") ? "de" : lang.startsWith("zh") ? "zh-CN" : "en";
// Installers are always light (the package's docs/window.md); contrast and motion follow the system.
applyAppearance(resolveAppearance({ theme: "light" }));

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
