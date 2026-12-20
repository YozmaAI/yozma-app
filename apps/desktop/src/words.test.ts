import { describe, expect, it } from "vitest";
import type { DictionaryWord, LearnedWord } from "./api";
import { addLearned, showDictionaryCount, dictionaryIsFull, exportWords, isDictionaryFull, learnedNames, parseWords } from "./words";

const word = (term: string, soundsLike: string[] = []): DictionaryWord => ({ term, soundsLike, source: "user" });

describe("a word list", () => {
  it("is written one word a line, with what it sounds like after an equals sign", () => {
    expect(exportWords([word("Toshkent"), word("Payme", ["peymi", "peyme"])])).toBe("Toshkent\nPayme = peymi, peyme");
  });

  it("reads back what it wrote", () => {
    const list = [word("Toshkent"), word("Payme", ["peymi", "peyme"])];
    expect(parseWords(exportWords(list))).toEqual(list.map(({ term, soundsLike }) => ({ term, soundsLike })));
  });

  it("forgives blank lines, stray spaces and Windows line ends", () => {
    expect(parseWords("  Uzum  \r\n\r\n = nothing\r\nHumo=humo ,  xumo,\n")).toEqual([
      { term: "Uzum", soundsLike: [] },
      { term: "Humo", soundsLike: ["humo", "xumo"] },
    ]);
  });
});

describe("the dictionary limit", () => {
  it("is full only when a limit is set and reached", () => {
    expect(dictionaryIsFull(49, 50)).toBe(false);
    expect(dictionaryIsFull(50, 50)).toBe(true);
    expect(dictionaryIsFull(80, 50)).toBe(true);
    expect(dictionaryIsFull(5_000, null)).toBe(false);
  });

  it("shows the count whenever the plan has a limit, and none without one", () => {
    expect(showDictionaryCount(0, 50)).toBe(true);
    expect(showDictionaryCount(50, 50)).toBe(true);
    expect(showDictionaryCount(4_000, null)).toBe(false);
    expect(dictionaryIsFull(50, 50)).toBe(true);
    expect(dictionaryIsFull(49, 50)).toBe(false);
    expect(dictionaryIsFull(10_000, null)).toBe(false);
  });

  it("tells a full dictionary apart from a bad word", () => {
    expect(isDictionaryFull("DICTIONARY_FULL")).toBe(true);
    expect(isDictionaryFull(new Error("DICTIONARY_FULL"))).toBe(true);
    expect(isDictionaryFull("invalid dictionary term")).toBe(false);
  });
});

describe("the note on a learned word", () => {
  const learned = (term: string, heard: string): LearnedWord => ({ term, heard, newWord: true });

  it("keeps what it already shows and adds what is new, once", () => {
    const shown = [learned("Clarion", "klarion")];
    expect(addLearned(shown, [learned("Clarion", "klarion"), learned("Payme", "peymi")])).toEqual([learned("Clarion", "klarion"), learned("Payme", "peymi")]);
    expect(shown).toHaveLength(1);
  });

  it("names each word once, even when it learned two mishearings", () => {
    expect(learnedNames([learned("Clarion", "klarion"), learned("Clarion", "klarian"), learned("Payme", "peymi")])).toBe("Clarion, Payme");
  });
});
