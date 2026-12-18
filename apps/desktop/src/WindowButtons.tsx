import { getCurrentWindow } from "@tauri-apps/api/window";
import { Minus, Square, X } from "lucide-react";
import { useT } from "./i18n";
import { IS_MAC } from "./shortcut";

/** The window has no frame of its own, as in the reference, so these three live in the page. */
export function WindowButtons() {
  // A Mac has its own, on the other side.
  if (IS_MAC) return null;
  const t = useT();
  const window = getCurrentWindow();
  return (
    <div className="titlebar-group window-buttons">
      <button type="button" className="window-btn" aria-label={t("window.minimize")} onClick={() => void window.minimize()}>
        <Minus size={14} strokeWidth={1.5} />
      </button>
      <button type="button" className="window-btn" aria-label={t("window.maximize")} onClick={() => void window.toggleMaximize()}>
        <Square size={11} strokeWidth={1.5} />
      </button>
      <button type="button" className="window-btn close" aria-label={t("window.close")} onClick={() => void window.close()}>
        <X size={15} strokeWidth={1.5} />
      </button>
    </div>
  );
}
