import { pageFailed } from "./api";

/** As many as say something: a page that fails in a loop would say the same for ever. */
const MOST = 5;

/** `index-DHwAR1_b.js:1:2045`: the file's own name, never an address with anything of the person's in it. */
export function placeIn(file: string, line: number, column: number): string {
  const name = file.split(/[?#]/)[0]!.split("/").at(-1) || "page";
  return `${name}:${line}:${column}`;
}

/** The first place of ours in an error's stack. The first line is the message, which may quote anything. */
export function placeOfError(stack: string | undefined): string | null {
  for (const line of (stack ?? "").split("\n")) {
    const found = /([\w.-]+\.(?:js|ts|tsx))(?:\?[^:\s]*)?:(\d+):(\d+)\)?$/.exec(line.trim());
    if (found) return placeIn(found[1]!, Number(found[2]), Number(found[3]));
  }
  return null;
}

/** Tells the app where a page broke, and nothing else about it. */
export function watchForFaults() {
  const told = new Set<string>();
  const tell = (place: string) => {
    if (told.has(place) || told.size >= MOST) return;
    told.add(place);
    void pageFailed(place).catch(() => {});
  };
  window.addEventListener("error", (event) => {
    // A picture that did not load says nothing about our code.
    if (event instanceof ErrorEvent && event.filename) tell(placeIn(event.filename, event.lineno, event.colno));
  });
  window.addEventListener("unhandledrejection", (event) => {
    // The app's own refusals are words, not errors, and are shown where they happen.
    if (event.reason instanceof Error) tell(placeOfError(event.reason.stack) ?? "promise");
  });
}
