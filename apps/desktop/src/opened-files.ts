import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { useEffect, useRef } from "react";
import { FILE_OPENED, takeOpenedFile } from "./api";
import { firstAudioPath } from "./files";

/**
 * Voice messages and audio files that reach the Hub from outside the Files page: a file opened
 * with Yozma ("Open with", a double click on a voice message saved from Telegram Desktop), and one
 * dropped anywhere on the window. Each goes to `onFile`, which takes the person to the Files page.
 * The Files page handles a drop on itself, so while it is open drops are left to it.
 *
 * Nothing is taken before `ready` (the setup is finished): a file opened during the setup waits.
 */
export function useIncomingFiles(ready: boolean, filesPageOpen: boolean, onFile: (path: string) => void) {
  const deliver = useRef(onFile);
  deliver.current = onFile;
  const filesOpen = useRef(filesPageOpen);
  filesOpen.current = filesPageOpen;

  useEffect(() => {
    if (!ready) return;
    let stop: (() => void) | undefined;
    let gone = false;
    // Asked at start, when the app says one is waiting, and whenever the window comes to the front,
    // in case that word came while the page was loading.
    const take = () =>
      void takeOpenedFile().then(
        (path) => path && deliver.current(path),
        () => {},
      );
    take();
    listen(FILE_OPENED, take)
      .then((unlisten) => (gone ? unlisten() : (stop = unlisten)))
      .catch(() => {});
    window.addEventListener("focus", take);
    return () => {
      gone = true;
      stop?.();
      window.removeEventListener("focus", take);
    };
  }, [ready]);

  useEffect(() => {
    if (!ready) return;
    let stop: (() => void) | undefined;
    let gone = false;
    try {
      getCurrentWebview()
        .onDragDropEvent((event) => {
          if (event.payload.type !== "drop" || filesOpen.current) return;
          const path = firstAudioPath(event.payload.paths);
          if (path) deliver.current(path);
        })
        .then((unlisten) => (gone ? unlisten() : (stop = unlisten)))
        .catch(() => {});
    } catch {
      // Looking at the Hub in a browser: there is no window to listen to.
    }
    return () => {
      gone = true;
      stop?.();
    };
  }, [ready]);
}
