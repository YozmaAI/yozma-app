import { describe, expect, it } from "vitest";
import type { Account, Session } from "./api";
import { LOCALES } from "./i18n";
import { firstTry, isSkippable, micProblem, setupDoneElsewhere, signInStatus, speechFor, stepFromKept, stepsFor, timesFaster, writingSample } from "./setup-flow";

const WINDOWS = { mac: false, typing: null };

describe("the steps", () => {
  it("are two on Windows and three on a Mac", () => {
    expect(stepsFor(true, WINDOWS)).toEqual(["signIn", "try"]);
    expect(stepsFor(true, { mac: true, typing: "no" })).toEqual(["signIn", "try", "typing"]);
    expect(stepsFor(true, { mac: true, typing: "chosen" }), "a few apps are not all of them").toContain("typing");
    expect(stepsFor(true, { mac: true, typing: null }), "not known yet").toContain("typing");
  });

  it("do not ask how the text gets into other apps where macOS allows it already", () => {
    expect(stepsFor(true, { mac: true, typing: "all" })).toEqual(["signIn", "try"]);
  });

  it("leave out signing in when there is no backend to sign in to", () => {
    expect(stepsFor(false, WINDOWS)).toEqual(["try"]);
  });

  it("can all be put off, but for signing in", () => {
    expect(isSkippable("signIn")).toBe(false);
    expect(isSkippable("try")).toBe(true);
    expect(isSkippable("typing")).toBe(true);
  });

  it("go on from a step an older version kept, never to an empty window", () => {
    expect(stepFromKept(null)).toBeNull();
    expect(stepFromKept("typing")).toBe("typing");
    for (const old of ["practice", "handsFree", "savings", "anything"]) expect(stepFromKept(old), old).toBe("try");
  });
});

describe("the speech language to start from", () => {
  it("is Russian for the Russian screens and Uzbek for the rest", () => {
    expect(LOCALES.map(speechFor)).toEqual(["uz-UZ,en-US", "uz-UZ,en-US", "ru-RU,en-US", "uz-UZ,en-US"]);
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

describe("how many times faster", () => {
  it("is to one decimal, and never less than once", () => {
    expect(timesFaster(160, 40)).toBe(4);
    expect(timesFaster(130, 40)).toBe(3.3);
    expect(timesFaster(30, 90)).toBe(1);
    expect(timesFaster(130, 0)).toBe(1);
  });
});

describe("signInStatus", () => {
  const account: Account = { displayName: "Sinov", email: null, plan: "free", planUntil: null, usedWords: 0, limitWords: 1000, period: "week", resetsAt: 0, paymentsEnabled: false, freeTier: true, allowed: true, voiceDonationEnabled: false, announcement: null, updateRequired: false, waitlistPosition: null };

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
  const account: Account = { displayName: "Sinov", email: null, plan: "free", planUntil: null, usedWords: 0, limitWords: 1000, period: "week", resetsAt: 0, paymentsEnabled: false, freeTier: true, allowed: true, voiceDonationEnabled: false, announcement: null, updateRequired: false, waitlistPosition: null };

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
