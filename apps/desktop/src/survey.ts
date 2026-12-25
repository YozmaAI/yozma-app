import { recordSurvey } from "./api";

export const SOURCES = ["telegram", "instagram", "youtube", "friend", "search", "event", "other"] as const;
export const USES = ["messages", "documents", "email", "ai", "code", "notes", "other"] as const;
export const ROLES = ["student", "teacher", "developer", "office", "business", "government", "media", "other"] as const;

export interface Answers {
  source: string | null;
  uses: string[];
  role: string | null;
}

const KEY = "yozma.about-you";

export function keptAnswers(): Answers {
  try {
    const kept = JSON.parse(localStorage.getItem(KEY) ?? "") as Partial<Answers>;
    return { source: kept.source ?? null, uses: kept.uses ?? [], role: kept.role ?? null };
  } catch {
    return { source: null, uses: [], role: null };
  }
}

/**
 * The questions are asked in different places and at different times, while the server keeps the last
 * answer whole: so what was said before goes along each time.
 */
export function answer(part: Partial<Answers>): Answers {
  const all = { ...keptAnswers(), ...part };
  try {
    localStorage.setItem(KEY, JSON.stringify(all));
  } catch {
    // It is still sent, only without what was said before.
  }
  void recordSurvey(all.source, all.uses, all.role).catch(() => {});
  return all;
}
