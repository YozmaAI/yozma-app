import type { Locale, Translate } from "./i18n";

/** Written out: the browser's own Uzbek locale data is not reliable across WebView2 builds. */
const MONTHS: Record<Locale, string[]> = {
  "uz-Latn": ["yan", "fev", "mar", "apr", "may", "iyun", "iyul", "avg", "sen", "okt", "noy", "dek"],
  "uz-Cyrl": ["янв", "фев", "мар", "апр", "май", "июн", "июл", "авг", "сен", "окт", "ноя", "дек"],
  ru: ["янв", "фев", "мар", "апр", "мая", "июн", "июл", "авг", "сен", "окт", "ноя", "дек"],
  en: ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"],
};

export function formatLatency(ms: number | null, locale: Locale = "uz-Latn"): string {
  if (ms === null) return "—";
  if (ms < 1000) return `${ms} ms`;
  const seconds = (ms / 1000).toFixed(1);
  return `${locale === "en" ? seconds : seconds.replace(".", ",")} s`;
}

/** One decimal at most, with the comma Uzbek and Russian use. */
export function formatDecimal(value: number, locale: Locale): string {
  const text = String(Math.round(value * 10) / 10);
  return locale === "en" ? text : text.replace(".", ",");
}

/** Thousands apart with a thin gap, the way Uzbek and Russian write them. */
export function formatNumber(value: number): string {
  return String(value).replace(/\B(?=(\d{3})+$)/g, "\u00a0");
}

/** The week's words, with no limit shown on a plan that has none. */
export function formatQuota(usedWords: number, limitWords: number | null, period: "week" | "plan", t: Translate): string {
  const used = formatNumber(usedWords);
  if (limitWords === null) return t("account.quotaUnlimited", { used });
  return t(period === "week" ? "account.quota" : "account.quotaPlan", { used, limit: formatNumber(limitWords) });
}

/**
 * Words a minute while actually speaking. Too short a clip says nothing, and one word in half a
 * second must not boast of 120.
 */
export function wordsPerMinute(words: number, durationMs: number): number | null {
  if (words < 3 || durationMs < 1000) return null;
  return Math.round((words / durationMs) * 60_000);
}

export function formatTimeOfDay(ms: number): string {
  const date = new Date(ms);
  return `${String(date.getHours()).padStart(2, "0")}:${String(date.getMinutes()).padStart(2, "0")}`;
}

/** A calendar day here, counted from 1970, with the clock's local offset taken out. */
export function localDay(date: Date): number {
  return Math.floor((date.getTime() - date.getTimezoneOffset() * 60_000) / 86_400_000);
}

export type DayKey = { id: number; kind: "today" | "yesterday" | "date"; ms: number };

export function dayKey(ms: number, now: Date): DayKey {
  const id = localDay(new Date(ms));
  const today = localDay(now);
  return { id, kind: id === today ? "today" : id === today - 1 ? "yesterday" : "date", ms };
}

/** Over a group of history rows. */
export function formatDay(day: DayKey, locale: Locale, t: Translate): string {
  if (day.kind === "today") return t("history.today");
  if (day.kind === "yesterday") return t("history.yesterday");
  return formatDate(day.ms, locale);
}

/** A date the way the history writes it: 9-noy, 9 ноя, 9 Nov. The WebView has no Uzbek months of its own. */
export function formatDate(ms: number, locale: Locale): string {
  const date = new Date(ms);
  const month = MONTHS[locale][date.getMonth()];
  return locale === "uz-Latn" || locale === "uz-Cyrl" ? `${date.getDate()}-${month}` : `${date.getDate()} ${month}`;
}

/** Days in a row with a dictation, ending today or, if today has none yet, yesterday. */
export function streakDays(days: number[], today: number): number {
  const seen = new Set(days);
  let day = seen.has(today) ? today : today - 1;
  let streak = 0;
  while (seen.has(day)) {
    streak += 1;
    day -= 1;
  }
  return streak;
}

/** The longest run of days in a row, in a list of days in any order. */
export function longestStreak(days: readonly number[]): number {
  const sorted = [...new Set(days)].sort((a, b) => a - b);
  let best = 0;
  let run = 0;
  for (const [index, day] of sorted.entries()) {
    run = index > 0 && sorted[index - 1] === day - 1 ? run + 1 : 1;
    best = Math.max(best, run);
  }
  return best;
}

export interface WeekOfDays {
  monday: number;
  days: number[];
}

/** The last `count` weeks, oldest first, each Monday to Sunday. Day 0, 1970-01-01, was a Thursday. */
export function weeksOfDays(today: number, count: number): WeekOfDays[] {
  const thisMonday = today - ((today + 3) % 7);
  return Array.from({ length: count }, (_, index) => {
    const monday = thisMonday - (count - 1 - index) * 7;
    return { monday, days: Array.from({ length: 7 }, (__, offset) => monday + offset) };
  });
}

export function monthName(month: number, locale: Locale): string {
  return MONTHS[locale][month] ?? "";
}

/** What a row of the history says besides its text. A row that went well says nothing. */
export function stateNote(state: string, t: Translate): string | null {
  switch (state) {
    case "done":
      return null;
    case "copied":
      return t("state.copied");
    case "cancelled":
      return t("state.cancelled");
    case "failed":
      return t("state.failed");
    default:
      return null;
  }
}
