import { type Referral, type Snippet, referral, snippetSave, snippetsList } from "./api";

/** Said out loud anywhere, this phrase becomes the person's own invite link. */
export const INVITE_TRIGGER = "mening Yozma taklifim";

/** The window opens by itself on the first visit, then at most once in this many days. */
export const INVITE_EVERY_DAYS = 7;

const SHOWN_KEY = "yozma.invite-shown";
const SNIPPET_KEY = "yozma.invite-snippet";
const DAY_MS = 24 * 60 * 60 * 1000;

/** Whether the invite window should open by itself now. Never once the trial week is earned. */
export function inviteDue(info: Referral, lastShownAt: number | null, now: number): boolean {
  if (!info.enabled) return false;
  if (info.mode === "plus_trial" && info.trial.granted) return false;
  return lastShownAt === null || now - lastShownAt >= INVITE_EVERY_DAYS * DAY_MS;
}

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
    // Only a convenience: without storage the window may simply open again next time.
  }
}

export function lastInviteShown(): number | null {
  const value = Number(read(SHOWN_KEY));
  return Number.isFinite(value) && value > 0 ? value : null;
}

export function rememberInviteShown(now: number) {
  write(SHOWN_KEY, String(now));
}

/** Whether a snippet already answers to the invite phrase, whatever the capitals or spacing. */
export function hasInviteSnippet(snippets: Snippet[]): boolean {
  const wanted = INVITE_TRIGGER.toLocaleLowerCase();
  return snippets.some((snippet) => snippet.trigger.trim().replace(/\s+/g, " ").toLocaleLowerCase() === wanted);
}

/**
 * Adds the invite phrase to the snippets once for this code. Someone who deletes it is not given it
 * back: it is added again only if the code itself changes.
 */
export async function ensureInviteSnippet(info: Referral): Promise<boolean> {
  if (!info.enabled || read(SNIPPET_KEY) === info.code) return false;
  const snippets = await snippetsList();
  write(SNIPPET_KEY, info.code);
  if (hasInviteSnippet(snippets)) return false;
  await snippetSave(null, INVITE_TRIGGER, info.link);
  return true;
}

/** The invite details when signed in and switched on, otherwise nothing, quietly. */
export async function loadReferral(): Promise<Referral | null> {
  try {
    const info = await referral();
    return info.enabled ? info : null;
  } catch {
    return null;
  }
}
