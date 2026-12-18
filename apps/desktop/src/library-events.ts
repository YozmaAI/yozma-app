import { listen } from "@tauri-apps/api/event";
import { useEffect } from "react";

/** Sent by the core after words, snippets, notes, transforms or settings came from the account. */
export const LIBRARY_CHANGED = "library-changed";

/**
 * Runs `reread` whenever the account brought changes, so an open page shows them at once. Pages
 * read their lists again rather than start over, so an open dialog or a note being written stays.
 */
export function useLibraryChanges(reread: () => void): void {
  useEffect(() => {
    let stop: (() => void) | null = null;
    let gone = false;
    // In a browser preview there is no core to hear from, and that is fine.
    listen(LIBRARY_CHANGED, () => reread())
      .then((unlisten) => (gone ? unlisten() : (stop = unlisten)))
      .catch(() => {});
    return () => {
      gone = true;
      stop?.();
    };
  }, [reread]);
}
