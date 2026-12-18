import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import "./fonts.css";
import "./styles.css";
import { IS_MAC } from "./shortcut";

const root = document.getElementById("root");
if (!root) throw new Error("The page has no root element");

// In a plain browser there is no app behind the page, only stand-in answers for looking at it.
if (import.meta.env.DEV && !("__TAURI_INTERNALS__" in window)) {
  await import("./dev-ipc");
}

if (IS_MAC) document.documentElement.dataset.platform = "mac";

createRoot(root).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
