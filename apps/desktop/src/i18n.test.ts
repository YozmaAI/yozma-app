import { describe, expect, it } from "vitest";
import { LOCALES, MESSAGES, type MessageKey, translator } from "./i18n";

const keys = Object.keys(MESSAGES["uz-Latn"]) as MessageKey[];
const placeholders = (text: string) => [...text.matchAll(/\{(\w+)\}/g)].map((match) => match[1]).sort();

describe("the four languages", () => {
  it("each has every message, none of them empty", () => {
    for (const locale of LOCALES) {
      expect(Object.keys(MESSAGES[locale]).sort()).toEqual([...keys].sort());
      for (const key of keys) expect(MESSAGES[locale][key].trim(), `${locale} ${key}`).not.toBe("");
    }
  });

  it("each uses the same placeholders, so no value goes missing in one language", () => {
    for (const key of keys) {
      const expected = placeholders(MESSAGES["uz-Latn"][key]);
      for (const locale of LOCALES) expect(placeholders(MESSAGES[locale][key]), `${locale} ${key}`).toEqual(expected);
    }
  });

  it("Latin Uzbek is in the 2026 alphabet: ö ğ ş ç, never oʻ gʻ sh ch or an apostrophe in their place", () => {
    for (const key of keys) {
      const text = MESSAGES["uz-Latn"][key].replace(/ChatGPT|“Choose Apps”|“Choose App…”|\{\w+\}/g, "");
      expect(text, key).not.toMatch(/[ogOG]['’‘`ʻ]/);
      expect(text, key).not.toMatch(/sh|ch|SH|CH|Sh|Ch/);
    }
  });

  it("the new letters are there", () => {
    const all = keys.map((key) => MESSAGES["uz-Latn"][key]).join(" ");
    for (const letter of ["ö", "ğ", "ş", "ç", "Ö", "Ş", "Ç"]) expect(all).toContain(letter);
  });

  it("Cyrillic Uzbek has not been left in Latin, apart from names", () => {
    for (const key of keys) {
      const text = MESSAGES["uz-Cyrl"][key].replace(/Yozma|Wayland|X11|F13–F24|“Choose Apps”|“Choose App…”|“Recently Requested”|“Override System Protections”|“Allow System & App Protection Override”|“Modify Settings”|\bOK\b|\bMac\b|⌘V|Google|Gemini|Telegram|\bStart\b|\/stop|Instagram|YouTube|Gmail|\bX\b|Windows|Caps Lock|Bluetooth|ChatGPT|Email|Ctrl|Alt|Pause|Scroll Lock|macOS|«Open System Settings»|«Allow»|Applications|\bFn\b|\bEsc\b|F13|F20|\bAI\b|Claude Code|\bClaude\b|\bCodex\b|\bMCP\b|Payme|RunPay|peymi|peyme|\bF\b|\bPro\b|\bPlus\b|\bCustom\b|\bmp3\b|\bm4a\b|\bogg\b|\bwav\b|\bflac\b|\{\w+\}/g, "");
      expect(text, key).not.toMatch(/[A-Za-z]/);
    }
  });

  it("Russian has not been left in Uzbek", () => {
    for (const key of keys) expect(MESSAGES.ru[key], key).not.toMatch(/[ўқғҳЎҚҒҲʻ]/);
  });
});

describe("translator", () => {
  it("is the same function each time: a new one each render reran every effect that uses it", () => {
    for (const locale of LOCALES) expect(translator(locale)).toBe(translator(locale));
    expect(translator("en")).not.toBe(translator("ru"));
  });

  it("fills in the values", () => {
    expect(translator("en")("settings.donateDeleted", { count: 150 })).toContain("150");
  });

  it("leaves a placeholder visible rather than hiding that a value is missing", () => {
    expect(translator("en")("settings.donateDeleted")).toContain("{count}");
  });
});

