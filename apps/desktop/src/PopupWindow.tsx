import { X } from "lucide-react";
import type { ReactNode } from "react";
import { ROSETTE } from "./gift-picture";
import { useT } from "./i18n";

interface PopupWindowProps {
  className: string;
  onClose: () => void;
  children: ReactNode;
}

/** A window of Yozma's own that came up by itself: see-through around its round corners. */
export function PopupWindow({ className, onClose, children }: PopupWindowProps) {
  const t = useT();
  return (
    <main className={`popup ${className}`}>
      <div className="popup-bar" data-tauri-drag-region />
      <button type="button" className="icon-btn popup-close" aria-label={t("window.close")} onClick={onClose}>
        <X size={16} strokeWidth={1.7} />
      </button>
      {children}
    </main>
  );
}

/** Fine lines as on money: one ellipse turned many times. */
export const Rosette = () => (
  <svg className="popup-rosette" viewBox="-100 -100 200 200" fill="none" aria-hidden="true">
    {ROSETTE.map((turn) => (
      <ellipse key={turn} rx={96} ry={41} transform={`rotate(${turn})`} />
    ))}
  </svg>
);
