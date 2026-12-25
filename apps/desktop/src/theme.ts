import type { Settings } from "./api";

/** The chosen theme wins over the system's, and `system` leaves it to the stylesheet. */
export function applyTheme(theme: Settings["theme"]) {
  if (theme === "system") document.documentElement.removeAttribute("data-theme");
  else document.documentElement.setAttribute("data-theme", theme);
}
