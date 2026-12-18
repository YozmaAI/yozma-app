import { describe, expect, it } from "vitest";
import type { DictionaryWord } from "./api";
import { exportWords, parseWords } from "./words";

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
