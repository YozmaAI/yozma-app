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
export const LEGAL_VERSION = "2026-12-28";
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
/**
 * The default reward: this many friends who count give the inviter a Pro trial, once per account.
 * The mode keeps its first name, `plus_trial`, in the config and in what was already given: trials
 * given before it became Pro stay the Plus weeks they were.
 */
export const REFERRAL_TRIAL_FRIENDS = 3;
export const REFERRAL_TRIAL_PLAN = "pro";
export const REFERRAL_TRIAL_DAYS = 7;
export const REFERRAL_TRIAL_WORDS = 3_000;
/** The discount on the inviter's next payment for each invited friend who buys a plan. The panel can change it. */
export const REFERRAL_DISCOUNT_PERCENT = 30;
/** How long after signing up someone may still type in a friend's code. */
export const REFERRAL_CODE_DAYS = 7;

/**
 * What each plan may use beyond dictated words: Plus and Pro, variant 2 of the plan split.
 * `null` means no limit, `0` means not on this plan. Periods follow the word limit: the free week,
 * or the paid month. The server lays the panel's `plan_limits` over these, so the apps read the
 * numbers from `GET /v1/me/entitlements` and never keep their own copy.
 */
export const LIMIT_NAMES = [
  "fileSeconds",
  "dictionaryTerms",
  "kotibMeetings",
  "kotibSeconds",
  "meetingQuestions",
  "historyItems",
  "historyBytes",
] as const;
export type LimitName = (typeof LIMIT_NAMES)[number];
export type PlanLimits = Record<LimitName, number | null>;

const MB = 1024 * 1024;

export const PLAN_LIMITS: Record<"free" | "plus" | "pro" | "custom", PlanLimits> = {
  free: { fileSeconds: 0, dictionaryTerms: 50, kotibMeetings: 0, kotibSeconds: 0, meetingQuestions: 0, historyItems: 0, historyBytes: 0 },
  plus: { fileSeconds: 5 * 3600, dictionaryTerms: null, kotibMeetings: 3, kotibSeconds: null, meetingQuestions: 0, historyItems: 10_000, historyBytes: 10 * MB },
  pro: { fileSeconds: 20 * 3600, dictionaryTerms: null, kotibMeetings: null, kotibSeconds: 20 * 3600, meetingQuestions: 200, historyItems: 50_000, historyBytes: 50 * MB },
  custom: { fileSeconds: 20 * 3600, dictionaryTerms: null, kotibMeetings: null, kotibSeconds: 20 * 3600, meetingQuestions: 200, historyItems: 50_000, historyBytes: 50 * MB },
};

export const FEATURE_NAMES = ["realtime", "cloudModel", "files", "librarySync", "historySync", "customStyles", "earlyAccess", "kotib", "meetingQa", "meetingSync", "mcp"] as const;
export type FeatureName = (typeof FEATURE_NAMES)[number];

const PAID_FEATURES: Record<FeatureName, boolean> = {
  realtime: true,
  cloudModel: true,
  files: true,
  librarySync: true,
  historySync: true,
  customStyles: true,
  earlyAccess: true,
  kotib: true,
  meetingQa: false,
  meetingSync: false,
  mcp: false,
};

export const PLAN_FEATURES: Record<"free" | "plus" | "pro" | "custom", Record<FeatureName, boolean>> = {
  free: { ...PAID_FEATURES, realtime: false, cloudModel: false, files: false, historySync: false, customStyles: false, earlyAccess: false, kotib: false },
  plus: PAID_FEATURES,
  pro: { ...PAID_FEATURES, meetingQa: true, meetingSync: true, mcp: true },
  custom: { ...PAID_FEATURES, meetingQa: true, meetingSync: true, mcp: true },
};

/** Values the owner has not decided yet. Shown as such in the panel and in the entitlements answer. */
export const UNDECIDED_LIMITS: readonly (LimitName | FeatureName)[] = ["kotibMeetings", "kotibSeconds", "historyItems", "historyBytes", "librarySync"];

/** One file or voice-message part, in seconds. The app splits longer audio, at a pause if it can. */
export const FILE_PART_MAX_SECONDS = 300;
/** One sealed history item, and one push of them. */
export const HISTORY_BLOB_MAX_BYTES = 128 * 1024;
export const HISTORY_PUSH_MAX_ITEMS = 200;
export const HISTORY_PAGE_ITEMS = 500;
/** The same for a meeting, which is far bigger: three hours of talk are about 100 KB sealed. Not on the panel's list of limits. */
export const MEETING_BLOB_MAX_BYTES = 1024 * 1024;
export const MEETING_PUSH_MAX_ITEMS = 50;
export const MEETING_PAGE_ITEMS = 10;
export const MEETING_SYNC_LIMITS = { items: 2_000, bytes: 100 * MB } as const;
