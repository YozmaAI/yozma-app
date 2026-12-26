import { describe, expect, it } from "vitest";
import type { Account, Session } from "./api";
import { LOCALES, MESSAGES } from "./i18n";
import {
  ROLE_GROUPS,
  SOURCE_GROUPS,
  STAGES,
  correctLength,
  firstName,
  firstTry,
  groupOf,
  hintsFor,
  hoursSaved,
  isClean,
  isSkippable,
  languageOf,
  micProblem,
  progressOf,
  setupDoneElsewhere,
  signInStatus,
  speakingRate,
  speechFor,
  stageState,
  stepFromKept,
  stepsFor,
  timesFaster,
  typingRate,
  writingSample,
} from "./setup-flow";
import { ROLES, SOURCES } from "./survey";

const ALL = stepsFor(true, { askVoice: true, invites: true });

describe("the steps", () => {
  it("run from signing in to the invitation", () => {
    expect(ALL).toEqual(["signIn", "source", "role", "uses", "data", "access", "mic", "languages", "key", "message", "email", "list", "result", "savings", "plan", "invite"]);
  });

  it("ask about giving voices only while there is something to ask", () => {
    expect(stepsFor(true, { askVoice: false, invites: true })).not.toContain("data");
  });

  it("show the invitation only where inviting is switched on", () => {
    expect(stepsFor(true, { askVoice: true, invites: false }).at(-1)).toBe("plan");
  });

  it("leave out all that is about the account in a build without a backend", () => {
    expect(stepsFor(false, { askVoice: true, invites: true })).toEqual(["access", "mic", "languages", "key", "message", "email", "list", "result", "savings"]);
  });

  it("can all be got past: with their own button, or by skipping what waits for something", () => {
    expect(isSkippable("signIn"), "nothing can be dictated without an account").toBe(false);
    for (const step of ["source", "role", "uses", "access", "mic", "key", "message", "email", "list"] as const) expect(isSkippable(step), step).toBe(true);
    for (const step of ["data", "languages", "result", "savings", "plan", "invite"] as const) expect(isSkippable(step), step).toBe(false);
  });

  it("each belong to one stage of the strip, in the same order", () => {
    expect(STAGES.flatMap((stage) => stage.steps)).toEqual(ALL);
  });

  it("move the strip and its line forward, never back", () => {
    expect(STAGES.map((stage) => stageState(stage, "mic"))).toEqual(["past", "past", "now", "later", "later"]);
    const line = ALL.map((step) => progressOf(step, ALL));
    expect(line).toEqual([...line].sort((a, b) => a - b));
    expect(line.at(-1)).toBe(100);
  });

  it("go on from a step an older version kept, never to an empty window", () => {
    expect(stepFromKept(null)).toBeNull();
    expect(stepFromKept("access")).toBe("access");
    for (const old of ["try", "typing", "practice", "anything"]) expect(stepFromKept(old), old).toBe("access");
  });
});

describe("the wider answers", () => {
  it("open into answers the server knows, and every one of those can be given", () => {
    const given = (groups: Record<string, readonly string[]>, alone: string[]) => [...Object.values(groups).flat(), ...alone].sort();
    expect(given(SOURCE_GROUPS, ["friend", "search", "event", "other"])).toEqual([...SOURCES].sort());
    expect(given(ROLE_GROUPS, ["business", "other"])).toEqual([...ROLES].sort());
  });

  it("are found again from what was kept", () => {
    expect(groupOf(SOURCE_GROUPS, "instagram")).toBe("social");
    expect(groupOf(SOURCE_GROUPS, "friend")).toBe("friend");
    expect(groupOf(SOURCE_GROUPS, null)).toBeNull();
  });
});

describe("the speech language", () => {
  it("starts as Russian for the Russian screens and Uzbek for the rest", () => {
    expect(LOCALES.map(speechFor)).toEqual(["uz-UZ,en-US", "uz-UZ,en-US", "ru-RU,en-US", "uz-UZ,en-US"]);
  });

  it("goes to the setting and back unchanged", () => {
    for (const language of ["uz", "ru"] as const) expect(languageOf(hintsFor(language))).toBe(language);
  });
});

describe("the greeting", () => {
  it("is by the first name, if there is a name", () => {
    expect(firstName("Aziza Karimova")).toBe("Aziza");
    expect(firstName("  ")).toBeNull();
    expect(firstName(null)).toBeNull();
  });
});

describe("what is praised", () => {
  it("is a text the hesitation is really gone from", () => {
    for (const text of ["Eee, salom Bobur!", "Salom, hmm, Bobur", "Эээ, привет", "Umm hi"]) expect(isClean(text), text).toBe(false);
    for (const text of ["Salom Bobur! Ertaga uçraşamizmi?", "Kemma emas, mehmon", "Привет, это я"]) expect(isClean(text), text).toBe(true);
  });
});

describe("the first sentence", () => {
  const session = (state: string, text: string | null, startedAtMs = 200, errorCode: string | null = null): Session => ({
    id: state, state, startedAtMs, wordCount: 1, appCategory: "other", errorCode, releaseToTextMs: null, durationMs: 1000, text, hasAudio: false, original: null, handsFree: false,
  });

  it("is there once a dictation has text, typed or copied alike", () => {
    for (const state of ["done", "copied"]) expect(firstTry([session(state, "Salom")], 100).said?.text, state).toBe("Salom");
  });

  it("is not one from before, nor one still on its way", () => {
    expect(firstTry([session("done", "Salom", 50)], 100)).toEqual({ said: null, failure: null });
    expect(firstTry([session("processing", null)], 100)).toEqual({ said: null, failure: null });
    expect(firstTry([], 100)).toEqual({ said: null, failure: null });
  });

  it("says why it did not come, until the next one does", () => {
    const failed = session("failed", null, 200, "MIC_NOT_FOUND");
    expect(firstTry([failed], 100).failure).toBe("MIC_NOT_FOUND");
    expect(firstTry([session("done", "Salom", 300), failed], 100)).toMatchObject({ said: { text: "Salom" }, failure: null });
  });
});

describe("the measures at the end", () => {
  it("are to one decimal, and never less than once", () => {
    expect(timesFaster(160, 40)).toBe(4);
    expect(timesFaster(130, 40)).toBe(3.3);
    expect(timesFaster(30, 90)).toBe(1);
    expect(timesFaster(130, 0)).toBe(1);
  });

  it("take the pace from all that was said, and none from a word or two", () => {
    expect(speakingRate([{ wordCount: 3, durationMs: 2000 }, { wordCount: 9, durationMs: 4000 }])).toBe(120);
    expect(speakingRate([{ wordCount: 3, durationMs: 900 }])).toBeNull();
    expect(speakingRate([])).toBeNull();
  });

  it("count the hours of a working week, never below none", () => {
    expect(hoursSaved(4, 130, 40)).toBe(14);
    expect(hoursSaved(4, 40, 80)).toBe(0);
    expect(hoursSaved(4, 0, 40)).toBe(0);
  });

  it("count typing up to the first mistake, whatever sign stands for the apostrophe", () => {
    expect(correctLength("maʼno", "ma'no")).toBe(5);
    expect(typingRate("salom dunyo xato", "salom dunyo bugun", 30)).toBe(4);
    expect(typingRate("", "salom", 30)).toBe(0);
  });

  it("have a text long enough to type for half a minute in every language", () => {
    for (const locale of LOCALES) expect(MESSAGES[locale]["setup.typingText"].length, locale).toBeGreaterThan(120);
  });
});

describe("signInStatus", () => {
  const account: Account = { displayName: "Sinov", email: null, plan: "free", planUntil: null, usedWords: 0, limitWords: 1000, period: "week", resetsAt: 0, paymentsEnabled: false, freeTier: true, allowed: true, voiceDonationEnabled: false, announcement: null, updateRequired: false, waitlistPosition: null, telegram: "off" };

  it("does not take a token kept in Windows for a login", () => {
    expect(signInStatus(true, null), "not asked yet").toBe("checking");
    expect(signInStatus(undefined, null), "not even read yet").toBe("checking");
  });

  it("believes the backend", () => {
    expect(signInStatus(true, { status: "verified", account })).toBe("verified");
    expect(signInStatus(true, { status: "noLogin" })).toBe("signedOut");
    expect(signInStatus(true, { status: "noAnswer" })).toBe("noAnswer");
  });

  it("does not pass an account that could not dictate anyway", () => {
    expect(signInStatus(true, { status: "verified", account: { ...account, allowed: false } })).toBe("restricted");
  });

  it("with nothing kept there is nothing to ask", () => {
    expect(signInStatus(false, null)).toBe("signedOut");
    expect(signInStatus(false, { status: "verified", account }), "an answer from before signing out").toBe("signedOut");
  });
});

describe("setupDoneElsewhere", () => {
  const account: Account = { displayName: "Sinov", email: null, plan: "free", planUntil: null, usedWords: 0, limitWords: 1000, period: "week", resetsAt: 0, paymentsEnabled: false, freeTier: true, allowed: true, voiceDonationEnabled: false, announcement: null, updateRequired: false, waitlistPosition: null, telegram: "off" };

  it("skips the setup for an account that went through it on a computer before", () => {
    expect(setupDoneElsewhere({ status: "verified", account: { ...account, onboardedDesktop: true } })).toBe(true);
  });

  it("goes through it otherwise, also with a backend that does not say", () => {
    expect(setupDoneElsewhere({ status: "verified", account: { ...account, onboardedDesktop: false } })).toBe(false);
    expect(setupDoneElsewhere({ status: "verified", account })).toBe(false);
    expect(setupDoneElsewhere({ status: "noAnswer" })).toBe(false);
    expect(setupDoneElsewhere({ status: "noLogin" })).toBe(false);
    expect(setupDoneElsewhere(null)).toBe(false);
  });
});

describe("micProblem", () => {
  it("turns an error code into what can be said about it", () => {
    expect(micProblem(null)).toBeNull();
    expect(micProblem("MIC_DENIED_DESKTOP")).toBe("denied");
    expect(micProblem("MIC_DENIED_GLOBAL")).toBe("denied");
    expect(micProblem("MIC_NOT_FOUND")).toBe("missing");
    expect(micProblem("MIC_BUSY")).toBe("busy");
    expect(micProblem("SOMETHING_NEW")).toBe("other");
  });
});

describe("writingSample", () => {
  it("shows each choice the way it would really come out", () => {
    expect(writingSample({ script: "latin", apostrophe: "new" })).toContain("Özbekiston");
    expect(writingSample({ script: "latin", apostrophe: "official" })).toContain("Oʻzbekiston");
    expect(writingSample({ script: "latin", apostrophe: "ascii" })).toContain("O'zbekiston");
    expect(writingSample({ script: "cyrillic", apostrophe: "official" })).toContain("Ўзбекистон");
    expect(writingSample({ script: "cyrillic", apostrophe: "ascii" })).toContain("Ўзбекистон");
  });
});
