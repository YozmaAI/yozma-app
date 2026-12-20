import { describe, expect, it } from "vitest";
import type { Referral } from "./api";
import { LOCALES, translator } from "./i18n";
import { INVITE_EVERY_DAYS, hasInviteSnippet, inviteDue } from "./invite";

const DAY = 24 * 60 * 60 * 1000;
const info: Referral = {
  enabled: true,
  mode: "words",
  code: "ABC234",
  link: "https://yozma.app/?ref=ABC234",
  invited: 0,
  qualified: 0,
  rewardWords: 300,
  bonusWords: 0,
  trial: { friends: 3, days: 7, words: 3000, granted: false },
  canEnterCode: false,
  invitedBy: false,
};

describe("the invite window", () => {
  it("opens the first time and then once a week", () => {
    const now = 100 * DAY;
    expect(inviteDue(info, null, now)).toBe(true);
    expect(inviteDue(info, now - DAY, now)).toBe(false);
    expect(inviteDue(info, now - INVITE_EVERY_DAYS * DAY, now)).toBe(true);
  });

  it("stays shut while inviting is off or once the Plus week is earned", () => {
    expect(inviteDue({ ...info, enabled: false }, null, DAY)).toBe(false);
    expect(inviteDue({ ...info, mode: "plus_trial", trial: { ...info.trial, granted: true } }, null, DAY)).toBe(false);
    expect(inviteDue({ ...info, mode: "plus_trial" }, null, DAY)).toBe(true);
  });
});

describe("the invite phrase", () => {
  it("is found whatever the capitals or spacing", () => {
    expect(hasInviteSnippet([{ id: 1, trigger: " Mening  yozma Taklifim ", body: "x" }])).toBe(true);
    expect(hasInviteSnippet([{ id: 1, trigger: "manzilim", body: "x" }])).toBe(false);
  });
});

describe("the trial's words", () => {
  it("promise a Pro week, and say only that a trial was given once it was, since earlier ones were Plus", () => {
    for (const locale of LOCALES) {
      const t = translator(locale);
      expect(t("invite.bodyTrial", { words: 300, friends: 3, days: 7 }), locale).toContain("Pro");
      expect(t("invite.trialProgress", { count: 1, friends: 3, days: 7, words: "3 000" }), locale).toContain("Pro");
      expect(t("invite.trialDone", { days: 7 }), locale).not.toMatch(/Plus|Pro/);
    }
  });
});
