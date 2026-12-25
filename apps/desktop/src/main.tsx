import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { CallCard } from "./CallCard";
import { GuideCard } from "./GuideCard";
import "./fonts.css";
import "./styles.css";
import "./setup.css";
import { IS_MAC } from "./shortcut";

const root = document.getElementById("root");
if (!root) throw new Error("The page has no root element");

// In a plain browser there is no app behind the page, only stand-in answers for looking at it.
if (import.meta.env.DEV && !("__TAURI_INTERNALS__" in window)) {
  await import("./dev-ipc");
}

if (IS_MAC) document.documentElement.dataset.platform = "mac";

// The app marks its small windows; in a plain browser `?card=call` and `?card=guide` show them.
const shows = (mark: string, card: string) => mark in window || (import.meta.env.DEV && new URLSearchParams(location.search).get("card") === card);

const page = shows("yozmaCallCard", "call") ? <CallCard /> : shows("yozmaGuide", "guide") ? <GuideCard /> : null;
// Nothing behind the card: its window is see-through, so that the corners are round.
if (page) document.documentElement.dataset.window = "corner";

createRoot(root).render(<StrictMode>{page ?? <App />}</StrictMode>);
