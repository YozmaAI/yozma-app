import { describe, expect, it } from "vitest";
import { LOCALES, translator } from "./i18n";

/** The plan table's words, the way `PlanTable` fills them in. */
describe("the plans table", () => {
  it("shows no word limit for Free in any language, only the dictionary's size", () => {
    for (const locale of LOCALES) {
      const free = translator(locale)("billing.freeFeatures", { terms: 50 });
      expect(free, locale).toContain("50");
      expect(free, locale).not.toContain("{");
      expect(free, locale).not.toMatch(/1[  ,.]?000/);
    }
  });

  it("marks Kotib as coming in Plus and Pro, since it is not out yet", () => {
    const soon = { "uz-Latn": "tez kunda", "uz-Cyrl": "тез кунда", ru: "скоро", en: "soon" } as const;
    for (const locale of LOCALES) {
      const t = translator(locale);
      for (const lines of [t("billing.plusFeatures", { words: "12 000", meetings: 3 }), t("billing.proFeatures", { words: "30 000" })]) {
        const kotib = lines.split("|").find((line) => /Kotib|Котиб/.test(line));
        expect(kotib, `${locale}: ${lines}`).toContain(soon[locale]);
        expect(lines, locale).not.toContain("{");
      }
    }
  });
});
