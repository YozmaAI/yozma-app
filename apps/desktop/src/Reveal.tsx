import { type CSSProperties, useEffect, useState } from "react";

/** What was already on the screen, by its key: it is shown again as it stands. */
export type Seen = Set<string>;

/** Whether this has only just come. Only then does it move: a meeting opened again is simply there. */
export function useFresh(seen: Seen, key: string): boolean {
  const [fresh] = useState(() => !seen.has(key));
  useEffect(() => void seen.add(key), [seen, key]);
  return fresh;
}

const WORD_MS = 34;
/** However much there is to show, nobody waits longer than this for the last word. */
const LONGEST_MS = 2_400;

const wordsIn = (text: string) => text.split(/\s+/).filter((word) => word !== "").length;

/** Hands out when each piece of a longer text begins, so that they come one after another. */
export function pacer(texts: readonly string[]) {
  const step = Math.min(WORD_MS, LONGEST_MS / Math.max(1, texts.reduce((sum, text) => sum + wordsIn(text), 0)));
  let said = 0;
  return (text: string) => {
    const from = said * step;
    said += wordsIn(text);
    return { from, step };
  };
}

/** The words of a new text clear up one after another; an old one is plain text. */
export function Reveal({ text, fresh, pace }: { text: string; fresh: boolean; pace?: { from: number; step: number } }) {
  if (!fresh) return text;
  const { from, step } = pace ?? pacer([text])(text);
  let at = 0;
  return text.split(/(\s+)/).map((part, index) =>
    part.trim() === "" ? (
      part
    ) : (
      <span key={index} className="word" style={{ "--at": `${Math.round(from + step * at++)}ms` } as CSSProperties}>
        {part}
      </span>
    ),
  );
}

/** Lines where a text is going to be. */
export function Skeleton({ lines }: { lines: number[] }) {
  return (
    <div className="skeleton" aria-hidden="true">
      {lines.map((width, index) => (
        <i key={index} style={{ width: `${width}%`, "--at": `${index * 90}ms` } as CSSProperties} />
      ))}
    </div>
  );
}

/** Sound coming in, or an answer being thought of. */
export function Waves() {
  return (
    <span className="waves" aria-hidden="true">
      <i />
      <i />
      <i />
      <i />
    </span>
  );
}
