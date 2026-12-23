import type { LoginCheck, Settings } from "./api";
import type { MessageKey } from "./i18n";

/** The first-run steps, as data, so the order and the skipping can be tested without a window. */
export type Step = "signIn" | "about" | "languages" | "voice" | "mic" | "key" | "practice" | "handsFree" | "result" | "savings";

/** The script (Latin or Cyrillic) is no longer asked here: it stays in Settings, with its usual default. */
const ALL_STEPS: Step[] = ["signIn", "about", "languages", "voice", "mic", "key", "practice", "handsFree", "result", "savings"];

/**
 * A build without a backend has nothing to sign in to. The voice donation question is asked only
 * while the server collects voices and the person does not already give theirs: asking otherwise
 * would promise something that cannot happen.
 */
export function stepsFor(backendAvailable: boolean, askVoice = false): Step[] {
  return ALL_STEPS.filter((step) => (step !== "signIn" || backendAvailable) && (step !== "voice" || (backendAvailable && askVoice)));
}

/** The strip along the top names a stage, not each step. */
export const STAGES: { label: MessageKey; steps: Step[] }[] = [
  { label: "setup.stageSignIn", steps: ["signIn", "about"] },
  { label: "setup.stageSetUp", steps: ["languages", "voice", "mic", "key"] },
  { label: "setup.stageLearn", steps: ["practice", "handsFree"] },
  { label: "setup.stageReady", steps: ["result", "savings"] },
];

const KEPT_STEP = "yozma-setup-step";
/** For when Yozma opens anew in the middle of the setup: it goes on from there, once. */
export function keepStep(step: Step) {
  localStorage.setItem(KEPT_STEP, step);
}
export function takeKeptStep(): Step | null {
  const kept = localStorage.getItem(KEPT_STEP);
  localStorage.removeItem(KEPT_STEP);
  return ALL_STEPS.find((step) => step === kept) ?? null;
}

export type StageState = "past" | "now" | "later";

export function stageState(stage: (typeof STAGES)[number], step: Step, steps: Step[]): StageState {
  if (stage.steps.includes(step)) return "now";
  return Math.max(...stage.steps.map((name) => steps.indexOf(name))) < steps.indexOf(step) ? "past" : "later";
}

/** How far along the line under the strip has moved. */
export function progressOf(step: Step, steps: Step[]): number {
  return Math.round(((steps.indexOf(step) + 1) / (steps.length + 1)) * 100);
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

export interface StepFacts {
  signIn: SignIn;
}

/**
 * Without an account nothing can be dictated, so this one step cannot be passed over. That takes
 * a login the backend has confirmed and lets dictate: anything less ends in a dead end later on.
 */
export function canLeave(step: Step, facts: StepFacts): boolean {
  return step !== "signIn" || facts.signIn === "verified";
}

/** Whether a step can be skipped by choice: nothing later depends on these having been done. */
export function isSkippable(step: Step): boolean {
  return step === "mic" || step === "practice" || step === "handsFree";
}

/** `Continue` on these means it worked. Going on without that is what `Skip` is for, where allowed. */
export function needsProof(step: Step): boolean {
  return step === "mic" || step === "key" || step === "practice" || step === "handsFree";
}

/** The languages Yozma hears on the computer, one model each. English words come with either. */
export type SpeechLanguage = "uz" | "ru";

export const SPEECH_LANGUAGES: readonly SpeechLanguage[] = ["uz", "ru"];

/**
 * Each language's on-device model (tinyasr), in megabytes as it sits on the disk, rounded. Both
 * are built into the app today, so this is what each takes, not what it would download.
 */
export const SPEECH_MODEL_MB: Record<SpeechLanguage, number> = { uz: 39, ru: 39 };

/** What the speech setting says now, as the languages chosen. */
export function languagesOf(hints: Settings["language_hints"]): SpeechLanguage[] {
  return hints.startsWith("ru") ? ["ru"] : ["uz"];
}

/**
 * The speech setting for the languages chosen: Uzbek first whenever it is among them, since only
 * one model listens at a time. Null when none is chosen, which cannot be saved.
 */
export function hintsFor(chosen: readonly SpeechLanguage[]): Settings["language_hints"] | null {
  if (chosen.includes("uz")) return "uz-UZ,en-US";
  if (chosen.includes("ru")) return "ru-RU,en-US";
  return null;
}

/** One more language ticked, or one taken off; the order stays Uzbek, then Russian. */
export function toggleLanguage(chosen: readonly SpeechLanguage[], language: SpeechLanguage): SpeechLanguage[] {
  const next = chosen.includes(language) ? chosen.filter((one) => one !== language) : [...chosen, language];
  return SPEECH_LANGUAGES.filter((one) => next.includes(one));
}

/** Above this the meter is not just the room. The same 0..1 level the Bar shows. */
export const HEARD_LEVEL = 0.15;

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
/** Spoken Uzbek at dictation pace, from the cost tables, until this person has dictated. */
export const TYPICAL_SPEAKING_RATE = 130;

/** How many times faster speaking is, to one decimal, and never below 1. */
export function timesFaster(speaking: number, typing: number): number {
  if (typing <= 0) return 1;
  return Math.max(Math.round((speaking / typing) * 10) / 10, 1);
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

/** Whole words typed correctly a minute, counted from where the first mistake starts. */
export function typingRate(typed: string, sample: string, seconds: number): number {
  if (seconds <= 0) return 0;
  const good = typed.slice(0, correctLength(typed, sample));
  const words = good.trim() === "" ? 0 : good.trim().split(/\s+/).length;
  return Math.round((words / seconds) * 60);
}
