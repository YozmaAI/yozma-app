import type { DictionaryWord } from "./api";

/**
 * One word a line, and what it is often misheard as after a `=`, the same form import reads:
 *
 *     Toshkent
 *     Payme = peymi, peyme
 */
export function exportWords(words: readonly DictionaryWord[]): string {
  return words.map((word) => (word.soundsLike.length > 0 ? `${word.term} = ${word.soundsLike.join(", ")}` : word.term)).join("\n");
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
