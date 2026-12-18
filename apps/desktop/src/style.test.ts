import { describe, expect, it } from "vitest";
import { STYLE_KEYS, styleRule, styled } from "./SettingsPage";

describe("the style choice", () => {
  it("is one choice written to every kind of app the engine knows", () => {
    expect(STYLE_KEYS).toEqual(["style_personal", "style_work", "style_email", "style_other"]);
  });

  it("reads a choice left from Official Uzbek as Formal, since no style rewrites words", () => {
    expect(styleRule("official")).toBe("formal");
    expect(styleRule("casual")).toBe("casual");
    expect(styleRule("very_casual")).toBe("very_casual");
    expect(styleRule("")).toBe("formal");
  });

  it("shows exactly what the engine does: the last full stop and sentence capitals, never a word", () => {
    const said = "Salom, ertaga tushlikka chiqamizmi? Soat 12 da boʻlsa, menga qulay.";
    expect(styled(said, "formal")).toBe(said);
    expect(styled(said, "casual")).toBe("Salom, ertaga tushlikka chiqamizmi? Soat 12 da boʻlsa, menga qulay");
    expect(styled(said, "very_casual")).toBe("salom, ertaga tushlikka chiqamizmi? soat 12 da boʻlsa, menga qulay");
    expect(styled("USB kerak.", "very_casual"), "a word in capitals is a name").toBe("USB kerak");
  });
});
