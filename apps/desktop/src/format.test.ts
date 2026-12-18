import { describe, expect, it } from "vitest";
import { dayKey, formatDate, formatDay, formatDecimal, formatLatency, formatNumber, formatQuota, formatTimeOfDay, localDay, longestStreak, monthName, stateNote, streakDays, weeksOfDays, wordsPerMinute } from "./format";
import { translator } from "./i18n";

const uz = translator("uz-Latn");
const en = translator("en");
const NB = " ";

describe("formatQuota", () => {
  it("shows the week's words against the limit", () => {
    expect(formatQuota(0, 5000, "week", uz)).toBe(`Bu hafta 0 / 5${NB}000 söz`);
    expect(formatQuota(1234, 5000, "week", uz)).toBe(`Bu hafta 1${NB}234 / 5${NB}000 söz`);
  });

  it("a paid period is not called a week", () => {
    expect(formatQuota(10, 12000, "plan", en)).toBe(`This month 10 / 12${NB}000 words`);
  });

  it("mentions no limit on a plan without one", () => {
    expect(formatQuota(1234567, null, "week", uz)).toBe(`Bu hafta 1${NB}234${NB}567 söz, çeklovsiz`);
    expect(formatQuota(10, null, "week", en)).toBe("This week 10 words, no limit");
  });
});

describe("formatNumber", () => {
  it("keeps thousands apart and on one line", () => {
    expect(formatNumber(79)).toBe("79");
    expect(formatNumber(2000)).toBe(`2${NB}000`);
  });
});

describe("formatDecimal", () => {
  it("writes the decimal mark the way each language does", () => {
    expect(formatDecimal(3.3, "uz-Latn")).toBe("3,3");
    expect(formatDecimal(3.3, "en")).toBe("3.3");
    expect(formatDecimal(4, "ru")).toBe("4");
  });
});

describe("the history's days", () => {
  const now = new Date(2026, 10, 15, 18, 0);

  it("shows the time of day in 24 hours", () => {
    expect(formatTimeOfDay(new Date(2026, 10, 15, 9, 5).getTime())).toBe("09:05");
    expect(formatTimeOfDay(new Date(2026, 10, 15, 21, 37).getTime())).toBe("21:37");
  });

  it("calls today and yesterday by name", () => {
    expect(formatDay(dayKey(new Date(2026, 10, 15, 0, 1).getTime(), now), "uz-Latn", uz)).toBe("Bugun");
    expect(formatDay(dayKey(new Date(2026, 10, 14, 23, 59).getTime(), now), "en", en)).toBe("Yesterday");
  });

  it("writes other days in the language of the interface", () => {
    const earlier = dayKey(new Date(2026, 9, 31, 23, 59).getTime(), now);
    expect(formatDay(earlier, "uz-Latn", uz)).toBe("31-okt");
    expect(formatDay(earlier, "uz-Cyrl", translator("uz-Cyrl"))).toBe("31-окт");
    expect(formatDay(earlier, "ru", translator("ru"))).toBe("31 окт");
    expect(formatDay(earlier, "en", en)).toBe("31 Oct");
  });

  it("puts two dictations of one day under one heading, whatever the hour", () => {
    expect(dayKey(new Date(2026, 10, 10, 0, 0).getTime(), now).id).toBe(dayKey(new Date(2026, 10, 10, 23, 59).getTime(), now).id);
  });
});

describe("streakDays", () => {
  const today = localDay(new Date(2026, 10, 15, 12, 0));

  it("counts days in a row up to today", () => {
    expect(streakDays([today, today - 1, today - 2, today - 5], today)).toBe(3);
  });

  it("does not break before today's first dictation", () => {
    expect(streakDays([today - 1, today - 2], today)).toBe(2);
  });

  it("ends with a day missed", () => {
    expect(streakDays([today - 2, today - 3], today)).toBe(0);
    expect(streakDays([], today)).toBe(0);
  });
});

describe("longestStreak", () => {
  it("finds the longest run, in whatever order the days come", () => {
    expect(longestStreak([10, 3, 2, 11, 12, 13, 1])).toBe(4);
    expect(longestStreak([5, 5, 5])).toBe(1);
    expect(longestStreak([])).toBe(0);
  });
});

describe("weeksOfDays", () => {
  const monday = localDay(new Date(Date.UTC(2026, 10, 2, 12))); // A Monday.

  it("ends with the week of today, starting on its Monday", () => {
    const weeks = weeksOfDays(monday + 3, 3);
    expect(weeks).toHaveLength(3);
    expect(weeks[2]!.monday).toBe(monday);
    expect(weeks[2]!.days).toHaveLength(7);
    expect(weeks[0]!.monday).toBe(monday - 14);
  });

  it("counts a Sunday in the week it ends", () => {
    expect(weeksOfDays(monday + 6, 1)[0]!.monday).toBe(monday);
    expect(weeksOfDays(monday + 7, 1)[0]!.monday).toBe(monday + 7);
  });
});

describe("monthName", () => {
  it("speaks the language of the interface", () => {
    expect(monthName(9, "uz-Latn")).toBe("okt");
    expect(monthName(9, "en")).toBe("Oct");
  });
});

describe("formatLatency", () => {
  it("uses milliseconds below a second and a decimal comma above", () => {
    expect(formatLatency(635)).toBe("635 ms");
    expect(formatLatency(1840)).toBe("1,8 s");
    expect(formatLatency(1840, "ru")).toBe("1,8 s");
  });

  it("uses a decimal point in English", () => {
    expect(formatLatency(1840, "en")).toBe("1.8 s");
  });

  it("marks missing values", () => {
    expect(formatLatency(null)).toBe("—");
  });
});

describe("stateNote", () => {
  it("says nothing about a dictation that went well or is still going", () => {
    expect(stateNote("done", uz)).toBeNull();
    expect(stateNote("recording", uz)).toBeNull();
  });

  it("says what happened otherwise", () => {
    expect(stateNote("copied", uz)).toBe("Oynaga tuşmadi, matn saqlandi");
    expect(stateNote("failed", en)).toBe("Failed");
  });
});

describe("wordsPerMinute", () => {
  it("counts words against the time spent speaking", () => {
    expect(wordsPerMinute(5, 2000)).toBe(150);
  });

  it("says nothing when the clip is too short to mean anything", () => {
    expect(wordsPerMinute(1, 500)).toBeNull();
    expect(wordsPerMinute(2, 5000)).toBeNull();
    expect(wordsPerMinute(5, 900)).toBeNull();
  });
});

describe("formatDate", () => {
  it("names the month in each language, since the WebView has no Uzbek months", () => {
    const ninth = new Date(2026, 10, 9, 12).getTime();
    expect(formatDate(ninth, "uz-Latn")).toBe("9-noy");
    expect(formatDate(ninth, "ru")).toBe("9 ноя");
    expect(formatDate(ninth, "en")).toBe("9 Nov");
  });
});

describe("parseSnippets", () => {
  it("takes an arrow, a bar or a tab, and skips anything else", async () => {
    const { parseSnippets } = await import("./SnippetsPage");
    expect(parseSnippets("manzilim → Navoiy 12\nimzo | Hurmat bilan\nkarta\t8600 1234\nbo'sh qator\n → yo'q")).toEqual([
      { trigger: "manzilim", body: "Navoiy 12" },
      { trigger: "imzo", body: "Hurmat bilan" },
      { trigger: "karta", body: "8600 1234" },
    ]);
  });
});

