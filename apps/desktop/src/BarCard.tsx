import { X } from "lucide-react";
import { type HTMLAttributes, type ReactNode, useCallback, useEffect, useRef, useState } from "react";
import { micLevel } from "./api";

const FOLD_MS = 190;
const LOOK_MS = 250;

/** Folding the card back into the bar, and then taking its window away. */
export function useFold(gone: () => Promise<void>) {
  const [folding, setFolding] = useState(false);
  const begun = useRef(false);
  const fold = useCallback(() => {
    if (begun.current) return;
    begun.current = true;
    setFolding(true);
    setTimeout(() => void gone().catch(() => undefined), FOLD_MS);
  }, [gone]);
  return { folding, fold };
}

interface BarCardProps extends HTMLAttributes<HTMLElement> {
  folding: boolean;
  /** What the cross is called, and what it does. */
  closeLabel: string;
  onClose: () => void;
  children: ReactNode;
}

/**
 * A card that comes out of the bar the way a dictation does: from the same place and the same small
 * shape, in the same colours in either theme. A dictation shows there too and goes first.
 */
export function BarCard({ folding, closeLabel, onClose, className = "", children, ...rest }: BarCardProps) {
  const [aside, setAside] = useState(false);
  useEffect(() => {
    const timer = setInterval(() => {
      micLevel().then(
        ({ listening }) => setAside(listening !== "no"),
        () => undefined,
      );
    }, LOOK_MS);
    return () => clearInterval(timer);
  }, []);
  return (
    <main {...rest} className={`bar-card ${className}${folding ? " folding" : ""}${aside ? " aside" : ""}`}>
      {children}
      <button type="button" className="bar-card-close" aria-label={closeLabel} onClick={onClose}>
        <X size={14} strokeWidth={1.7} />
      </button>
    </main>
  );
}
