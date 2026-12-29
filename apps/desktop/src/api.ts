import { invoke } from "@tauri-apps/api/core";
import type { Locale } from "./i18n";
import { parseWords } from "./words";

export interface Session {
  id: string;
  state: string;
  startedAtMs: number;
  wordCount: number;
  appCategory: string;
  errorCode: string | null;
  releaseToTextMs: number | null;
  durationMs: number;
  text: string | null;
  /** The audio is kept, so it can be played, saved or transcribed again. */
  hasAudio: boolean;
  /** The text before cleanup or a style, when it differs. */
  original: string | null;
  /** Said without holding the key down. */
  handsFree: boolean;
}

export interface Latency {
  count: number;
  p50Ms: number;
  p95Ms: number;
}

export interface Settings {
  language_hints: "uz-UZ,en-US" | "ru-RU,en-US";
  script: "latin" | "cyrillic";
  apostrophe: "new" | "official" | "ascii";
  locale: Locale;
  retention: "never" | "day" | "month" | "forever";
  bar_position: "bottom" | "top";
  sounds: "on" | "off";
  save_audio: "on" | "off";
  /** Donating voices. Only `setVoiceDonation` changes it, after the backend has the answer. */
  voice_donation: "on" | "off";
  /** Learning a word when someone fixes it in the field right after a dictation. */
  dictionary_learning: "on" | "off";
  /** How often each part of Yozma is used is sent, as numbers only. */
  usage_counts: "on" | "off";
  theme: "system" | "light" | "dark";
  /** Offering to write a call down when one begins. */
  kotib_detect: "on" | "off";
  /** Every meeting is summed up as soon as it ends. */
  kotib_summary: "on" | "off";
  /** How long summaries are, and what is wanted of them in one's own words. With Pro. */
  kotib_length: SummaryLength;
  kotib_wishes: string;
  /** Whether the person's AI assistants may read the summaries of their meetings. */
  kotib_mcp: "on" | "off";
  /** Whether a meeting without a name gets one as it ends. */
  kotib_title: "on" | "off";
  /** A card a minute before a meeting in a connected calendar begins. */
  kotib_remind: "on" | "off";
  /** Empty means whatever Windows has as its default. */
  mic_device: string;
  /** `vk:<code>`, `mouse:x1` or `mouse:x2`. */
  hotkey: string;
  /** Another key talks to the coding assistant that is open. On Windows, where speech is heard on the computer. */
  assistant_voice: "on" | "off";
  assistant_key: string;
  launch_at_login: "on" | "off";
  /** The keys after P and L write ö ğ ş ç in every app. */
  new_alphabet_keyboard: "on" | "off";
  style_personal: string;
  style_work: string;
  style_email: string;
  style_other: string;
  /** What the person wrote for their own style. */
  style_own: string;
  cleanup: "none" | "light" | "medium";
  transforms_enabled: "on" | "off";
  /** Which transform runs on every dictation. Empty means none. */
  transform_auto: string;
  onboarded: boolean;
  /** Words shown while speaking, where the plan has them (Plus and up). */
  live_text: "on" | "off";
  /** Which model hears first, where the plan has the cloud model. */
  speech_engine: "device" | "cloud";
  /** This build hears on the computer, so the two settings above mean something. */
  on_device: boolean;
}

export type SettingKey = Exclude<keyof Settings, "onboarded" | "voice_donation" | "on_device">;

export interface AuthState {
  available: boolean;
  signedIn: boolean;
  loginProblem: "cancelled" | "failed" | null;
}

export interface Account {
  /** News on Telegram: "none" when there is no bot to offer. */
  telegram: "none" | "off" | "paused" | "on";
  displayName: string | null;
  email: string | null;
  plan: string;
  /** When a plan given by a promo code ends, if it does. */
  planUntil: number | null;
  usedWords: number;
  limitWords: number | null;
  /** A free week, or a paid month. */
  period: "week" | "plan";
  /** When this week's or month's words start over, in milliseconds since the epoch. */
  resetsAt: number;
  /** Legacy Payme/Click checkout. RunPay takes precedence when both are on. */
  paymentsEnabled: boolean;
  runpayEnabled?: boolean;
  /** The plan RunPay asks to pay for each month, until the person cancels. Null when nothing renews. */
  renewingPlan?: string | null;
  /** Referral discounts waiting for the next payment, and their percent. */
  referralDiscountAvailable?: number;
  referralDiscountPercent?: number;
  freeTier: boolean;
  allowed: boolean;
  /** Whether the backend takes donated voices at all right now. */
  voiceDonationEnabled: boolean;
  /** A short note from the owner, already in the person's language. */
  announcement: { kind: "info" | "maintenance"; text: string } | null;
  /** This copy is older than the owner allows. */
  updateRequired: boolean;
  /** The place in line while Yozma is not yet open to this account. */
  waitlistPosition: number | null;
  /** This account went through the setup on a computer before, this one or another. */
  onboardedDesktop?: boolean;
  /** How many words of their own the plan keeps in the dictionary. Missing or `null` is no limit. */
  dictionaryWords?: number | null;
  /** Files and voice messages to text, Plus and Pro. Missing or null when the backend did not say. */
  files?: boolean | null;
  /** Seconds of files left this month. Null is no limit, or not known. */
  fileSecondsLeft?: number | null;
}

/** The backend's word on the login kept in Windows, which on its own proves nothing. */
export type LoginCheck = { status: "verified"; account: Account } | { status: "noLogin" } | { status: "noAnswer" };

export interface MicLevel {
  level: number;
  failure: string | null;
  /** Whether a dictation is being said right now, and how: with the key held down, or without. */
  listening: "no" | "held" | "handsFree";
}

/** The dictation key while it is only being tried: nothing is recorded. */
export interface KeyState {
  held: boolean;
  presses: number;
}

export interface MicDevice {
  id: string;
  name: string;
}

export interface Stats {
  words: number;
  speakingMs: number;
  /** Local days with a dictation, newest first. */
  days: number[];
  /** How many words open the voice profile. */
  voiceProfileWords: number;
}

export interface Insights {
  words: number;
  speakingMs: number;
  fixes: number;
  /** Of `fixes`, the ones the dictionary made. */
  dictionaryFixes: number;
  /** Words said in each local hour of the day, midnight first. */
  hours: number[];
  /** How many words open the voice profile. */
  voiceProfileWords: number;
  savedHours: number;
  /** Local days with a dictation. */
  days: { day: number; words: number }[];
  apps: { category: string; words: number }[];
}

export interface Counted {
  text: string;
  count: number;
}

/** Read from the history kept on this computer; nothing of it is kept or sent. */
export interface VoiceProfile {
  /** Kept dictations it was read from. Zero when no history is kept. */
  dictations: number;
  words: number;
  sentences: number;
  topWord: Counted | null;
  catchphrase: Counted | null;
  mostFixed: Counted | null;
}

export interface DictionaryWord {
  term: string;
  soundsLike: string[];
  /** `learned` is a word Yozma picked up from someone correcting a dictation. */
  source: "user" | "seed" | "learned";
}

/** A word Yozma learned from a fix, or one it was sure of with no room left on the plan. */
export interface LearnedWord {
  term: string;
  /** What was heard instead; empty when only the spelling was learned. */
  heard: string;
  /** False when a word already there only learned another way it gets misheard. */
  newWord: boolean;
}

export interface Snippet {
  id: number;
  trigger: string;
  body: string;
}

export interface Transform {
  key: string;
  name: string;
  custom: boolean;
  /** The digit in Win+Alt+digit. */
  digit: number | null;
  prompt: string;
}

export type NoteRepeat = "daily" | "weekly";

export interface Note {
  id: number;
  body: string;
  createdAt: number;
  updatedAt: number;
  /** When to remind, in milliseconds since 1970; null for no reminder. */
  remindAt: number | null;
  /** Only with a reminder. */
  repeat: NoteRepeat | null;
  done: boolean;
  /** Kept on top of the list. */
  pinned: boolean;
}

export interface NoteMeta {
  remindAt: number | null;
  repeat: NoteRepeat | null;
  done: boolean;
  pinned: boolean;
}

/** A moment on this computer's clock; months from 1. */
export interface LocalTime {
  year: number;
  month: number;
  day: number;
  hour: number;
  minute: number;
}

/** A time the core heard said in a note. */
export interface SpokenTime {
  at: LocalTime;
  repeat: NoteRepeat | null;
}

/** This account's invite code and link, and what inviting has earned so far. */
export interface Referral {
  enabled: boolean;
  /** `discount` (the default): a friend who buys gives the inviter a discount on their next payment. `words` gives both friends words; `plus_trial` gives the inviter a Pro week after a few friends. */
  mode: "discount" | "words" | "plus_trial";
  code: string;
  link: string;
  invited: number;
  qualified: number;
  rewardWords: number;
  bonusWords: number;
  trial: { friends: number; days: number; words: number; granted: boolean };
  /** Friends who bought a plan, the percent each gives, and the discounts not used yet. Older servers omit it. */
  discount?: { percent: number; bought: number; available: number } | null;
  /** A friend's code can still be typed in: in the first days, and only once. */
  canEnterCode: boolean;
  invitedBy: boolean;
}

export type Provider = "google" | "telegram";

export const recentSessions = () => invoke<Session[]>("recent_sessions");
export const latency = () => invoke<Latency>("latency");
export const stats = (utcOffsetMinutes: number) => invoke<Stats>("stats", { utcOffsetMinutes });
export const micDevices = () => invoke<MicDevice[]>("mic_devices");
export const insights = (utcOffsetMinutes: number) => invoke<Insights>("insights", { utcOffsetMinutes });
export const voiceProfile = () => invoke<VoiceProfile>("voice_profile");
/** The share of people at least as fast, in percent; null while too few can be compared. */
export const paceRank = () => invoke<number | null>("pace_rank");
export const dictionaryList = () => invoke<DictionaryWord[]>("dictionary_list");
export const dictionaryAdd = (term: string, soundsLike: string[]) => invoke<void>("dictionary_add", { term, soundsLike });
export const dictionaryDelete = (term: string) => invoke<void>("dictionary_delete", { term });
/** Undo on the "Yozma learned" note: the word, or only the mishearing it learned, goes for good. */
export const dictionaryUnlearn = (term: string, heard: string) => invoke<boolean>("dictionary_unlearn", { term, heard });
/** Words Yozma was sure of while the plan's dictionary was full, newest first. */
export const dictionaryWaiting = () => invoke<LearnedWord[]>("dictionary_waiting");
export const dictionaryAcceptWaiting = (term: string, heard: string) => invoke<boolean>("dictionary_accept_waiting", { term, heard });
export const dictionaryDismissWaiting = (term: string, heard: string) => invoke<void>("dictionary_dismiss_waiting", { term, heard });
/** True once after the bar's "plans" button was pressed. */
export const takePlansRequest = () => invoke<boolean>("take_plans_request");
export const dictionaryImport = (text: string) => invoke<number>("dictionary_import", { words: parseWords(text) });
export const snippetsList = () => invoke<Snippet[]>("snippets_list");
export const snippetSave = (id: number | null, trigger: string, body: string) => invoke<void>("snippet_save", { id, trigger, body });
export const snippetDelete = (id: number) => invoke<void>("snippet_delete", { id });
export const notesList = () => invoke<Note[]>("notes_list");
export const noteSave = (id: number | null, body: string) => invoke<number>("note_save", { id, body });
export const noteDelete = (id: number) => invoke<void>("note_delete", { id });
/** A note's reminder, done tick and pin, all at once. */
export const noteSetMeta = (id: number, meta: NoteMeta) => invoke<void>("note_set_meta", { id, ...meta });
/** A time said in the note's words, read against `now` on this computer's clock; null when there is none. */
export const noteSpokenTime = (text: string, now: LocalTime) => invoke<SpokenTime | null>("note_spoken_time", { text, now });
/** The note whose reminder showed a moment ago, once. */
export const takeRemindedNote = () => invoke<number | null>("take_reminded_note");
/** Telegram contact for Custom and when online checkout is unavailable. */
export const openSalesChat = () => invoke<void>("open_sales_chat");
/** Opens ChatGPT, a new Google Doc or a Gmail draft for the first try; the app holds the addresses. */
export const openTryPlace = (place: "ai" | "document" | "email" | "message" | "note" | "post") => invoke<void>("open_try_place", { place });
export const transformsList = () => invoke<Transform[]>("transforms_list");
export const transformSave = (key: string | null, name: string, digit: number | null, prompt: string) => invoke<void>("transform_save", { key, name, digit, prompt });
export const transformDelete = (key: string) => invoke<void>("transform_delete", { key });
export const transformsReset = () => invoke<void>("transforms_reset");
/** The version waiting to be installed, if any. */
export const updateReady = () => invoke<string | null>("update_ready");
export const updateInstall = () => invoke<void>("update_install");
export const updateCheck = () => invoke<string | null>("update_check");
export interface HelpMessage {
  id: string;
  from: "person" | "owner";
  text: string;
  picture: boolean;
  at: number;
}
export interface HelpPicture {
  kind: string;
  base64: string;
}
export type HelpProblem = "offline" | "too_many" | "too_large" | "signed_out" | "failed";
/** Told when the number of unseen answers changed. */
export const HELP_CHANGED = "support-changed";
export const helpState = () => invoke<{ open: boolean; unread: number }>("help_state");
export const helpDetails = () => invoke<string>("help_details");
export const helpMessages = () => invoke<HelpMessage[]>("help_messages");
export const helpSeen = () => invoke<void>("help_seen");
export const helpWrite = (text: string, details: boolean, picture: HelpPicture | null) => invoke<void>("help_write", { text, details, picture });
/** A `data:` address. */
export const helpPicture = (id: string) => invoke<string>("help_picture", { id });
/** Only a place in our own script: never the message, which can quote what was said. */
export const pageFailed = (place: string) => invoke<void>("page_failed", { place });
/** Told to a Hub that has the focus already when a page is asked for. */
export const PAGE_ASKED = "page-asked";

/** How much of an update under way has come, in percent. `UPDATE_PROGRESS` tells each new number. */
export const updateProgress = () => invoke<number | null>("update_progress");
export const UPDATE_PROGRESS = "update-progress";
export const settings = () => invoke<Settings>("settings");
export const setSetting = (key: SettingKey, value: string) => invoke<void>("set_setting", { key, value });
export const finishSetup = () => invoke<void>("set_setting", { key: "onboarded", value: "1" });
/** WAV bytes of a kept dictation. */
export const sessionAudio = (id: string) => invoke<ArrayBuffer>("session_audio", { id });
/** Saves the audio into Downloads and says where. */
export const exportSessionAudio = (id: string, name: string) => invoke<string>("export_session_audio", { id, name });
/** Saves text as a .txt in Downloads and returns the full path. */
export const saveTextFile = (text: string, name: string) => invoke<string>("save_text_file", { text, name });
export const deleteSession = (id: string) => invoke<void>("delete_session", { id });
/** The text from before cleanup becomes the one kept; `null` when there is none. */
export const restoreOriginal = (id: string) => invoke<string | null>("restore_original", { id });
/** Transcribes a kept dictation again; the words are not counted a second time. */
export const retrySession = (id: string) => invoke<string>("retry_session", { id });
export const sendFeedback = (transcript: string, expected: string) => invoke<void>("send_feedback", { transcript, expected });
export const copyText = (text: string) => invoke<void>("copy_text", { text });
export const clearHistory = () => invoke<void>("clear_history");
export const authState = () => invoke<AuthState>("auth_state");
export const signIn = (provider: Provider) => invoke<void>("sign_in", { provider });
export const account = () => invoke<Account>("account");
/** A no also deletes every voice already given. */
export const setVoiceDonation = (granted: boolean, version: string) => invoke<void>("voice_donation_set", { granted, version });
export const deleteVoices = () => invoke<number>("voice_delete");
/** Rejects with `invalid` when the code cannot be used, and with anything else when it could not be checked. */
export const redeemPromo = (code: string) => invoke<Account>("redeem_promo", { code });
export const referral = () => invoke<Referral>("referral");
/** Rejects with `invalid` when the code cannot be used, and with anything else when it could not be checked. */
export const enterReferral = (code: string) => invoke<Referral>("enter_referral", { code });
export const openLegalPage = (page: "terms" | "privacy" | "download") => invoke<void>("open_legal_page", { page });
export const recordConsent = (version: string) => invoke<void>("record_consent", { version });
export const recordSurvey = (source: string | null, uses: string[], role: string | null) => invoke<void>("record_survey", { source, uses, role });
export type PaymentProvider = "runpay" | "payme" | "click";
export const payForPlan = (plan: "plus" | "pro", provider: PaymentProvider) => invoke<void>("pay_for_plan", { plan, provider });
export const cancelSubscription = () => invoke<void>("cancel_subscription");
/** Opens Yozma's bot in the browser, on this account's own link: Start there connects it. */
export const telegramOpen = () => invoke<void>("telegram_open");
export const telegramSwitch = (on: boolean) => invoke<void>("telegram_switch", { on });
export const telegramUnlink = () => invoke<void>("telegram_unlink");
export const checkLogin = () => invoke<LoginCheck>("check_login");
export const signOut = () => invoke<void>("sign_out");
/** With `meetings`, what Kotib keeps on this computer goes too. Fails with "meetings" when only that did not. */
export const deleteAccount = (meetings: boolean) => invoke<void>("delete_account", { meetings });
export const micTestStart = () => invoke<void>("mic_test_start");
export const micTestStop = () => invoke<void>("mic_test_stop");
export const micLevel = () => invoke<MicLevel>("mic_level");
export const openMicSettings = () => invoke<void>("open_mic_settings");
export const keyTestStart = () => invoke<void>("key_test_start");
export const keyTestStop = () => invoke<void>("key_test_stop");
export const keyState = () => invoke<KeyState>("key_state");
export const shortcutCaptureStart = () => invoke<void>("shortcut_capture_start");
export const shortcutCaptureStop = () => invoke<void>("shortcut_capture_stop");
/** The key pressed since capturing began, as the keyboard hook numbers it. */
export const shortcutCaptureTake = () => invoke<number | null>("shortcut_capture_take");
/** What a Mac allows Yozma. Elsewhere there is nothing to allow, and nobody asks. */
export interface SystemAccess {
  /** Typing the text into other apps: into all, only into `chosen` ones, or none. Unless it is all, the text is copied. */
  typing: "all" | "chosen" | "no";
  /** macOS 27.3 and newer give it through a list of apps and the Mac's password, not one switch. */
  picker: boolean;
  mic: "not_asked" | "blocked" | "given";
  /** Run from the disk image or from Downloads, where a Mac forgets what it allowed. */
  misplaced: boolean;
}
export const systemAccess = () => invoke<SystemAccess>("system_access");
/** Opens the Mac's list, and where macOS still does so puts Yozma on it. */
export const askForTyping = () => invoke<void>("ask_for_typing");
/** The steps in a small window that stays over the system's settings, which would cover Yozma's own. */
export const guideShow = () => invoke<void>("guide_show");
export const guideHide = () => invoke<void>("guide_hide");
/** Yozma's window comes to the front again, once the settings have done their part. */
export const hubToFront = () => invoke<void>("hub_to_front");
/** Yozma quits and opens anew: a Mac may tell a running app of a permission late. */
export const openAgain = () => invoke<void>("open_again");
/** While the setup waits for the first sentence, its page shows the text by itself. */
export const firstTryWaits = (on: boolean) => invoke<void>("first_try", { on });
/** On a Mac: whether macOS leaves Fn alone. Elsewhere always true. */
export const fnKeyFree = () => invoke<boolean>("fn_key_free");
export const openKeyboardSettings = () => invoke<void>("open_keyboard_settings");

/** What the backend said about a file: its text and the plan's seconds left after it. */
export interface FileDone {
  text: string;
  seconds: number;
  secondsLeft: number | null;
  /** Its place in the Files page's history, or null when nothing is kept. Older apps leave it out. */
  historyId?: number | null;
}

/** A file turned into text earlier, kept on this computer for as long as the history is. */
export interface FileHistoryItem {
  id: number;
  /** The file's own name. Empty when it had none. */
  name: string;
  seconds: number;
  createdAt: number;
  text: string;
}

export type FileFailCode =
  | "plan"
  | "quota"
  | "too_long"
  | "unsupported"
  | "broken"
  | "empty"
  | "cancelled"
  | "offline"
  | "signed_out"
  | "busy"
  | "failed";

/** `text` is what came back before a stop. `seconds` and `left` come with too_long. */
export interface FileFail {
  code: FileFailCode;
  text: string;
  seconds: number;
  left: number;
}

export interface FileProgress {
  stage: "reading" | "sending";
  part: number;
  parts: number;
  seconds: number;
}

export const FILE_PROGRESS = "file-progress";
/** What the computer can read. Telegram's voice messages are .ogg (opus). */
export const FILE_EXTENSIONS = ["mp3", "m4a", "aac", "mp4", "ogg", "oga", "opus", "webm", "flac", "wav", "aiff", "caf"] as const;

export const fileTranscribePath = (path: string) => invoke<FileDone>("file_transcribe_path", { path });
/** `name` goes percent-encoded: a header carries ASCII only, and names are often Uzbek or Russian. */
export const fileTranscribeBytes = (bytes: Uint8Array, extension: string, name = "") =>
  invoke<FileDone>("file_transcribe_bytes", bytes, { headers: { "x-file-extension": extension, "x-file-name": encodeURIComponent(name) } });
export const fileCancel = () => invoke<void>("file_cancel");
/** Newest first. */
export const fileHistory = () => invoke<FileHistoryItem[]>("file_history");
export const deleteFileHistoryItem = (id: number) => invoke<void>("delete_file_history_item", { id });
export const clearFileHistory = () => invoke<void>("clear_file_history");

/** Kotib's meetings. `you` is the microphone, `them` what the computer plays. */
export interface MeetingTurn {
  side: "you" | "them";
  startMs: number;
  text: string;
  /** Which of the others it was, from 1, when they could be told apart by voice. */
  person?: number | null;
}

/** One of the others, as the person named them. */
export interface MeetingPerson {
  person: number;
  name: string;
}

export interface MeetingRow {
  id: number;
  title: string;
  startedAt: number;
  /** Null while it is being recorded. */
  endedAt: number | null;
  preview: string;
}

/** A run of an excerpt: a found word, or what stands between them. */
export interface ExcerptPart {
  text: string;
  found: boolean;
}

export interface MeetingFound {
  id: number;
  title: ExcerptPart[];
  startedAt: number;
  endedAt: number | null;
  /** The tab the words are on; null when only the title has them. */
  foundIn: "notes" | "summary" | "text" | "ask" | null;
  excerpt: ExcerptPart[];
  /** When it was said, for what was said. */
  startMs: number | null;
}

/** Something said, and when in the meeting. */
export interface SummaryPoint {
  text: string;
  startMs: number;
}

/** Kinds of meeting: each has its own headings in a summary. */
export const MEETING_TEMPLATES = ["general", "oneOnOne", "standUp", "sales", "interview", "lecture"] as const;
export type MeetingTemplate = (typeof MEETING_TEMPLATES)[number];
/** What can be written from a meeting with one press. */
export const MEETING_COMMANDS = ["followUp", "teamUpdate", "todos", "brief", "outline"] as const;
export type MeetingCommand = (typeof MEETING_COMMANDS)[number];

export type SummaryLength = "short" | "normal" | "detailed";

export interface MeetingSummary {
  title: string;
  tldr: string;
  topics: { title: string; points: SummaryPoint[] }[];
  decisions: SummaryPoint[];
  nextSteps: { action: string; owner: string | null; due: string | null; startMs: number }[];
  openQuestions: SummaryPoint[];
  template?: MeetingTemplate;
  /** Only how it ended: the whole one is being written, or did not come. */
  draft?: boolean;
  /** What it is written in; not known of older ones. */
  language?: Locale;
  /** The same in other languages. */
  translations?: Partial<Record<Locale, MeetingSummary>>;
}

/** Without a question and a command it was asked what was missed. */
export interface MeetingAnswer {
  question: string;
  command?: MeetingCommand | null;
  answer: string;
  /** When what it rests on was said. */
  moments: number[];
}

export interface Meeting {
  id: number;
  title: string;
  notes: string;
  startedAt: number;
  endedAt: number | null;
  turns: MeetingTurn[];
  /** Only those who were given a name. */
  people: MeetingPerson[];
  /** Names of those invited, from the calendar. */
  guests: string[];
  summary: MeetingSummary | null;
  /** Oldest first. */
  answers: MeetingAnswer[];
}

export interface MeetingState {
  /** False in builds without Kotib: the page is not shown. */
  available: boolean;
  recording: number | null;
  /** Stopped, its last sentences still being worked out. */
  finishing: number | null;
  micProblem: string | null;
  onlyMic: boolean;
  /** A summary is being written for these. */
  summarizing: number[];
  /** And a name for these. */
  naming: number[];
}

export interface MeetingSaid {
  id: number;
  turn: MeetingTurn;
}

export const MEETING_SAID = "meeting-said";
export const MEETINGS_CHANGED = "meetings-changed";

export const meetingState = () => invoke<MeetingState>("meeting_state");
/** Fails with "unavailable", "busy", "no_sound" or "storage". */
export const meetingStart = () => invoke<number>("meeting_start");
export const meetingStop = () => invoke<void>("meeting_stop");
export const meetings = () => invoke<MeetingRow[]>("meetings");
/** The meetings with all these words in them, however they are spelled. */
export const meetingsFind = (typed: string) => invoke<MeetingFound[]>("meetings_find", { typed });
export const meeting = (id: number) => invoke<Meeting | null>("meeting", { id });
export const meetingSetTitle = (id: number, title: string) => invoke<void>("meeting_set_title", { id, title });
export const meetingSetNotes = (id: number, notes: string) => invoke<void>("meeting_set_notes", { id, notes });
/** An empty name takes the name away. */
export const meetingPersonName = (id: number, person: number, name: string) => invoke<void>("meeting_person_name", { id, person, name });
/** Two numbers were one person: all that `from` said becomes `into`'s, who keeps their own name. */
export const meetingPeopleMerge = (id: number, from: number, into: number) => invoke<void>("meeting_people_merge", { id, from, into });
/** What the small card in the corner of the screen says. */
export interface CallCard {
  /** `soon` comes a minute before a meeting in the calendar; `started` and `failed` answer the keys. */
  kind: "began" | "over" | "soon" | "started" | "failed";
  /** The app the call is in. */
  app: string | null;
  /** The meeting's name in the calendar. */
  title: string | null;
  /** The calendar has a link to the meeting. */
  canJoin: boolean;
  /** Why a meeting did not begin, as `meetingStart` fails. */
  problem: string | null;
}
export const callCard = () => invoke<CallCard | null>("call_card");
/** Fails as `meetingStart` does. For what is `soon`, opens its link. */
export const callCardAccept = () => invoke<void>("call_card_accept");
export const callCardClose = () => invoke<void>("call_card_close");
/** The meeting the card asked to open, once. */
export const takeOpenedMeeting = () => invoke<number | null>("take_opened_meeting");

/** A plan given to this person, waiting to be opened in its own window. `kotib`: it is also the news of Kotib. */
export interface GiftCard {
  name: string | null;
  plan: string;
  days: number;
  words: number;
  kotib: boolean;
}
export const giftCard = () => invoke<GiftCard | null>("gift_card");
/** The plan begins. Answers until when. */
export const giftOpen = () => invoke<number | null>("gift_open");
/** Closes the window, and with `kotib` opens the Hub on Kotib's page. */
export const giftClose = (kotib: boolean) => invoke<void>("gift_close", { kotib });
/** Into Downloads; answers where it went. */
export const giftSave = (png: Uint8Array) => invoke<string>("gift_save", png);
/** Once, the page the gift or the news asked the Hub for, by a name `placeOf` may know. */
export const takePageRequest = () => invoke<string | null>("take_page_request");

/** News or a question from Yozma, as the backend wrote it in the person's language. */
export interface NewsCard {
  id: string;
  kind: "news" | "question";
  look: "green" | "paper" | "clay";
  over: string | null;
  /** `*These words*` in italics. */
  title: string;
  body: string;
  picture: boolean;
  buttons: { id: string; label: string; action: "close" | "page" | "link" | "telegram"; target: string | null }[];
  options: { id: string; label: string }[];
  /** The question can be answered in one's own words too. */
  write: boolean;
}
export const newsCard = () => invoke<NewsCard | null>("news_card");
/** A `data:` address. Fails when there is no picture. */
export const newsPicture = () => invoke<string>("news_picture");
export const newsShown = () => invoke<void>("news_shown");
/** The window stays, for a word of thanks. */
export const newsAnswer = (choice: string | null, text: string | null) => invoke<void>("news_answer", { choice, text });
/** Closes the window; what the pressed button leads to opens. */
export const newsClose = (button: string | null) => invoke<void>("news_close", { button });

/** One more in the numbers of use: `page.*`, `setup.*` or `feature.invite`. Never worth a word if it fails. */
export const used = (name: string) => void invoke<void>("used", { name }).catch(() => {});

/** `MEETINGS_CHANGED` comes when a draft can be read. Fails with "plan", "quota", "limit", "offline", "signed_out", "not_ready" or "failed". */
export const meetingSummarize = (id: number, template: MeetingTemplate) => invoke<void>("meeting_summarize", { id, template });
/** For a meeting without a name. Fails as `meetingSummarize` does. */
export const meetingName = (id: number) => invoke<void>("meeting_name", { id });
/** Whether the summary was of use, and nothing else. Fails as `meetingSummarize` does. */
export const meetingRate = (id: number, useful: boolean) => invoke<void>("meeting_rate", { id, useful });
/** Also while the meeting goes on. A command takes the question's place; without either: what was missed. Fails as `meetingSummarize` does. */
/** The translation is in the summary by the time it is over. */
export const meetingTranslate = (id: number, locale: Locale) => invoke<void>("meeting_translate", { id, locale });
export const meetingAsk = (id: number, question: string, command: MeetingCommand | null = null) => invoke<void>("meeting_ask", { id, question, command });
export type AssistantId = "claude-code" | "codex" | "claude";
export interface Assistants {
  /** Those on this computer. */
  here: { id: AssistantId; connected: boolean }[];
  /** What goes into the settings of any other. */
  snippet: string;
  /** Which one read something last. */
  last: { client: string; at: number } | null;
}
export const assistants = () => invoke<Assistants>("assistants");
/** Tells the assistant about Yozma, or takes that out again. */
export const assistantConnect = (id: AssistantId, on: boolean) => invoke<void>("assistant_connect", { id, on });

/** Whether Claude Code tells when it is done. `null` where there is no Claude Code. */
export const assistantSignals = () => invoke<boolean | null>("assistant_signals");
export const assistantSignalsSet = (on: boolean) => invoke<void>("assistant_signals_set", { on });

/** Where an answer about all the meetings comes from; `startMs` when it rests on something said. */
export interface RecallSource {
  meeting: number;
  title: string;
  startedAt: number;
  startMs: number | null;
}

/** Something asked about all the meetings. */
export interface Recall {
  id: number;
  question: string;
  answer: string;
  sources: RecallSource[];
}

/** The oldest first. */
export const recalls = () => invoke<Recall[]>("recalls");
/** The answer is among `recalls` by the time it is over. */
export const recallAsk = (question: string) => invoke<void>("recall_ask", { question, utcOffsetMinutes: new Date().getTimezoneOffset() });
export const recallsClear = () => invoke<void>("recalls_clear");
export const meetingDelete = (id: number) => invoke<void>("meeting_delete", { id });

/** A calendar connected by its secret link. The link itself never comes back from the app. */
export interface CalendarLink {
  id: number;
  name: string;
  host: string;
  problem: null | "offline" | "gone" | "not_calendar";
}

export interface CalendarEvent {
  id: string;
  /** Empty when the calendar has none. */
  title: string;
  startAt: number;
  endAt: number;
  canJoin: boolean;
  guests: string[];
}

export interface CalendarState {
  links: CalendarLink[];
  /** From those going on now to the end of the seventh day, the soonest first. */
  events: CalendarEvent[];
  reading: boolean;
}

export const CALENDAR_CHANGED = "calendar-changed";
/** How many calendars can be connected at once. */
export const MAX_CALENDARS = 5;

export const calendarState = () => invoke<CalendarState>("calendar_state");
/** Fails with "bad_link", "offline", "gone", "not_calendar", "full", "known" or "failed". */
export const calendarAdd = (link: string) => invoke<void>("calendar_add", { link });
export const calendarRemove = (id: number) => invoke<void>("calendar_remove", { id });
/** Opens the meeting's link in the browser. */
export const calendarJoin = (id: string) => invoke<void>("calendar_join", { id });

/** Said by the app when a file opened with Yozma ("Open with", a double click) is waiting. */
export const FILE_OPENED = "file-opened";
/** The path of that file, once: taking it clears it. Null when none is waiting. */
export const takeOpenedFile = () => invoke<string | null>("take_opened_file");

/** The dictation history on the account's other devices, sealed on the devices. Plus and Pro. */
export interface HistorySyncState {
  state: "not_on_plan" | "off" | "waiting" | "on";
  /** While waiting: the six digits to match on a device that has the key. */
  code: string | null;
  /** Devices of the account waiting for this one to approve them. */
  waiting: { deviceId: string; platform: string; registeredAt: number }[];
  recovery: boolean;
  items: number;
  limitItems: number | null;
  /** Kotib's meetings go too: on, off, or locked on a plan without that. While the sync is off: whether they go once it is on. */
  meetings: "on" | "off" | "locked" | null;
}

export interface TurnedOn {
  kind: "first" | "joined" | "waiting";
  /** Only on the account's first device, shown once. */
  recoveryCode: string | null;
  code: string | null;
}

/** plan, wrong_code, no_key, full, offline, signed_out or failed. */
export type HistorySyncFail = string;

export const historySync = () => invoke<HistorySyncState>("history_sync");
export const historySyncOn = () => invoke<TurnedOn>("history_sync_on");
export const historySyncApprove = (deviceId: string, code: string) => invoke<void>("history_sync_approve", { deviceId, code });
export const historySyncRecover = (code: string) => invoke<void>("history_sync_recover", { code });
export const historySyncNewCode = () => invoke<string>("history_sync_new_code");
export const historySyncMeetings = (on: boolean) => invoke<void>("history_sync_meetings", { on });
export const historySyncOff = () => invoke<void>("history_sync_off");
export const historySyncStartOver = () => invoke<void>("history_sync_start_over");
