import type { DictionaryWord, LearnedWord } from "./api";

/**
 * One word a line, and what it is often misheard as after a `=`, the same form import reads:
 *
 *     Toshkent
 *     Payme = peymi, peyme
 */
export function exportWords(words: readonly DictionaryWord[]): string {
  return words.map((word) => (word.soundsLike.length > 0 ? `${word.term} = ${word.soundsLike.join(", ")}` : word.term)).join("\n");
}

/** What a new word that does not fit the plan fails with. The same text is in the Tauri side. */
export const DICTIONARY_FULL = "DICTIONARY_FULL";

export function isDictionaryFull(error: unknown): boolean {
  return String(error).includes(DICTIONARY_FULL);
}

/** Whether the plan's limit is reached. No limit is never full. */
export function dictionaryIsFull(count: number, limit: number | null): boolean {
  return limit !== null && count >= limit;
}

/** A plan with a limit (Free's 50 words) always shows "n / limit"; a plan without one shows no count. */
export function showDictionaryCount(_count: number, limit: number | null): limit is number {
  return limit !== null;
}

export interface ImportedWord {
  term: string;
  soundsLike: string[];
}

export function parseWords(text: string): ImportedWord[] {
  const words: ImportedWord[] = [];
  for (const line of text.split(/\r?\n/)) {
    const [term, forms] = line.split("=", 2);
    const clean = term?.trim();
    if (!clean) continue;
    words.push({ term: clean, soundsLike: forms ? forms.split(",").map((form) => form.trim()).filter(Boolean) : [] });
  }
  return words;
}

/**
 * Words learned while the note is still up join it rather than replace it, so each keeps its Undo.
 * The same word and mishearing twice is one.
 */
export function addLearned(shown: readonly LearnedWord[], learned: readonly LearnedWord[]): LearnedWord[] {
  const next = [...shown];
  for (const word of learned) {
    if (!next.some((known) => known.term === word.term && known.heard === word.heard)) next.push(word);
  }
  return next;
}

/** The words a "Yozma learned" note names, each once, in the order they were learned. */
export function learnedNames(words: readonly LearnedWord[]): string {
  return [...new Set(words.map((word) => word.term))].join(", ");
}
