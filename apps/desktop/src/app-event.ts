import { listen } from "@tauri-apps/api/event";
import { useEffect, useRef } from "react";

/** Hears an event of the app for as long as whoever asks is on screen. */
export function useAppEvent<T>(name: string, heard: (payload: T) => void) {
  const latest = useRef(heard);
  latest.current = heard;
  useEffect(() => {
    let stop: (() => void) | undefined;
    let gone = false;
    listen<T>(name, (event) => latest.current(event.payload))
      .then((unlisten) => (gone ? unlisten() : (stop = unlisten)))
      .catch(() => {});
    return () => {
      gone = true;
      stop?.();
    };
  }, [name]);
}
