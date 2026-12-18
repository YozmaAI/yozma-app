import { ChevronDown } from "lucide-react";
import type { ComponentProps } from "react";

/** A native list, so the keyboard and screen readers keep working, in the reference's clothes. */
export function Select({ className = "", ...props }: ComponentProps<"select">) {
  return (
    <span className={`select-wrap ${className}`}>
      <select {...props} />
      <ChevronDown size={13} strokeWidth={1.6} aria-hidden="true" />
    </span>
  );
}
