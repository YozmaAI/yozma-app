import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { CallCard } from "./CallCard";
import { GiftWindow } from "./GiftWindow";
import { GuideCard } from "./GuideCard";
import { NewsWindow } from "./NewsWindow";
import "./fonts.css";
import "./styles.css";
import "./setup.css";
import "./kotib-intro.css";
import "./popup.css";
import "./gift.css";
import "./news.css";
import "./help.css";
import { Whole } from "./Whole";
import { watchForFaults } from "./faults";
import { IS_LINUX, IS_MAC } from "./shortcut";

watchForFaults();

const root = document.getElementById("root");
if (!root) throw new Error("The page has no root element");

// In a plain browser there is no app behind the page, only stand-in answers for looking at it.
if (import.meta.env.DEV && !("__TAURI_INTERNALS__" in window)) {
  await import("./dev-ipc");
}

if (IS_MAC) document.documentElement.dataset.platform = "mac";
if (IS_LINUX) document.documentElement.dataset.platform = "linux";

// The app marks its small windows; in a plain browser `?card=call`, `guide`, `gift` and `news` show them.
const shows = (mark: string, card: string) => mark in window || (import.meta.env.DEV && new URLSearchParams(location.search).get("card") === card);

const page = shows("yozmaCallCard", "call") ? <CallCard /> : shows("yozmaGuide", "guide") ? <GuideCard /> : null;
// Nothing behind the card: its window is see-through, so that the corners are round. It unfolds from the
// edge of the screen the bar is on.
if (page) {
  document.documentElement.dataset.window = "card";
  document.documentElement.dataset.dock = "yozmaDock" in window ? String(window.yozmaDock) : (new URLSearchParams(location.search).get("dock") ?? "bottom");
}

const popup = shows("yozmaGift", "gift") ? <GiftWindow /> : shows("yozmaNews", "news") ? <NewsWindow /> : null;
if (popup) document.documentElement.dataset.window = "popup";

createRoot(root).render(<StrictMode>{popup ?? page ?? <Whole><App /></Whole>}</StrictMode>);
