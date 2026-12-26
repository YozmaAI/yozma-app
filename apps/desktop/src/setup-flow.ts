import type { LoginCheck, Session, Settings } from "./api";
import type { Locale, MessageKey } from "./i18n";

/** The first-run steps, as data, so the order and the skipping can be tested without a window. */
export type Step =
  | "signIn"
  | "source"
  | "role"
  | "uses"
  | "data"
  | "access"
  | "mic"
  | "languages"
  | "key"
  | "message"
  | "email"
  | "list"
  | "result"
  | "savings"
  | "plan"
  | "invite";

const ALL_STEPS: Step[] = ["signIn", "source", "role", "uses", "data", "access", "mic", "languages", "key", "message", "email", "list", "result", "savings", "plan", "invite"];

/** The step's name in the numbers of use, which are in lower case. */
export const usedName = (step: Step) => `setup.${step.replace(/[A-Z]/g, (letter) => `_${letter.toLowerCase()}`)}`;
export const EVERY_STEP: readonly Step[] = ALL_STEPS;

export interface StepFacts {
  /** The server takes voices and this person does not give theirs: only then is there a question. */
  askVoice: boolean;
  /** Inviting is switched on, so there is a link to show. */
  invites: boolean;
}

/** Steps that are about the account. A build without a backend has none to speak of. */
const WITH_ACCOUNT: Step[] = ["signIn", "source", "role", "uses", "data", "plan", "invite"];

export function stepsFor(backendAvailable: boolean, { askVoice, invites }: StepFacts): Step[] {
  return ALL_STEPS.filter((step) => (backendAvailable || !WITH_ACCOUNT.includes(step)) && (step !== "data" || askVoice) && (step !== "invite" || invites));
}

/** The strip along the top names a stage, not each step. */
export const STAGES: { label: MessageKey; steps: Step[] }[] = [
  { label: "setup.stageSignIn", steps: ["signIn", "source", "role", "uses", "data"] },
  { label: "setup.stageAccess", steps: ["access"] },
  { label: "setup.stageSetUp", steps: ["mic", "languages", "key"] },
  { label: "setup.stageLearn", steps: ["message", "email", "list"] },
  { label: "setup.stageReady", steps: ["result", "savings", "plan", "invite"] },
];

export type StageState = "past" | "now" | "later";

export function stageState(stage: (typeof STAGES)[number], step: Step): StageState {
  if (stage.steps.includes(step)) return "now";
  return ALL_STEPS.indexOf(stage.steps[0]!) < ALL_STEPS.indexOf(step) ? "past" : "later";
}

/** How far the line under the strip has come, in percent. It ends with the last step, not before. */
export function progressOf(step: Step, steps: readonly Step[]): number {
  return Math.round(((steps.indexOf(step) + 1) / Math.max(steps.length, 1)) * 100);
}

const KEPT_STEP = "yozma-setup-step";
/** For when Yozma opens anew in the middle of the setup: it goes on from there, once. */
export function keepStep(step: Step) {
  localStorage.setItem(KEPT_STEP, step);
}
export function takeKeptStep(): Step | null {
  const kept = localStorage.getItem(KEPT_STEP);
  localStorage.removeItem(KEPT_STEP);
  return stepFromKept(kept);
}

/** Older versions had other steps. Whoever stopped at one of those was past signing in. */
export function stepFromKept(kept: string | null): Step | null {
  if (kept === null) return null;
  return ALL_STEPS.find((step) => step === kept) ?? "access";
}

export type SignIn = "checking" | "signedOut" | "verified" | "restricted" | "noAnswer";

/** A token kept in Windows is only a claim: this is what the backend said about it. */
export function signInStatus(keptLogin: boolean | undefined, check: LoginCheck | null): SignIn {
  if (keptLogin === undefined) return "checking";
  if (!keptLogin) return "signedOut";
  if (!check) return "checking";
  switch (check.status) {
    case "verified":
      return check.account.allowed ? "verified" : "restricted";
    case "noLogin":
      return "signedOut";
    case "noAnswer":
      return "noAnswer";
  }
}

/**
 * Someone who went through the setup on a computer before, under this account, does not go
 * through it again on a new one. The app has already written that down by the time this is true.
 */
export function setupDoneElsewhere(check: LoginCheck | null): boolean {
  return check?.status === "verified" && check.account.onboardedDesktop === true;
}

/** Steps that wait for something to be done or said, and so need a way past them. */
const WAITING: Step[] = ["source", "role", "uses", "access", "mic", "key", "message", "email", "list"];

/**
 * Without an account nothing can be dictated, so signing in cannot be passed over: it takes a login
 * the backend has confirmed and lets dictate. What only shows something has its own button to go on.
 */
export function isSkippable(step: Step): boolean {
  return WAITING.includes(step);
}

/** Where someone heard of Yozma: a social network is asked about once more. */
export const SOURCE_GROUPS = { social: ["telegram", "instagram", "youtube"] } as const;
/** What someone does: a job or a place to study is asked about once more. */
export const ROLE_GROUPS = { study: ["student", "teacher"], job: ["office", "government", "developer", "media"] } as const;

/** The larger answer a kept one belongs to, or the answer itself when it stands alone. */
export function groupOf(groups: Record<string, readonly string[]>, answer: string | null): string | null {
  if (answer === null) return null;
  return Object.keys(groups).find((group) => groups[group]!.includes(answer)) ?? answer;
}

export type SpeechLanguage = "uz" | "ru";
export const SPEECH_LANGUAGES: SpeechLanguage[] = ["uz", "ru"];

/** The language the speech setting listens for. One model listens at a time. */
export function languageOf(hints: Settings["language_hints"]): SpeechLanguage {
  return hints.startsWith("ru") ? "ru" : "uz";
}

export function hintsFor(language: SpeechLanguage): Settings["language_hints"] {
  return language === "ru" ? "ru-RU,en-US" : "uz-UZ,en-US";
}

/** Above this the meter is not just the room. The same 0..1 level the Bar shows. */
export const HEARD_LEVEL = 0.15;

/** The speech setting to start from in this language of the screens. A chip on the page changes it. */
export function speechFor(locale: Locale): Settings["language_hints"] {
  return locale === "ru" ? "ru-RU,en-US" : "uz-UZ,en-US";
}

/** What came of the latest dictation since `since`: its text, however it was handed over, or why not. */
export function firstTry(sessions: readonly Session[], since: number): { said: Session | null; failure: string | null } {
  const latest = sessions.find((session) => session.startedAtMs >= since);
  if (latest?.text && (latest.state === "done" || latest.state === "copied")) return { said: latest, failure: null };
  return { said: null, failure: latest?.state === "failed" ? (latest.errorCode ?? "FAILED") : null };
}

export type MicProblem = "denied" | "missing" | "busy" | "other";

export function micProblem(failure: string | null): MicProblem | null {
  switch (failure) {
    case null:
      return null;
    case "MIC_DENIED_GLOBAL":
    case "MIC_DENIED_DESKTOP":
      return "denied";
    case "MIC_NOT_FOUND":
      return "missing";
    case "MIC_BUSY":
      return "busy";
    default:
      return "other";
  }
}

export type WritingChoice = { script: "latin" | "cyrillic"; apostrophe: "new" | "official" | "ascii" };

/** The sample sentence next to the script in Settings, the way this choice would really put it. */
export function writingSample({ script, apostrophe }: WritingChoice): string {
  if (script === "cyrillic") return "Ўзбекистон гўзал, ғоя маълум.";
  if (apostrophe === "new") return "Özbekiston gözal, ğoya maʼlum, şahar, çoy.";
  return apostrophe === "official" ? "Oʻzbekiston goʻzal, gʻoya maʼlum." : "O'zbekiston go'zal, g'oya ma'lum.";
}

/** What people usually type, in the plan's own measure, for lack of a measure of their own. */
export const TYPICAL_TYPING_RATE = 40;

/** How many times faster speaking is, to one decimal, and never below 1. */
export function timesFaster(speaking: number, typing: number): number {
  if (typing <= 0) return 1;
  return Math.max(Math.round((speaking / typing) * 10) / 10, 1);
}

/** Spoken Uzbek at dictation pace, from the cost tables, until this person has dictated. */
export const TYPICAL_SPEAKING_RATE = 130;
/** Fewer words than this say nothing about how fast someone speaks. */
const WORDS_TO_MEASURE = 8;

/** Words a minute over all that was said in the setup. Null until it says something. */
export function speakingRate(sessions: readonly Pick<Session, "wordCount" | "durationMs">[]): number | null {
  const words = sessions.reduce((sum, session) => sum + session.wordCount, 0);
  const minutes = sessions.reduce((sum, session) => sum + session.durationMs, 0) / 60_000;
  return words < WORDS_TO_MEASURE || minutes <= 0 ? null : Math.round(words / minutes);
}

/** Hours a working week gone from typing to speaking. Never negative, whoever types fast. */
export function hoursSaved(typingHoursADay: number, speaking: number, typing: number): number {
  if (speaking <= 0) return 0;
  return Math.max(Math.round(typingHoursADay * 5 * (1 - typing / speaking)), 0);
}

/** All the signs people write for oʻ and gʻ are one: nobody should lose the race over a key. */
function sameLetter(typed: string, wanted: string): boolean {
  const unify = (text: string) => text.replace(/['’‘`ʻʼ]/g, "'");
  return unify(typed) === unify(wanted);
}

export function correctLength(typed: string, sample: string): number {
  let length = 0;
  while (length < typed.length && length < sample.length && sameLetter(typed[length]!, sample[length]!)) length += 1;
  return length;
}

/** Whole words typed correctly a minute, counted up to the first mistake. */
export function typingRate(typed: string, sample: string, seconds: number): number {
  if (seconds <= 0) return 0;
  const good = typed.slice(0, correctLength(typed, sample)).trim();
  return Math.round(((good === "" ? 0 : good.split(/\s+/).length) / seconds) * 60);
}

/** Sounds the clean-up takes out. The email step has one said on purpose. */
const HESITATION = /(^|[^\p{L}])(e{2,}|m{2,}|h+m+|э{2,}|м{2,}|х+м+|u+m+|u+h+)(?=$|[^\p{L}])/iu;

export function isClean(text: string): boolean {
  return !HESITATION.test(text);
}

/** The name to greet someone by. */
export function firstName(displayName: string | null | undefined): string | null {
  return displayName?.trim().split(/\s+/)[0] || null;
}
