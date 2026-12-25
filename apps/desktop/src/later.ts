import type { Session, SystemAccess } from "./api";

/** What the setup no longer asks: said on the first page instead, one at a time, never in a dialog. */
export type Card = "kotib" | "typing" | "voice" | "handsFree" | "source";

const DAY_MS = 24 * 60 * 60 * 1000;
const PASTES_BEFORE_TYPING = 3;
const DICTATIONS_BEFORE_VOICE = 5;
const LONG_HOLD_MS = 20_000;
const DAYS_BEFORE_SOURCE = 3;

export interface CardFacts {
  dictations: number;
  /** Whole days since the setup ended. */
  daysSince: number;
  /** The longest dictation said with the key held down. */
  longestHoldMs: number;
  /** Texts the person had to paste, for want of the Mac's permission. */
  copiedPastes: number;
  typing: SystemAccess["typing"];
  /** The server takes voices, and this person does not give theirs. */
  voiceOpen: boolean;
  /** Kotib was opened to this account, and nobody here has been shown what it is. */
  kotibNew: boolean;
  seen: readonly Card[];
  shownToday: boolean;
}

/** The next card to show, if any: each once, and no more than one new one a day. */
export function nextCard(facts: CardFacts): Card | null {
  // News, not a tip: it waits for nothing.
  if (facts.kotibNew && !facts.seen.includes("kotib")) return "kotib";
  if (facts.shownToday) return null;
  const due: [Card, boolean][] = [
    // With only some apps chosen there is a mistake to put right, and the notice above says it.
    ["typing", facts.typing === "no" && facts.copiedPastes >= PASTES_BEFORE_TYPING],
    ["voice", facts.voiceOpen && facts.dictations >= DICTATIONS_BEFORE_VOICE],
    ["handsFree", facts.longestHoldMs > LONG_HOLD_MS],
    ["source", facts.daysSince >= DAYS_BEFORE_SOURCE],
  ];
  return due.find(([card, isDue]) => isDue && !facts.seen.includes(card))?.[0] ?? null;
}

export function factsFrom(sessions: readonly Session[]): Pick<CardFacts, "dictations" | "longestHoldMs" | "copiedPastes"> {
  const heard = sessions.filter((session) => session.state === "done" || session.state === "copied");
  return {
    dictations: heard.length,
    longestHoldMs: heard.reduce((longest, session) => (session.handsFree ? longest : Math.max(longest, session.durationMs)), 0),
    copiedPastes: heard.filter((session) => session.errorCode === "TYPING_NOT_ALLOWED").length,
  };
}

export function daysBetween(from: number, to: number): number {
  return Math.max(Math.floor((to - from) / DAY_MS), 0);
}

const DICTATIONS_BEFORE_INVITE = 5;

/** The invite window waits until Yozma has been of use, and never opens on the day of the setup. */
export function inviteMayOpen(dictations: number, setupAt: number | null, now: number): boolean {
  return dictations >= DICTATIONS_BEFORE_INVITE && (setupAt === null || new Date(setupAt).toDateString() !== new Date(now).toDateString());
}

const SETUP_KEY = "yozma.setup-at";
const OPEN_KEY = "yozma.setup-open";
const CARDS_KEY = "yozma.cards";
const TYPING_KEY = "yozma.typing-wanted";
const VOICE_KEY = "yozma.voice-kept";

function read(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

function write(key: string, value: string) {
  try {
    localStorage.setItem(key, value);
  } catch {
    // Only a convenience: at worst a card shows once more.
  }
}

/** When this version's setup ended here. Null for whoever was set up before it, or elsewhere. */
export function setupAt(): number | null {
  const value = Number(read(SETUP_KEY));
  return Number.isFinite(value) && value > 0 ? value : null;
}

export function rememberSetup(now: number) {
  write(SETUP_KEY, String(now));
}

/**
 * Whether to show the setup. The app takes anyone who has dictated for set up, and the first sentence
 * is said in the middle of the setup: one that has begun stays until it ends, also over a restart.
 */
export function showsSetup(onboarded: boolean, begun: boolean): boolean {
  return begun || !onboarded;
}

export const setupBegun = () => read(OPEN_KEY) === "1";
export const rememberBegun = (begun: boolean) => write(OPEN_KEY, begun ? "1" : "0");

/**
 * Whether this person has had the text typed for them, so that losing it is worth a word. Before
 * this version nobody could do without the permission.
 */
export function wantsTyping(): boolean {
  const kept = read(TYPING_KEY);
  return kept === null ? setupAt() === null : kept === "1";
}

export function rememberTyping(wanted: boolean) {
  write(TYPING_KEY, wanted ? "1" : "0");
}

/**
 * Whether this person has said their voice stays with them. The setup has giving chosen to begin
 * with, and must not choose it again for someone who comes back to the page after saying no.
 */
export const voiceKept = () => read(VOICE_KEY) === "1";
export const rememberVoiceKept = (kept: boolean) => write(VOICE_KEY, kept ? "1" : "0");

export interface ShownCards {
  seen: Card[];
  /** The one on the page, until it is closed or its day is over. */
  current: Card | null;
  day: string;
}

/** The older, longer setup asked these already, and an answer given there is not asked for again. */
const ASKED_BEFORE: Card[] = ["voice", "handsFree", "source"];

export function readCards(kept: string | null, setUpBefore: boolean): ShownCards {
  try {
    const cards = JSON.parse(kept ?? "") as ShownCards;
    if (Array.isArray(cards.seen)) return cards;
  } catch {
    // Nothing kept yet, or nothing readable.
  }
  return { seen: setUpBefore ? ASKED_BEFORE : [], current: null, day: "" };
}

export const shownCards = () => readCards(read(CARDS_KEY), setupAt() === null);
export const keepCards = (cards: ShownCards) => write(CARDS_KEY, JSON.stringify(cards));

/** The setup has asked these: whatever was said there, the first page does not ask again. */
export function rememberAsked(cards: readonly Card[]) {
  const now = readCards(read(CARDS_KEY), false);
  keepCards({ ...now, seen: [...new Set([...now.seen, ...cards])] });
}
