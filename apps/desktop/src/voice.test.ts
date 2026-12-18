import { describe, expect, it } from "vitest";
import type { Insights, VoiceProfile } from "./api";
import { translator } from "./i18n";
import { busiestHour, hourRange, mergeApps, profileSentences, sentenceKind, voiceProgress } from "./voice";

const insights = (overrides: Partial<Insights> = {}): Insights => ({
  words: 2400,
  speakingMs: 1_200_000,
  fixes: 60,
  dictionaryFixes: 12,
  hours: Array.from({ length: 24 }, (_, hour) => (hour === 14 ? 900 : hour === 9 ? 300 : 0)),
  voiceProfileWords: 2000,
  savedHours: 0.5,
  days: [],
  apps: [
    { category: "chat", words: 1500 },
    { category: "terminal", words: 500 },
    { category: "code", words: 400 },
  ],
  ...overrides,
});

const profile: VoiceProfile = { dictations: 10, words: 120, sentences: 10, topWord: null, catchphrase: null, mostFixed: null };

describe("the voice profile", () => {
  it("opens at its number of words and says how many are left", () => {
    expect(voiceProgress(1500, 2000)).toEqual({ ready: false, left: 500, share: 0.75 });
    expect(voiceProgress(2000, 2000)).toEqual({ ready: true, left: 0, share: 1 });
    expect(voiceProgress(9000, 2000).share).toBe(1);
  });

  it("finds the busiest local hour, and none before any words", () => {
    expect(busiestHour(insights().hours)).toBe(14);
    expect(busiestHour(Array(24).fill(0))).toBeNull();
    expect(hourRange(23)).toBe("23:00–00:00");
  });

  it("counts a terminal as the same place as code, so no label shows twice", () => {
    expect(mergeApps(insights().apps)).toEqual([
      { category: "chat", words: 1500 },
      { category: "code", words: 900 },
    ]);
    expect(mergeApps([{ category: "something-new", words: 3 }])).toEqual([{ category: "other", words: 3 }]);
  });

  it("calls sentences short, medium or long", () => {
    expect([sentenceKind(6), sentenceKind(12), sentenceKind(20)]).toEqual(["voice.short", "voice.medium", "voice.long"]);
  });

  it("writes the paragraph from real numbers only", () => {
    const t = translator("uz-Latn");
    const sentences = profileSentences(insights(), profile, t, "uz-Latn");
    expect(sentences).toEqual([
      "Siz daqiqasiga 120 söz gapirasiz, bu klaviaturadan 3 barobar tez.",
      "Eng faol vaqtingiz 14:00–15:00, eng köp yozadigan joyingiz: Xabarlar.",
      "Gaplaringiz örtaça 12 sözdan iborat, yaʼni örtaça uzunlikda.",
      "Har 100 sözingizga Yozma örtaça 2,5 ta tuzatiş kiritadi.",
    ]);
  });

  it("leaves out what it has nothing behind", () => {
    const t = translator("en");
    const empty = insights({ words: 0, speakingMs: 0, hours: Array(24).fill(0), apps: [] });
    expect(profileSentences(empty, null, t, "en")).toEqual([]);
  });
});
