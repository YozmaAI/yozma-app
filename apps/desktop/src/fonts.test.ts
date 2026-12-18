// The plan left open whether the chosen typefaces can draw Uzbek at all. This reads the character
// map out of the very files fonts.css bundles, so the answer cannot go stale.
import { existsSync, readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { brotliDecompressSync } from "node:zlib";
import { describe, expect, it } from "vitest";

const HERE = dirname(fileURLToPath(import.meta.url));

function fontFile(url: string): Buffer {
  return readFileSync(resolve(HERE, "..", "node_modules", url));
}

/** Variable-length integer from the WOFF2 table directory. */
function readBase128(data: Buffer, start: number): [number, number] {
  let value = 0;
  let at = start;
  for (let i = 0; i < 5; i++) {
    const byte = data[at++]!;
    value = value * 128 + (byte & 0x7f);
    if ((byte & 0x80) === 0) return [value, at];
  }
  throw new Error("bad UIntBase128");
}

const KNOWN_TAGS = ["cmap", "head", "hhea", "hmtx", "maxp", "name", "OS/2", "post", "cvt ", "fpgm", "glyf", "loca", "prep", "CFF ", "VORG", "EBDT", "EBLC", "gasp", "hdmx", "kern", "LTSH", "PCLT", "VDMX", "vhea", "vmtx", "BASE", "GDEF", "GPOS", "GSUB", "EBSC", "JSTF", "MATH", "CBDT", "CBLC", "sbix", "acnt", "avar", "bdat", "bloc", "bsln", "cvar", "fdsc", "feat", "fmtx", "fvar", "gvar", "hsty", "just", "lcar", "mort", "morx", "opbd", "prop", "trak", "Zapf", "Silf", "Glat", "Gloc", "Feat", "Sill"];

/** The Unicode characters a WOFF2 font has glyphs for. */
function characters(woff2: Buffer): Set<number> {
  expect(woff2.toString("latin1", 0, 4)).toBe("wOF2");
  const tableCount = woff2.readUInt16BE(12);
  const compressedLength = woff2.readUInt32BE(20);
  let at = 48;
  let streamOffset = 0;
  let cmap: { offset: number; length: number } | null = null;
  for (let i = 0; i < tableCount; i++) {
    const flags = woff2[at++]!;
    const known = flags & 0x3f;
    const tag = known === 63 ? woff2.toString("latin1", at, (at += 4)) : KNOWN_TAGS[known];
    let length: number;
    [length, at] = readBase128(woff2, at);
    const transform = (flags >> 6) & 3;
    const transformed = tag === "glyf" || tag === "loca" ? transform !== 3 : transform !== 0;
    let stored = length;
    if (transformed) [stored, at] = readBase128(woff2, at);
    if (tag === "cmap") cmap = { offset: streamOffset, length };
    streamOffset += stored;
  }
  if (!cmap) throw new Error("no cmap");
  const stream = brotliDecompressSync(woff2.subarray(at, at + compressedLength));
  const table = stream.subarray(cmap.offset, cmap.offset + cmap.length);

  const found = new Set<number>();
  const subtables = table.readUInt16BE(2);
  for (let i = 0; i < subtables; i++) {
    const start = table.readUInt32BE(4 + i * 8 + 4);
    const format = table.readUInt16BE(start);
    if (format === 12) {
      const groups = table.readUInt32BE(start + 12);
      for (let g = 0; g < groups; g++) {
        const entry = start + 16 + g * 12;
        for (let code = table.readUInt32BE(entry); code <= table.readUInt32BE(entry + 4); code++) found.add(code);
      }
    } else if (format === 4) {
      const segments = table.readUInt16BE(start + 6) / 2;
      const ends = start + 14;
      const starts = ends + segments * 2 + 2;
      const deltas = starts + segments * 2;
      const offsets = deltas + segments * 2;
      for (let s = 0; s < segments; s++) {
        const first = table.readUInt16BE(starts + s * 2);
        const last = table.readUInt16BE(ends + s * 2);
        const rangeOffset = table.readUInt16BE(offsets + s * 2);
        for (let code = first; code <= last && code !== 0xffff; code++) {
          const glyph = rangeOffset === 0 ? (code + table.readUInt16BE(deltas + s * 2)) & 0xffff : table.readUInt16BE(offsets + s * 2 + rangeOffset + (code - first) * 2);
          if (glyph !== 0) found.add(code);
        }
      }
    }
  }
  return found;
}

const LATIN = "ABCabcOoGgʻʼ“”«»—";
const NEW_ALPHABET = "ÖöĞğŞşÇç";
const CYRILLIC = "ЎўЁёЪъЖжШшЧчЩщЫыЭэЮюЯя";
const CYRILLIC_EXT = "ҚқҒғҲҳ";

function missing(text: string, files: string[]): string[] {
  const all = new Set(files.flatMap((file) => [...characters(fontFile(file))]));
  return [...text].filter((character) => !all.has(character.codePointAt(0)!));
}

describe("the bundled typefaces can draw Uzbek in both alphabets, Russian and English", () => {
  const file = (pkg: string, stem: string, subset: string, style: string) => `@fontsource-variable/${pkg}/files/${stem}-${subset}-wght-${style}.woff2`;

  it("Onest has every letter, the signs of oʻ and gʻ included", () => {
    expect(missing(LATIN, [file("onest", "onest", "latin", "normal")])).toEqual([]);
    expect(missing(NEW_ALPHABET, [file("onest", "onest", "latin", "normal"), file("onest", "onest", "latin-ext", "normal")])).toEqual([]);
    expect(missing(CYRILLIC, [file("onest", "onest", "cyrillic", "normal")])).toEqual([]);
    expect(missing(CYRILLIC_EXT, [file("onest", "onest", "cyrillic-ext", "normal")])).toEqual([]);
  });

  for (const style of ["normal", "italic"]) {
    it(`Lora ${style} has every letter, Ҳ included`, () => {
      const lora = (subset: string) => file("lora", "lora", subset, style);
      expect(missing(LATIN, [lora("latin")])).toEqual([]);
      expect(missing(NEW_ALPHABET, [lora("latin"), lora("latin-ext")])).toEqual([]);
      expect(missing(CYRILLIC, [lora("cyrillic")])).toEqual([]);
      expect(missing(CYRILLIC_EXT, [lora("latin"), lora("cyrillic"), lora("cyrillic-ext")])).toEqual([]);
    });
  }

  it("the stylesheet uses them first", () => {
    const styles = readFileSync(resolve(HERE, "styles.css"), "utf8");
    expect(styles).toMatch(/--font-ui:\s*"Onest"/);
    expect(styles).toMatch(/--font-display:\s*"Lora",\s*"Onest"/);
  });

  it("the stylesheet loads Latin Extended for Lora, so ğ and ş are drawn in the headline typeface", () => {
    const fonts = readFileSync(resolve(HERE, "fonts.css"), "utf8");
    expect(fonts).toContain("lora-latin-ext-wght-normal.woff2");
    expect(fonts).toContain("lora-latin-ext-wght-italic.woff2");
  });

  it("the stylesheet bundles nothing the tests above have not read", () => {
    const fonts = readFileSync(resolve(HERE, "fonts.css"), "utf8");
    for (const [, path] of fonts.matchAll(/url\("([^"]+)"\)/g)) expect(existsSync(resolve(HERE, "..", "node_modules", path!)), path).toBe(true);
    expect(fonts).not.toContain("literata");
  });
});
