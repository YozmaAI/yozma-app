import { describe, expect, it } from "vitest";
import { STYLE_KEYS, ownStyleState, styleRule, styled } from "./SettingsPage";
import { needsModel } from "./TransformsPage";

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

describe("what each plan may choose", () => {
  it("keeps the own style to paid plans, and to the cloud model where the computer has its own", () => {
    expect(ownStyleState("free", { on_device: true, speech_engine: "cloud" })).toBe("locked");
    expect(ownStyleState("plus", { on_device: true, speech_engine: "device" })).toBe("needsCloud");
    expect(ownStyleState("pro", { on_device: true, speech_engine: "cloud" })).toBe("on");
    expect(ownStyleState("custom", { on_device: false, speech_engine: "device" })).toBe("on");
  });

  it("leaves changing the alphabet free and the transforms that ask a model to paid plans", () => {
    expect(needsModel("script")).toBe(false);
    expect(needsModel("polish")).toBe(true);
    expect(needsModel("formal")).toBe(true);
    expect(needsModel("custom-1")).toBe(true);
  });
});
