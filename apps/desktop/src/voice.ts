import type { Insights, VoiceProfile } from "./api";
import { type Locale, type MessageKey, type Translate } from "./i18n";
import { formatDecimal, wordsPerMinute } from "./format";
import { TYPICAL_TYPING_RATE, timesFaster } from "./setup-flow";

/** The same label is one row: a terminal is where code gets written too. */
const SAME_PLACE: Record<string, string> = { terminal: "code" };

export const CATEGORY_LABEL: Record<string, MessageKey> = {
  chat: "insights.appChat",
  browser: "insights.appBrowser",
  office: "insights.appDocument",
  email: "insights.appEmail",
  code: "insights.appCode",
  ai: "insights.appAi",
  notes: "insights.appNotes",
  other: "insights.appOther",
};

/** Categories that read the same, added up, most words first. */
export function mergeApps(apps: Insights["apps"]): Insights["apps"] {
  const words = new Map<string, number>();
  for (const app of apps) {
    const category = SAME_PLACE[app.category] ?? (app.category in CATEGORY_LABEL ? app.category : "other");
    words.set(category, (words.get(category) ?? 0) + app.words);
  }
  return [...words].map(([category, total]) => ({ category, words: total })).sort((a, b) => b.words - a.words || a.category.localeCompare(b.category));
}

export interface VoiceProgress {
  ready: boolean;
  /** Words still to say. */
  left: number;
  /** 0 to 1. */
  share: number;
}

export function voiceProgress(words: number, needed: number): VoiceProgress {
  const left = Math.max(0, needed - words);
  return { ready: left === 0, left, share: needed > 0 ? Math.min(1, words / needed) : 1 };
}

/** The local hour with the most words, the earlier one on a tie; null before any. */
export function busiestHour(hours: readonly number[]): number | null {
  let best: number | null = null;
  hours.forEach((words, hour) => {
    if (words > 0 && (best === null || words > hours[best]!)) best = hour;
  });
  return best;
}

export function hourRange(hour: number): string {
  const pad = (value: number) => String(value % 24).padStart(2, "0");
  return `${pad(hour)}:00–${pad(hour + 1)}:00`;
}

export type SentenceKind = "voice.short" | "voice.medium" | "voice.long";

export function sentenceKind(wordsPerSentence: number): SentenceKind {
  if (wordsPerSentence <= 8) return "voice.short";
  if (wordsPerSentence <= 16) return "voice.medium";
  return "voice.long";
}

/**
 * The paragraph about how someone speaks, put together here from their own numbers. No model
 * writes it and nothing is sent anywhere. A sentence with nothing behind it is left out.
 */
export function profileSentences(insights: Insights, profile: VoiceProfile | null, t: Translate, locale: Locale): string[] {
  const out: string[] = [];
  const rate = wordsPerMinute(insights.words, insights.speakingMs);
  if (rate) out.push(t("voice.pace", { rate, times: formatDecimal(timesFaster(rate, TYPICAL_TYPING_RATE), locale) }));
  const hour = busiestHour(insights.hours);
  const place = mergeApps(insights.apps)[0];
  if (hour !== null && place) out.push(t("voice.when", { time: hourRange(hour), place: t(CATEGORY_LABEL[place.category] ?? "insights.appOther") }));
  if (profile && profile.sentences > 0 && profile.words > 0) {
    const average = Math.round(profile.words / profile.sentences);
    out.push(t("voice.sentences", { count: average, kind: t(sentenceKind(average)) }));
  }
  if (insights.words >= 100) out.push(t("voice.fixes", { count: formatDecimal((insights.fixes / insights.words) * 100, locale) }));
  return out;
}
