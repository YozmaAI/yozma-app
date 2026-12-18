/**
 * The plans, in one place: the Worker enforces these, the Hub and the site show them. No imports
 * here, so that the site and the Hub can read this without bringing in anything else.
 */
export const FREE_WORDS_PER_WEEK = 1000;
/** Words in one paid period, which lasts `PLAN_DAYS`. Custom is set for each account; this is where it starts. */
export const PLAN_WORDS = { plus: 12_000, pro: 30_000, custom: 30_000 } as const;
export const PLAN_PRICE_SOM = { plus: 59_000, pro: 129_000 } as const;
export const PLAN_DAYS = 30;
export const PLAN_MAX_DICTATION_MINUTES = { free: 5, plus: 20, pro: 60, custom: 60 } as const;
/** The version of the Terms and Privacy pages. Each acceptance is recorded against it. */
export const LEGAL_VERSION = "2026-12-16";
/** The version of what the voice donation dialog says. Each yes and no is recorded against it. */
export const VOICE_CONSENT_VERSION = "2026-11-07";
/** Where people write to us, shown on the site and in the Hub. */
export const CONTACT_EMAIL = "salom@yozma.app";

/** Inviting friends. A friend counts once they have really dictated this many words. */
export const REFERRAL_QUALIFY_WORDS = 100;
/** Words each side gets for one friend who counts, kept until used. */
export const REFERRAL_WORDS = 300;
/** At most this many friends a month earn the inviter words, so nobody farms accounts for them. */
export const REFERRAL_MONTHLY_CAP = 10;
/** The later reward: this many friends who count give a Plus trial, once per account. */
export const REFERRAL_TRIAL_FRIENDS = 3;
export const REFERRAL_TRIAL_DAYS = 7;
export const REFERRAL_TRIAL_WORDS = 3_000;
/** How long after signing up someone may still type in a friend's code. */
export const REFERRAL_CODE_DAYS = 7;
