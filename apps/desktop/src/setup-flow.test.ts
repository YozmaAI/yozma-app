import { describe, expect, it } from "vitest";
import type { Account } from "./api";
import {
  SPEECH_MODEL_MB,
  STAGES,
  canLeave,
  correctLength,
  hintsFor,
  hoursSaved,
  isSkippable,
  languagesOf,
  micProblem,
  needsProof,
  progressOf,
  setupDoneElsewhere,
  signInStatus,
  stageState,
  stepsFor,
  timesFaster,
  toggleLanguage,
  typingRate,
  writingSample,
} from "./setup-flow";

describe("the steps", () => {
  it("run in the planned order and end with being ready", () => {
    expect(stepsFor(true)).toEqual(["signIn", "about", "languages", "mic", "key", "practice", "handsFree", "result", "savings"]);
  });

  it("leave out signing in when there is no backend to sign in to", () => {
    expect(stepsFor(false)).not.toContain("signIn");
  });

  it("ask about giving voices right after the languages, only while the server collects them", () => {
    expect(stepsFor(true)).not.toContain("voice");
    expect(stepsFor(true, true)).toEqual(["signIn", "about", "languages", "voice", "mic", "key", "practice", "handsFree", "result", "savings"]);
    expect(stepsFor(false, true), "no backend, nobody to give to").not.toContain("voice");
  });

  it("let only a login the backend has confirmed past signing in", () => {
    expect(canLeave("signIn", { signIn: "verified" })).toBe(true);
    for (const signIn of ["checking", "signedOut", "restricted", "noAnswer"] as const) {
      expect(canLeave("signIn", { signIn }), signIn).toBe(false);
    }
    expect(canLeave("mic", { signIn: "signedOut" })).toBe(true);
    expect(isSkippable("signIn")).toBe(false);
  });

  it("let the microphone check and the practice be skipped, since nothing depends on them", () => {
    for (const step of ["mic", "practice", "handsFree"] as const) expect(isSkippable(step), step).toBe(true);
    expect(isSkippable("key")).toBe(false);
  });

  it("keep Continue for what has actually worked", () => {
    for (const step of ["mic", "key", "practice", "handsFree"] as const) expect(needsProof(step), step).toBe(true);
    for (const step of ["about", "languages", "result", "savings"] as const) expect(needsProof(step), step).toBe(false);
    expect(isSkippable("languages"), "a speech setting has to come out of it").toBe(false);
  });

  it("never leave a step with neither way forward", () => {
    // The key has no skip, and it does not need one: without the key nothing can be dictated.
    for (const step of stepsFor(true)) {
      if (needsProof(step) && step !== "key") expect(isSkippable(step), step).toBe(true);
    }
  });
});

describe("the strip along the top", () => {
  const steps = stepsFor(true, true);

  it("has a stage for every step, in order, with none left out", () => {
    expect(STAGES.flatMap((stage) => stage.steps)).toEqual(steps);
  });

  it("knows what is behind, what is now and what is ahead", () => {
    expect(STAGES.map((stage) => stageState(stage, "key", steps))).toEqual(["past", "now", "later", "later"]);
    expect(STAGES.map((stage) => stageState(stage, "languages", steps))).toEqual(["past", "now", "later", "later"]);
    expect(STAGES.map((stage) => stageState(stage, "signIn", steps))).toEqual(["now", "later", "later", "later"]);
  });

  it("moves its line forward with every step and never quite ends", () => {
    const line = steps.map((step) => progressOf(step, steps));
    expect(line).toEqual([...line].sort((a, b) => a - b));
    expect(new Set(line).size).toBe(steps.length);
    expect(line[line.length - 1]).toBeLessThan(100);
  });
});

describe("the languages", () => {
  it("start from what the speech setting says", () => {
    expect(languagesOf("uz-UZ,en-US")).toEqual(["uz"]);
    expect(languagesOf("ru-RU,en-US")).toEqual(["ru"]);
  });

  it("make the speech setting, Uzbek first whenever it is chosen", () => {
    expect(hintsFor(["uz"])).toBe("uz-UZ,en-US");
    expect(hintsFor(["ru"])).toBe("ru-RU,en-US");
    expect(hintsFor(["ru", "uz"])).toBe("uz-UZ,en-US");
    expect(hintsFor([]), "nothing chosen saves nothing").toBeNull();
  });

  it("tick on and off and keep their order", () => {
    expect(toggleLanguage(["uz"], "ru")).toEqual(["uz", "ru"]);
    expect(toggleLanguage(["ru"], "uz")).toEqual(["uz", "ru"]);
    expect(toggleLanguage(["uz", "ru"], "uz")).toEqual(["ru"]);
    expect(toggleLanguage(["uz"], "uz")).toEqual([]);
  });

  it("each say how much room their model takes", () => {
    for (const size of Object.values(SPEECH_MODEL_MB)) expect(size).toBeGreaterThan(0);
  });
});

describe("the numbers at the end", () => {
  it("say how many times faster, and never less than once", () => {
    expect(timesFaster(160, 40)).toBe(4);
    expect(timesFaster(130, 40)).toBe(3.3);
    expect(timesFaster(30, 90)).toBe(1);
    expect(timesFaster(130, 0)).toBe(1);
  });

  it("count a five-day week, and nobody saves less than nothing", () => {
    expect(hoursSaved(6, 160, 40)).toBe(23);
    expect(hoursSaved(6, 40, 90)).toBe(0);
    expect(hoursSaved(6, 0, 40)).toBe(0);
  });
});

describe("the typing race", () => {
  const sample = "Oʻzbekiston goʻzal";

  it("does not punish anyone for which sign they type in oʻ", () => {
    for (const sign of ["'", "ʻ", "ʼ", "`", "‘", "’"]) expect(correctLength(`O${sign}zbek`, sample), sign).toBe(6);
  });

  it("stops counting at the first mistake", () => {
    expect(correctLength("Oʻzbx", sample)).toBe(4);
    expect(correctLength("", sample)).toBe(0);
  });

  it("counts whole words a minute", () => {
    expect(typingRate("Oʻzbekiston goʻzal", sample, 6)).toBe(20);
    expect(typingRate("", sample, 30)).toBe(0);
    expect(typingRate("Oʻzbekiston", sample, 0)).toBe(0);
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
