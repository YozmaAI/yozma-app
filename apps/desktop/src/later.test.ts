import { describe, expect, it, vi } from "vitest";
import type { Session } from "./api";
import { type CardFacts, daysBetween, factsFrom, inviteMayOpen, nextCard, readCards, rememberVoiceKept, showsSetup, voiceKept } from "./later";

const DAY = 24 * 60 * 60 * 1000;
const everything: CardFacts = { dictations: 9, daysSince: 9, longestHoldMs: 60_000, copiedPastes: 9, typing: "no", voiceOpen: true, kotibNew: false, seen: [], shownToday: false };
const nothing: CardFacts = { dictations: 0, daysSince: 0, longestHoldMs: 0, copiedPastes: 0, typing: "all", voiceOpen: false, kotibNew: false, seen: [], shownToday: false };

describe("the cards after the setup", () => {
  it("come one at a time, each once, in order", () => {
    const seen: CardFacts["seen"][number][] = [];
    for (let card = nextCard(everything); card; card = nextCard({ ...everything, seen })) seen.push(card);
    expect(seen).toEqual(["typing", "voice", "handsFree", "source"]);
  });

  it("come no more than one a day", () => {
    expect(nextCard({ ...everything, shownToday: true })).toBeNull();
  });

  it("wait for a reason", () => {
    expect(nextCard(nothing), "the first day is quiet").toBeNull();
    expect(nextCard({ ...nothing, typing: "no", copiedPastes: 2 })).toBeNull();
    expect(nextCard({ ...nothing, typing: "no", copiedPastes: 3 })).toBe("typing");
    expect(nextCard({ ...nothing, typing: "all", copiedPastes: 30 }), "allowed since").toBeNull();
    expect(nextCard({ ...nothing, longestHoldMs: 20_000 })).toBeNull();
    expect(nextCard({ ...nothing, longestHoldMs: 20_001 })).toBe("handsFree");
    expect(nextCard({ ...nothing, daysSince: 2 })).toBeNull();
    expect(nextCard({ ...nothing, daysSince: 3 })).toBe("source");
  });

  it("ask for voices after five dictations, and never when nobody takes them or they are given", () => {
    expect(nextCard({ ...nothing, voiceOpen: true, dictations: 4 })).toBeNull();
    expect(nextCard({ ...nothing, voiceOpen: true, dictations: 5 })).toBe("voice");
    expect(nextCard({ ...nothing, voiceOpen: false, dictations: 50 })).toBeNull();
  });
});

describe("the setup", () => {
  it("stays until it ends, though the first sentence already counts as having dictated", () => {
    expect(showsSetup(false, false)).toBe(true);
    expect(showsSetup(true, true)).toBe(true);
    expect(showsSetup(true, false)).toBe(false);
  });
});

describe("what was shown", () => {
  it("counts the older setup's questions as asked for whoever came through it", () => {
    expect(readCards(null, true).seen).toEqual(["voice", "handsFree", "source"]);
    expect(readCards(null, false).seen).toEqual([]);
    expect(readCards("broken", false).seen).toEqual([]);
  });

  it("is read back as it was kept", () => {
    const kept = { seen: ["voice"], current: "voice", day: "today" };
    expect(readCards(JSON.stringify(kept), true)).toEqual(kept);
  });
});

describe("the facts", () => {
  const session = (part: Partial<Session>): Session => ({
    id: "x", state: "done", startedAtMs: 0, wordCount: 1, appCategory: "other", errorCode: null, releaseToTextMs: null, durationMs: 1000, text: "a", hasAudio: false, original: null, handsFree: false, ...part,
  });

  it("count what was heard, and only the holds of the key", () => {
    const facts = factsFrom([
      session({ durationMs: 21_000 }),
      session({ durationMs: 90_000, handsFree: true }),
      session({ state: "copied", errorCode: "TYPING_NOT_ALLOWED" }),
      session({ state: "copied", errorCode: "TARGET_FOCUS_CHANGED" }),
      session({ state: "failed", text: null, durationMs: 99_000 }),
      session({ state: "cancelled", text: null }),
    ]);
    expect(facts).toEqual({ dictations: 4, longestHoldMs: 21_000, copiedPastes: 1 });
  });

  it("count whole days and never backwards", () => {
    expect(daysBetween(0, 3 * DAY - 1)).toBe(2);
    expect(daysBetween(5 * DAY, 0)).toBe(0);
  });
});

describe("the invite window", () => {
  const noon = new Date(2026, 11, 24, 12).getTime();

  it("never opens on the day of the setup, nor before Yozma was of use", () => {
    expect(inviteMayOpen(50, noon - 60_000, noon)).toBe(false);
    expect(inviteMayOpen(4, noon - DAY, noon)).toBe(false);
    expect(inviteMayOpen(5, noon - DAY, noon)).toBe(true);
    expect(inviteMayOpen(5, null, noon), "set up before this version").toBe(true);
  });
});

describe("the news that Kotib is open", () => {
  it("comes first, once, and on a day that has had its card", () => {
    expect(nextCard({ ...nothing, kotibNew: true, shownToday: true })).toBe("kotib");
    expect(nextCard({ ...everything, kotibNew: true })).toBe("kotib");
    expect(nextCard({ ...nothing, kotibNew: true, seen: ["kotib"] })).toBeNull();
    expect(nextCard(nothing)).toBeNull();
  });
});

describe("the voice question in the setup", () => {
  it("does not choose giving again for someone who said no", () => {
    const kept = new Map<string, string>();
    vi.stubGlobal("localStorage", { getItem: (key: string) => kept.get(key) ?? null, setItem: (key: string, value: string) => kept.set(key, value) });
    expect(voiceKept()).toBe(false);
    rememberVoiceKept(true);
    expect(voiceKept()).toBe(true);
    rememberVoiceKept(false);
    expect(voiceKept()).toBe(false);
    vi.unstubAllGlobals();
  });
});
