import { listen } from "@tauri-apps/api/event";
import { Sparkles, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { type LearnedWord, dictionaryUnlearn } from "./api";
import { useT } from "./i18n";
import { addLearned, learnedNames } from "./words";

/** Sent by the core when a fix in a field taught the dictionary words. */
export const WORD_LEARNED = "word-learned";

/** Long enough to read and press Undo; the word stays in the Dictionary page either way. */
const SHOWN_MS = 12_000;

/**
 * "Yozma learned: Clarion" with Undo, for a few seconds after a fix taught the dictionary a word.
 * Undo takes the word (or only the mishearing it learned) away, and the same fix is never learned
 * again; the Dictionary page lists what stays, marked as learned.
 */
export function LearnedNotice({ onChanged }: { onChanged?: () => void }) {
  const t = useT();
  const [words, setWords] = useState<LearnedWord[]>([]);
  const [busy, setBusy] = useState(false);
  const timer = useRef<number | null>(null);

  useEffect(() => {
    let stop: (() => void) | null = null;
    let gone = false;
    // In a browser preview there is no core to hear from, and that is fine.
    listen<LearnedWord[]>(WORD_LEARNED, (event) => {
      setWords((shown) => addLearned(shown, event.payload));
      if (timer.current !== null) window.clearTimeout(timer.current);
      timer.current = window.setTimeout(() => setWords([]), SHOWN_MS);
    })
      .then((unlisten) => (gone ? unlisten() : (stop = unlisten)))
      .catch(() => {});
    return () => {
      gone = true;
      stop?.();
      if (timer.current !== null) window.clearTimeout(timer.current);
    };
  }, []);

  if (words.length === 0) return null;

  const undo = async () => {
    setBusy(true);
    try {
      for (const word of words) await dictionaryUnlearn(word.term, word.heard);
      onChanged?.();
    } finally {
      setBusy(false);
      setWords([]);
    }
  };

  return (
    <section className="learned-toast" role="status" aria-live="polite">
      <Sparkles size={14} strokeWidth={1.8} className="learned" aria-hidden="true" />
      <p>{t("words.learnedNotice", { words: learnedNames(words) })}</p>
      <button type="button" className="btn soft" disabled={busy} onClick={() => void undo()}>
        {t("words.learnedUndo")}
      </button>
      <button type="button" className="icon-btn" aria-label={t("window.close")} onClick={() => setWords([])}>
        <X size={14} strokeWidth={1.6} />
      </button>
    </section>
  );
}
