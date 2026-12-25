import type { LoginCheck, Session, Settings, SystemAccess } from "./api";
import type { Locale } from "./i18n";

/** The first-run steps, as data, so the order and the skipping can be tested without a window. */
export type Step = "signIn" | "try" | "typing";

const ALL_STEPS: Step[] = ["signIn", "try", "typing"];

/**
 * A build without a backend has nothing to sign in to. How the text gets into other apps is a
 * question only on a Mac, and only until macOS lets Yozma type into all of them.
 */
export function stepsFor(backendAvailable: boolean, { mac, typing }: { mac: boolean; typing: SystemAccess["typing"] | null }): Step[] {
  return ALL_STEPS.filter((step) => (step !== "signIn" || backendAvailable) && (step !== "typing" || (mac && typing !== "all")));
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

/** An older version had more steps. Whoever stopped at one of those was past signing in. */
export function stepFromKept(kept: string | null): Step | null {
  if (kept === null) return null;
  return ALL_STEPS.find((step) => step === kept) ?? "try";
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

/**
 * Without an account nothing can be dictated, so this one step cannot be passed over: it takes a
 * login the backend has confirmed and lets dictate. The other steps can always be put off.
 */
export function isSkippable(step: Step): boolean {
  return step !== "signIn";
}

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
