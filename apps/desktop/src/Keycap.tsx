import { Fragment, type ReactNode } from "react";

type Tone = "plain" | "amber";

export function Keycap({ tone = "plain", label = "Caps Lock" }: { tone?: Tone; label?: string }) {
  return <kbd className={tone === "amber" ? "amber" : undefined}>{label}</kbd>;
}

/** A message with `{key}` in it, with the key drawn as a key. */
export function withKeycap(text: string, tone: Tone = "plain", label?: string): ReactNode {
  const [before, after] = text.split("{key}");
  return (
    <Fragment>
      {before}
      <Keycap tone={tone} label={label} />
      {after}
    </Fragment>
  );
}

/** A message with `*these words*` set in italics, the way the reference headings do. */
export function withEmphasis(text: string): ReactNode {
  return text.split("*").map((part, index) => (index % 2 === 1 ? <em key={part}>{part}</em> : <Fragment key={part}>{part}</Fragment>));
}
