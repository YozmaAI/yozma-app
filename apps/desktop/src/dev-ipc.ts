// Stand-in answers for looking at the Hub in a browser with `pnpm dev`. Never part of a build:
// main.tsx imports it only under `import.meta.env.DEV`, outside the app.
//
//   http://localhost:1420/?setup            the first-run steps
//   http://localhost:1420/?setup&signedout  the same, not signed in yet
//   http://localhost:1420/?setup&step=signIn&login=expired   or offline, or restricted
//   http://localhost:1420/?setup&step=message&said   a dictation, heard; &step=email and &step=list too
//   http://localhost:1420/?setup&step=access&mac=new   the permissions as on macOS 27.3; &mac=old, &slow to stay on them
//   http://localhost:1420/?card=guide&mac=new   the steps that stay over the system's settings
//   http://localhost:1420/?cards=voice      a card on the first page, or typing (with &mac=new), handsFree, source
//   http://localhost:1420/?empty            a window with no dictations yet
//   http://localhost:1420/?locale=ru&theme=dark
//   http://localhost:1420/?page=settings&section=system    or account, or privacy
//   http://localhost:1420/?firstuse         the sheet after setup
//   http://localhost:1420/?page=insights    or dictionary, snippets, notes, files, transforms
//   http://localhost:1420/?page=files&files=plus   files on Plus (=free for the locked page, =fail for an error)
//   http://localhost:1420/?page=dictionary&words   with some of one's own words
//   http://localhost:1420/?page=dictionary&words&dictfull&waiting   full, with learned words waiting for room
//   http://localhost:1420/?page=kotib&people=3&meeting=1   a meeting with the others told apart by voice
//   http://localhost:1420/?page=kotib&meetings=9   that many more, so that all of them can be asked about (&recall=plan to fail)
//   http://localhost:1420/?page=kotib&calendar=2   two calendars with their meetings (=5 for as many as can be)
//   http://localhost:1420/?card=call&soon   the card before a meeting (&nolink without a link; &title for a call that has a name)
//   http://localhost:1420/?card=gift&said=1200&name=   a gift (&nokotib for a plan alone, &fail for one that does not open)
//   http://localhost:1420/?card=news&look=clay&kind=question&options=4&write   news (&picture, =fail; &long; &buttons=0)
//   http://localhost:1420/?wanted=plans     the Hub as the gift or the news opens it
//   http://localhost:1420/?invite           the invite window, as on a first visit (&trial for the Plus week)

import { emit } from "@tauri-apps/api/event";
import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { devNews } from "./dev-news";
import { withMerged, withName } from "./meetings";
import type { HelpMessage, Account, AuthState, CalendarEvent, CalendarLink, DictionaryWord, FileHistoryItem, LearnedWord, Insights, Meeting, MeetingAnswer, MeetingCommand, MeetingTemplate, VoiceProfile, KeyState, LoginCheck, MicDevice, MicLevel, Note, NoteMeta, Recall, Referral, Session, Settings, Snippet, Stats, SystemAccess, Transform } from "./api";

const query = new URLSearchParams(location.search);
/** `?help=talk` begins with a conversation, `offline` and `fails` with what can go wrong. */
let helpRead = false;
const helpTalk: HelpMessage[] =
  query.get("help") === "talk"
    ? [
        { id: "1", from: "person", text: "Yozma oynasi har safar kiçkina oçilyapti. Ekranim katta, matnlar körinmayapti.", picture: true, at: Date.now() - 26 * 3_600_000 },
        { id: "2", from: "owner", text: "Rahmat, topdik. Yangi versiyada oyna ekranga moslab oçiladi. Yangilaniş özi keladi, heç narsa qilişingiz şart emas.", picture: false, at: Date.now() - 3 * 3_600_000 },
      ]
    : [];
const now = Date.now();

if (query.has("invite")) localStorage.removeItem("yozma.invite-shown");
if (query.get("cards") === "typing") localStorage.setItem("yozma.typing-wanted", "0");
if (query.has("cards")) localStorage.setItem("yozma.cards", JSON.stringify({ seen: [], current: query.get("cards"), day: new Date().toDateString() }));
const invite: Referral = {
  enabled: true,
  mode: query.has("words") ? "words" : query.has("trial") ? "plus_trial" : "discount",
  discount: { percent: 30, bought: 1, available: 1 },
  code: "K7M2QX",
  link: "https://yozma.app/?ref=K7M2QX",
  invited: 2,
  qualified: 1,
  rewardWords: 300,
  bonusWords: 300,
  trial: { friends: 3, days: 7, words: 3000, granted: false },
  canEnterCode: true,
  invitedBy: false,
};

const state: Settings = {
  language_hints: "uz-UZ,en-US",
  script: "latin",
  apostrophe: "new",
  locale: (query.get("locale") as Settings["locale"] | null) ?? "uz-Latn",
  retention: "month",
  bar_position: "bottom",
  sounds: "on",
  save_audio: "on",
  voice_donation: "off",
  dictionary_learning: "on",
  usage_counts: "on",
  theme: (query.get("theme") as Settings["theme"] | null) ?? "system",
  mic_device: "",
  hotkey: query.has("linux") ? "vk:97" : "vk:20",
  assistant_voice: query.get("talk") === "on" ? "on" : "off",
  assistant_key: "vk:163",
  launch_at_login: "on",
  new_alphabet_keyboard: "off",
  style_personal: "casual",
  style_work: "formal",
  style_email: "formal",
  style_other: "formal",
  style_own: "",
  cleanup: "light",
  transforms_enabled: "on",
  transform_auto: "",
  onboarded: !query.has("setup"),
  live_text: "on",
  kotib_detect: "on",
  kotib_summary: "off",
  kotib_length: "normal",
  kotib_wishes: "",
  kotib_mcp: "off",
  kotib_title: "on",
  kotib_remind: "on",
  speech_engine: "device",
  on_device: query.has("ondevice"),
};

let signedIn = !query.has("signedout");
let sessions: Session[] = query.has("empty")
  ? []
  : [
      {
        id: "a",
        state: "done",
        startedAtMs: now - 60_000,
        wordCount: 6,
        appCategory: "chat",
        errorCode: null,
        releaseToTextMs: 840,
        durationMs: 2800,
        text: "Oʻzbekiston Respublikasi poytaxti Toshkent shahri hisoblanadi.",
        hasAudio: true,
        original: "oʻzbekiston respublikasi poytaxti toshkent shahri hisoblanadi",
        handsFree: false,
      },
      {
        id: "b",
        state: "copied",
        startedAtMs: now - 3_600_000,
        wordCount: 5,
        appCategory: "notes",
        errorCode: "TARGET_FOCUS_CHANGED",
        releaseToTextMs: 2100,
        durationMs: 2100,
        text: "Salom, bugun soat uchda uchrashamiz.",
        hasAudio: true,
        original: null,
        handsFree: false,
      },
      {
        id: "c",
        state: "failed",
        startedAtMs: now - 90_000_000,
        wordCount: 0,
        appCategory: "other",
        errorCode: "STT_EMPTY",
        releaseToTextMs: null,
        durationMs: 3000,
        text: null,
        hasAudio: true,
        original: null,
        handsFree: false,
      },
    ];

// `?waiting` has words Yozma learned while the dictionary was full.
let waiting: LearnedWord[] = query.has("waiting")
  ? [
      { term: "Clarion", heard: "klarion", newWord: true },
      { term: "Şohruh", heard: "Shoxruh", newWord: true },
    ]
  : [];

let dictionary: DictionaryWord[] = query.has("words")
  ? [
      { term: "Samir", soundsLike: [], source: "user" },
      { term: "Payme", soundsLike: ["peymi", "peyme"], source: "user" },
      { term: "Clarion", soundsLike: ["klarion"], source: "learned" },
      { term: "Toshkent", soundsLike: [], source: "seed" },
    ]
  : [
      { term: "Toshkent", soundsLike: [], source: "seed" },
      { term: "Samarqand", soundsLike: [], source: "seed" },
      { term: "Payme", soundsLike: ["peymi"], source: "seed" },
      { term: "Telegram", soundsLike: [], source: "seed" },
    ];

let snippets: Snippet[] = query.has("words") ? [{ id: 1, trigger: "manzilim", body: "Toshkent, Navoiy koʻchasi 12" }, { id: 2, trigger: "imzo", body: "Hurmat bilan,\nSamir" }] : [];

let notes: Note[] = query.has("words")
  ? [
      {
        id: 2,
        body: "Ertangi uchrashuv uchun: narxlar jadvali, Mac versiyasi, yangi bannerlar.",
        createdAt: Date.now() - 3_600_000,
        updatedAt: Date.now() - 3_600_000,
        remindAt: Date.now() + 18 * 3_600_000,
        repeat: null,
        done: false,
        pinned: true,
      },
      {
        id: 1,
        body: "Kitob gʻoyasi\nOʻzbek tilida ovoz bilan yozish haqida qisqa qoʻllanma.",
        createdAt: Date.now() - 86_400_000 * 2,
        updatedAt: Date.now() - 86_400_000 * 2,
        remindAt: null,
        repeat: null,
        done: false,
        pinned: false,
      },
    ]
  : [];

const profile: Account = {
  // `?nodonation` shows the switch the way it is while the backend takes no voices.
  voiceDonationEnabled: !new URLSearchParams(location.search).has("nodonation"),
  displayName: "Sinov Akkaunti",
  // `?telegram=none|off|paused|on` shows the row for news on Telegram each way.
  telegram: (new URLSearchParams(location.search).get("telegram") as Account["telegram"] | null) ?? "off",
  email: "sinov@yozma.test",
  plan: "free",
  planUntil: null,
  usedWords: 234,
  limitWords: 1000,
  period: "week",
  resetsAt: Date.now() + 3 * 24 * 3600 * 1000,
  paymentsEnabled: query.has("pay"),
  runpayEnabled: query.has("runpay"),
  announcement: null,
  updateRequired: false,
  waitlistPosition: null,
  freeTier: true,
  allowed: true,
};


/** One second of a soft tone, so the play button has something to play in a browser. */
function toneWav(): ArrayBuffer {
  const samples = 16_000;
  const buffer = new ArrayBuffer(44 + samples * 2);
  const view = new DataView(buffer);
  const text = (offset: number, value: string) => [...value].forEach((c, i) => view.setUint8(offset + i, c.charCodeAt(0)));
  text(0, "RIFF");
  view.setUint32(4, 36 + samples * 2, true);
  text(8, "WAVEfmt ");
  view.setUint32(16, 16, true);
  view.setUint16(20, 1, true);
  view.setUint16(22, 1, true);
  view.setUint32(24, 16_000, true);
  view.setUint32(28, 32_000, true);
  view.setUint16(32, 2, true);
  view.setUint16(34, 16, true);
  text(36, "data");
  view.setUint32(40, samples * 2, true);
  for (let i = 0; i < samples; i++) view.setInt16(44 + i * 2, Math.sin(i / 8) * 3000, true);
  return buffer;
}
let plansShown = false;

// `?out` has the week's words used up, `?out=plus` or `?out=pro` a paid month's.
if (query.has("out")) {
  const plan = query.get("out") || "free";
  const limit = plan === "plus" ? 12_000 : plan === "pro" ? 30_000 : 1000;
  Object.assign(profile, { plan, usedWords: limit, limitWords: limit, period: plan === "free" ? "week" : "plan" });
}
// `?dictfull` has a plan that keeps three words of one's own, so the dictionary fills up quickly.
if (query.has("dictfull")) Object.assign(profile, { dictionaryWords: 3 });
// `?files=plus` has files with 4 hours left, `?files=free` the page locked, `?files=fail` a part failing.
const files = query.get("files");
// The Files page's history: `?files=plus` starts with two, `?filehistory=none` with none.
let fileItems: FileHistoryItem[] =
  query.get("filehistory") === "none"
    ? []
    : [
        { id: 2, name: "ovozli xabar.ogg", seconds: 75, createdAt: Date.now() - 3 * 3600 * 1000, text: "Salom, ertaga soat önda uçraşamizmi? Hujjatlarni ham olib kel." },
        { id: 1, name: "majlis 12-dekabr.m4a", seconds: 1860, createdAt: Date.now() - 2 * 86_400_000, text: "Bugungi majlisda uç masala körildi: narxlar, reklama va yangi versiya." },
      ];
// Kotib: `?page=kotib` lists one meeting, `?meetings=none` none.
let recallItems: Recall[] = [];
/** `?signals=none` is a computer without Claude Code. */
let devSignals: boolean | null = query.get("signals") === "none" ? null : false;
let devAssistants = [{ id: "claude-code", connected: false }, { id: "codex", connected: true }];
const OLDER_MEETINGS = ["Narx va şartnoma", "Mijoz bilan taqdimot", "Haftalik reja", "Yangi xodim bilan suhbat", "Sayt dizayni"];
let meetingItems: Meeting[] =
  query.get("meetings") === "none"
    ? []
    : [
        {
          id: 1,
          title: "Yangi versiya rejasi",
          notes: "",
          startedAt: now - 26 * 3600 * 1000,
          endedAt: now - 26 * 3600 * 1000 + 1_845_000,
          turns: [
            { side: "them", startMs: 2000, text: "Assalomu alaykum. Bugun yangi versiyani qaçon çiqarişni kelişib olamiz." },
            { side: "you", startMs: 9000, text: "Vaalaykum assalom. Menimça, dizayn tayyor, sinov qoldi." },
            { side: "them", startMs: 16_000, text: "Sinovga neça kun kerak?" },
            { side: "you", startMs: 19_000, text: "Ikki kun. Juma kuni natijani yuboraman." },
          ],
          people: [], guests: [], summary: null, answers: [],
        },
      ];
for (let index = 0; index < Number(query.get("meetings") || 0); index++) {
  const startedAt = now - (2 + index * 3) * 86_400_000;
  const said = ["Narxni ön ikki million söm deb kelişdik, yarmi oldindan.", "Mayli, şartnomani ertaga yuboraman."];
  meetingItems.push({
    id: 100 + index,
    title: OLDER_MEETINGS[index % OLDER_MEETINGS.length] ?? "",
    notes: "",
    startedAt,
    endedAt: startedAt + 1_200_000 + index * 95_000,
    turns: said.map((text, at) => ({ side: at === 0 ? "them" : "you", startMs: 724_000 + at * 6_000, text })),
    people: [],
    guests: [],
    summary: null,
    answers: [],
  });
}
// `?people=3` has that many others told apart, the first of them named; `&meeting=1` opens it.
const others = Number(query.get("people"));
if (others > 0) {
  const lines = [
    "Assalomu alaykum, hammaga. Bugun yangi versiyani gaplaşamiz.",
    "Dizayn tayyor, uni keça yubordim.",
    "Sinovga ikki kun kerak böladi.",
    "Unda juma kuni natijani köramiz.",
  ];
  const turns = Array.from({ length: Math.max(8, others * 2) }, (_, index) => ({
    side: "them" as const,
    startMs: index * 12_000,
    text: lines[index % lines.length] ?? "",
    person: (index % others) + 1,
  }));
  const own = { side: "you" as const, startMs: 30_000, text: "Yaxşi, men röyxatni yozib boraman." };
  // Too short to tell whose it is.
  const unknown = { side: "them" as const, startMs: 33_000, text: "Ha." };
  meetingItems = [
    {
      id: 1,
      title: "Jamoa yiğilişi",
      notes: "",
      startedAt: now - 3 * 3600 * 1000,
      endedAt: now - 3 * 3600 * 1000 + 1_200_000,
      turns: [...turns, own, unknown].sort((one, other) => one.startMs - other.startMs),
      people: [{ person: 1, name: "Zarina" }],
      guests: ["Zarina", "Aziz Karimov", "Dilnoza Raşidova", "Şerzod"],
      summary: null, answers: [],
    },
  ];
}
// `?calendar=2` has two connected; without it none is, and one can be. A link with "bad", "offline",
// "gone" or "page" in it fails that way.
const HOUR = 3_600_000;
const calendarHosts = ["calendar.google.com", "outlook.live.com", "calendar.yandex.ru"];
const calendarNames = ["Iş", "", "Oila", "Dars", "Loyiha"];
let calendars: CalendarLink[] = Array.from({ length: Number(query.get("calendar")) || 0 }, (_, index) => ({
  id: index + 1,
  name: calendarNames[index] ?? "",
  host: calendarHosts[index % calendarHosts.length] ?? "",
  problem: index === 1 ? "gone" : null,
}));
const inCalendar = (id: string, title: string, startAt: number, minutes: number, canJoin: boolean, guests: string[] = []): CalendarEvent => ({
  id,
  title,
  startAt,
  endAt: startAt + minutes * 60_000,
  canJoin,
  guests,
});
const halfHour = Math.floor(now / (HOUR / 2)) * (HOUR / 2);
const calendarEvents = [
  inCalendar("1", "Jamoa yiğilişi", halfHour, 45, true, ["Zarina", "Aziz", "Dilnoza", "Şerzod", "Malika"]),
  inCalendar("2", "", halfHour + 2 * HOUR, 30, false),
  inCalendar("3", "Yangi versiya: dizayn, sinov va çiqariş kunini mijoz bilan birga kelişib oliş", halfHour + 24 * HOUR, 60, true, ["Aziz Karimov", "Dilnoza Raşidova"]),
  inCalendar("4", "Zarina bilan suhbat", halfHour + 27 * HOUR, 30, true, ["Zarina"]),
  inCalendar("5", "Konferensiya", halfHour + 72 * HOUR, 26 * 60, false, ["Aziz", "Malika", "Olim"]),
  inCalendar("6", "Oylik hisobot", halfHour + 98 * HOUR, 60, true),
];
let meetingLive: number | null = null;
let meetingSumming: number[] = [];
let meetingNaming: number[] = [];
const meetingsNews = () => void emit("meetings-changed");
const later = (ms: number) => new Promise((done) => setTimeout(done, ms));
/** While one is recorded somebody says something every few seconds. */
const TALK = [
  ["them", "Assalomu alaykum, hammaga. Bugun yangi versiyani qaçon çiqarişni kelişib olamiz."],
  ["you", "Vaalaykum assalom. Menimça, dizayn tayyor, faqat sinov qoldi."],
  ["them", "Sinovga neça kun kerak böladi?"],
  ["them", "Juma kuni mijozga körsatişimiz kerak edi."],
  ["you", "Ikki kun yetadi. Payşanba kuni natijani yuboraman."],
] as const;
setInterval(() => {
  const item = meetingItems.find(({ id }) => id === meetingLive);
  if (!item || query.get("meetings") === "long") return;
  const [side, text] = TALK[item.turns.length % TALK.length] ?? TALK[0];
  const turn = { side, text, startMs: Date.now() - item.startedAt };
  meetingItems = meetingItems.map((one) => (one.id === item.id ? { ...one, turns: [...one.turns, turn] } : one));
  void emit("meeting-said", { id: item.id, turn });
}, 2500);
/** `?naming=fail` finds none. */
async function nameMeeting(id: number) {
  meetingNaming = [id];
  meetingsNews();
  await later(2200);
  meetingNaming = [];
  if (query.get("naming") !== "fail") meetingItems = meetingItems.map((item) => (item.id === id && item.title === "" ? { ...item, title: "Yangi versiyani çiqariş sanasi" } : item));
  meetingsNews();
}
// `?meetings=long` is in the middle of a long one.
if (query.get("meetings") === "long") {
  const turns = Array.from({ length: 60 }, (_, index) => ({
    side: index % 2 === 0 ? ("them" as const) : ("you" as const),
    startMs: index * 9000,
    text: "Bu uzoq uçraşuvning yana bir gapi, matn ekranga siğmay qolişi uçun yozilgan.",
  }));
  meetingItems = [{ id: 1, title: "Uzoq uçraşuv", notes: "", startedAt: now - 540_000, endedAt: null, turns, people: [], guests: [], summary: null, answers: [] }];
  meetingLive = 1;
}
// `?opened` has a voice message waiting, as if opened with Yozma from Telegram Desktop's folder.
let opened: string | null = query.has("opened") ? "C:\\Users\\Sinov\\Downloads\\Telegram Desktop\\audio_1.ogg" : null;
if (files !== null) Object.assign(profile, { files: files !== "free", fileSecondsLeft: files === "free" ? 0 : 4 * 3600 });
// `?sync=on` shows the history sync on with a device waiting, `?sync=waiting` this computer
// waiting, `?sync=off` off, `?sync=free` locked to Plus and Pro.
const sync = query.get("sync");
// `?waiting` has the account in line, twelfth.
if (query.has("waiting")) Object.assign(profile, { waitlistPosition: 12, allowed: false });
// `?notice` has the owner's maintenance note up and this copy too old.
if (query.has("notice")) {
  Object.assign(profile, { announcement: { kind: "maintenance", text: "Ertaga 10:00 dan 10:30 gacha texnik ishlar." }, updateRequired: true });
}

// `?update` has a new version ready, `?update=slow` one that takes its time, `?update=fails` one
// that stops half way.
async function slowUpdate(fails: boolean): Promise<string> {
  for (let percent = 0; percent <= (fails ? 40 : 100); percent += 4) {
    void emit("update-progress", percent);
    await new Promise((resolve) => setTimeout(resolve, 250));
  }
  void emit("update-progress", null);
  if (fails) throw new Error("the update stopped coming");
  return "0.1.1";
}

mockWindows("hub");
let typingGivenAt = Number.POSITIVE_INFINITY;
let testing = 0;
let [sayingFrom, sayingTo] = [0, 0];
let sayingHow: MicLevel["listening"] = "held";
const SAYINGS: Record<string, { text: string; original: string | null; handsFree: boolean }> = {
  message: { text: "Yaxşi, rahmat! Özingçi?", original: null, handsFree: false },
  email: { text: "Salom Bobur! Ertaga uçraşamizmi? Menga soat törtda qulay. Rahmat.", original: "Eee, salom Bobur! Ertaga uçraşamizmi? Menga soat törtda qulay. Rahmat.", handsFree: true },
  list: { text: "Bozordan olib kelaman: non, sabzi, qatiq.", original: null, handsFree: false },
};
const saidSteps = new Set<string>();
/** With `?said` each lesson hears its dictation: begun 1.5 seconds after the page listens, 3 seconds long. */
function say() {
  const step = document.querySelector<HTMLElement>(".setup")?.dataset.step ?? "";
  const saying = SAYINGS[step];
  if (!saying || !query.has("said") || saidSteps.has(step)) return;
  saidSteps.add(step);
  sayingFrom = Date.now() + 1500;
  sayingTo = sayingFrom + 3000;
  sayingHow = saying.handsFree ? "handsFree" : "held";
  setTimeout(() => {
    sessions = [{ id: `first-${Date.now()}`, state: "done", startedAtMs: sayingFrom, wordCount: saying.text.split(" ").length, appCategory: "other", errorCode: null, releaseToTextMs: 700, durationMs: 2900, text: saying.text, hasAudio: true, original: saying.original, handsFree: saying.handsFree }, ...sessions];
  }, 5000);
}
mockIPC((command, args) => {
  const payload = args as { key?: keyof Settings; value?: string; provider?: string; code?: string };
  if (command.startsWith("plugin:window|")) return undefined;
  switch (command) {
    case "settings":
      return { ...state };
    case "set_setting":
      if (payload.key === "onboarded") state.onboarded = true;
      else if (payload.key) Object.assign(state, { [payload.key]: payload.value });
      return undefined;
    case "recent_sessions":
      return sessions;
    case "session_audio":
      return toneWav();
    case "export_session_audio":
      return "C:\\Users\\Sinov\\Downloads\\Yozma.wav";
    case "save_text_file":
      return "C:\\Users\\Sinov\\Downloads\\Yozma.txt";
    case "cancel_subscription":
      return undefined;
    case "telegram_open":
      // As if Start had been pressed in the bot a moment later.
      setTimeout(() => (profile.telegram = "on"), 5000);
      return undefined;
    case "telegram_switch":
      profile.telegram = (args as { on: boolean }).on ? "on" : "paused";
      return undefined;
    case "telegram_unlink":
      profile.telegram = "off";
      return undefined;
    case "delete_session":
      sessions = sessions.filter((session) => session.id !== (args as { id: string }).id);
      return undefined;
    case "restore_original": {
      const session = sessions.find((one) => one.id === (args as { id: string }).id);
      if (!session?.original) return null;
      Object.assign(session, { text: session.original, original: null });
      return session.text;
    }
    case "retry_session": {
      const session = sessions.find((one) => one.id === (args as { id: string }).id);
      if (!session) throw "no audio";
      Object.assign(session, { text: "Qayta yozilgan matn.", state: session.state === "failed" ? "copied" : session.state, errorCode: null });
      return session.text;
    }
    case "send_feedback":
      return undefined;
    case "stats":
      return {
        voiceProfileWords: 2000,
        words: query.has("words") ? Number(query.get("words")) : sessions.reduce((sum, session) => sum + session.wordCount, 0),
        speakingMs: sessions.reduce((sum, session) => sum + session.durationMs, 0),
        days: query.has("empty") ? [] : [Math.floor(now / 86_400_000)],
      } satisfies Stats;
    case "insights": {
      const today = Math.floor(now / 86_400_000);
      // `?words=1200` shows the voice profile still locked.
      const said = Number(query.get("words") ?? 3412);
      return {
        words: said,
        speakingMs: 1_420_000,
        fixes: 86,
        dictionaryFixes: 19,
        hours: Array.from({ length: 24 }, (_, hour) => (hour >= 9 && hour <= 22 ? 40 + ((hour * 37) % 90) : 0)),
        voiceProfileWords: 2000,
        savedHours: 1.1,
        days: [0, 1, 2, 5, 6, 9, 16, 23, 30, 45].map((ago, index) => ({ day: today - ago, words: 40 + index * 30 })),
        apps: [
          { category: "chat", words: 1800 },
          { category: "browser", words: 900 },
          { category: "office", words: 500 },
          { category: "ai", words: 212 },
        ],
      } satisfies Insights;
    }
    case "voice_profile":
      return query.has("nohistory")
        ? ({ dictations: 0, words: 0, sentences: 0, topWord: null, catchphrase: null, mostFixed: null } satisfies VoiceProfile)
        : ({
            dictations: 214,
            words: 2980,
            sentences: 301,
            topWord: { text: "loyiha", count: 41 },
            catchphrase: { text: "ertaga gaplashamiz", count: 9 },
            mostFixed: { text: "Payme", count: 12 },
          } satisfies VoiceProfile);
    case "pace_rank":
      return query.has("rank") ? Number(query.get("rank")) : null;
    case "dictionary_list":
      return dictionary;
    case "dictionary_add":
      if (profile.dictionaryWords != null && dictionary.filter((word) => word.source !== "seed").length >= profile.dictionaryWords) {
        throw new Error("DICTIONARY_FULL");
      }
      dictionary = [{ term: (args as { term: string }).term, soundsLike: (args as { soundsLike: string[] }).soundsLike, source: "user" }, ...dictionary];
      return undefined;
    case "dictionary_delete":
      dictionary = dictionary.filter((word) => word.term !== (args as { term: string }).term);
      return undefined;
    case "dictionary_import":
      return (args as { words: unknown[] }).words.length;
    case "dictionary_unlearn": {
      const { term } = args as { term: string; heard: string };
      const before = dictionary.length;
      dictionary = dictionary.filter((word) => !(word.term === term && word.source === "learned"));
      return dictionary.length < before;
    }
    case "dictionary_waiting":
      return waiting;
    case "dictionary_accept_waiting": {
      const { term, heard } = args as { term: string; heard: string };
      if (profile.dictionaryWords != null && dictionary.filter((word) => word.source !== "seed").length >= profile.dictionaryWords) {
        throw new Error("DICTIONARY_FULL");
      }
      waiting = waiting.filter((word) => word.term !== term);
      dictionary = [{ term, soundsLike: heard ? [heard] : [], source: "learned" }, ...dictionary];
      return true;
    }
    case "dictionary_dismiss_waiting":
      waiting = waiting.filter((word) => word.term !== (args as { term: string }).term);
      return undefined;
    case "notes_list":
      return notes;
    case "note_save": {
      const { id, body } = args as { id: number | null; body: string };
      const now = Date.now();
      if (id === null) {
        const fresh: Note = { id: notes.reduce((top, note) => Math.max(top, note.id), 0) + 1, body, createdAt: now, updatedAt: now, remindAt: null, repeat: null, done: false, pinned: false };
        notes = [fresh, ...notes];
        return fresh.id;
      }
      notes = [{ ...notes.find((note) => note.id === id)!, body, updatedAt: now }, ...notes.filter((note) => note.id !== id)];
      return id;
    }
    case "note_delete":
      notes = notes.filter((note) => note.id !== (args as { id: number }).id);
      return undefined;
    case "note_set_meta": {
      const { id, ...meta } = args as unknown as { id: number } & NoteMeta;
      notes = notes.map((note) => (note.id === id ? { ...note, ...meta, repeat: meta.remindAt === null ? null : meta.repeat, updatedAt: Date.now() } : note));
      notes = [...notes.filter((note) => note.pinned), ...notes.filter((note) => !note.pinned)];
      return undefined;
    }
    case "note_spoken_time": {
      // The core reads many ways of saying it; the preview knows two, enough to see the offer.
      const { text, now } = args as { text: string; now: { year: number; month: number; day: number; hour: number; minute: number } };
      const tomorrow = /ertaga|tomorrow|завтра/i.test(text);
      const hour = /soat (\d{1,2})|at (\d{1,2})|в (\d{1,2})/i.exec(text);
      if (!tomorrow && !hour) return null;
      const day = new Date(now.year, now.month - 1, now.day + (tomorrow ? 1 : 0), hour ? Number(hour[1] ?? hour[2] ?? hour[3]) : 9, 0);
      return {
        at: { year: day.getFullYear(), month: day.getMonth() + 1, day: day.getDate(), hour: day.getHours(), minute: 0 },
        repeat: /har kuni|every day|каждый день/i.test(text) ? "daily" : null,
      };
    }
    case "call_card":
      if (query.get("card") !== "call") return null;
      if (query.has("started")) return { kind: "started", app: null, title: null, canJoin: false, problem: null };
      if (query.has("failed")) return { kind: "failed", app: null, title: null, canJoin: false, problem: query.get("failed") || "no_sound" };
      if (query.has("soon")) return { kind: "soon", app: null, title: query.get("title") ?? "Jamoa yiğilişi", canJoin: !query.has("nolink"), problem: null };
      return { kind: query.has("over") ? "over" : "began", app: query.has("over") ? null : "Google Chrome", title: query.get("title") || null, canJoin: false, problem: null };
    case "call_card_accept":
      if (query.has("fail")) throw query.get("fail");
      return undefined;
    case "call_card_close":
      return undefined;
    case "take_opened_meeting":
      return query.has("meeting") ? Number(query.get("meeting")) : null;
    case "take_page_request":
      return query.get("wanted");
    case "help_state":
      return { open: !query.has("nohelp"), unread: helpTalk.some((one) => one.from === "owner") && !helpRead ? 1 : 0 };
    case "help_messages":
      if (query.get("help") === "offline") throw "offline";
      return [...helpTalk];
    case "help_seen":
      helpRead = true;
      return undefined;
    case "help_details":
      return "Yozma 0.6.0\nWindows 11 25H2 (26200)\nuz-Latn\n1798382914431 WARN yozma_cloud::usage: could not send usage: Offline";
    case "help_write":
      if (query.get("help") === "fails") throw "failed";
      helpTalk.push({ id: String(helpTalk.length + 1), from: "person", text: (args as { text: string }).text, picture: Boolean((args as { picture: unknown }).picture), at: Date.now() });
      return undefined;
    case "help_picture":
      return "/art/setup-side.webp";
    case "page_failed":
    case "used":
    case "news_shown":
    case "news_answer":
      return undefined;
    case "news_close":
      document.title = "Yopildi";
      return undefined;
    case "news_picture":
      if (query.get("picture") === "fail") throw "offline";
      return `/art/${query.get("picture") || "setup-side.webp"}`;
    case "news_card":
      return devNews(query, state.locale);
    case "gift_card":
      return { name: query.has("name") ? query.get("name") : "Sinov Foydalanuvchi", plan: "pro", days: 14, words: Number(query.get("said") ?? 38214), kotib: !query.has("nokotib") };
    case "gift_open":
      if (query.has("fail")) throw "offline";
      return now + 14 * 86_400_000;
    case "gift_close":
      return undefined;
    case "gift_save":
      return "C:\\Users\\Sinov\\Downloads\\Yozma.png";
    case "take_reminded_note":
      return null;
    case "open_sales_chat":
    case "open_try_place":
      return undefined;
    case "snippets_list":
      return snippets;
    case "snippet_save":
      snippets = [...snippets, { id: snippets.length + 1, trigger: (args as { trigger: string }).trigger, body: (args as { body: string }).body }];
      return undefined;
    case "snippet_delete":
      snippets = snippets.filter((snippet) => snippet.id !== (args as { id: number }).id);
      return undefined;
    case "transforms_list":
      return [
        { key: "polish", name: "", custom: false, digit: 1, prompt: "" },
        { key: "formal", name: "", custom: false, digit: 2, prompt: "" },
        { key: "script", name: "", custom: false, digit: 3, prompt: "" },
        { key: "alphabet", name: "", custom: false, digit: 4, prompt: "" },
      ] satisfies Transform[];
    case "transform_save":
    case "transform_delete":
    case "transforms_reset":
      return undefined;
    case "mic_devices":
      return [
        { id: "usb", name: "(SHUNCCM) (USB)" },
        { id: "headset", name: "Pro2 Hands-Free AG Audio (Bluetooth)" },
      ] satisfies MicDevice[];
    case "update_ready":
      return query.has("update") ? "0.1.1" : null;
    case "update_check":
      if (query.get("update") === "slow" || query.get("update") === "fails") return slowUpdate(query.get("update") === "fails");
      return query.has("update") ? "0.1.1" : null;
    case "update_progress":
      return null;
    case "update_install":
      return null;
    case "latency":
      return { count: sessions.length, p50Ms: 840, p95Ms: 2100 };
    case "clear_history":
      sessions = [];
      return undefined;
    case "auth_state":
      return { available: true, signedIn, loginProblem: null } satisfies AuthState;
    case "sign_in":
      setTimeout(() => {
        signedIn = true;
      }, 800);
      return undefined;
    case "account":
      return { ...profile };
    case "voice_donation_set":
      state.voice_donation = (args as { granted: boolean }).granted ? "on" : "off";
      return undefined;
    case "voice_delete":
      return 3;
    case "take_plans_request": {
      // `?plans` shows the dialog once, the way the bar's button does.
      const asked = query.has("plans") && !plansShown;
      plansShown = true;
      return asked;
    }
    case "open_legal_page":
    case "record_survey":
    case "record_consent":
    case "pay_for_plan":
      return undefined;
    case "redeem_promo":
      if (payload.code?.toUpperCase().includes("SINOV")) {
        Object.assign(profile, { plan: "pro", planUntil: Date.now() + 30 * 24 * 3600 * 1000, limitWords: 30_000, period: "plan" });
        return { ...profile };
      }
      throw "invalid";
    case "referral":
      return { ...invite };
    case "enter_referral":
      if (payload.code?.toUpperCase().includes("SINOV")) {
        Object.assign(invite, { canEnterCode: false, invitedBy: true });
        return { ...invite };
      }
      throw "invalid";
    case "check_login":
      if (query.get("login") === "expired") {
        signedIn = false;
        return { status: "noLogin" } satisfies LoginCheck;
      }
      if (query.get("login") === "offline") return { status: "noAnswer" } satisfies LoginCheck;
      if (query.get("login") === "restricted") return { status: "verified", account: { ...profile, allowed: false } } satisfies LoginCheck;
      return { status: "verified", account: profile } satisfies LoginCheck;
    case "sign_out":
      signedIn = false;
      return undefined;
    case "delete_account":
      signedIn = false;
      if ((args as { meetings: boolean }).meetings) {
        // `?forget=fail` keeps them.
        if (query.get("forget") === "fail") throw "meetings";
        meetingItems = [];
        calendars = [];
      }
      return undefined;
    case "mic_level":
      say();
      return { level: 0.25 + 0.25 * Math.sin(Date.now() / 160), failure: query.get("micfail"), listening: Date.now() > sayingFrom && Date.now() < sayingTo ? sayingHow : "no" } satisfies MicLevel;
    case "key_state": {
      testing += 1;
      const phase = testing % 30;
      return { held: phase > 10 && phase < 22, presses: testing > 10 && !query.has("nokey") ? 1 : 0 } satisfies KeyState;
    }
    case "key_test_start":
    case "key_test_stop":
    case "guide_show":
    case "guide_hide":
    case "hub_to_front":
      return undefined;
    case "plugin:app|version":
      return "0.3.2";
    case "file_transcribe_path":
    case "file_transcribe_bytes":
      return new Promise((resolve, reject) =>
        setTimeout(() => {
          if (files === "fail") reject({ code: "offline", text: "Assalomu alaykum, bugungi uçraşuv", seconds: 0, left: 0 });
          else {
            const text = "Assalomu alaykum. Bugungi uçraşuvda yangi tariflarni muhokama qildik.";
            const id = (fileItems[0]?.id ?? 0) + 1;
            fileItems = [{ id, name: "uçraşuv.ogg", seconds: 42, createdAt: Date.now(), text }, ...fileItems];
            resolve({ text, seconds: 42, secondsLeft: 4 * 3600 - 42, historyId: id });
          }
        }, 1500),
      );
    case "meeting_state":
      return { available: true, recording: meetingLive, finishing: null, micProblem: null, onlyMic: false, summarizing: meetingSumming, naming: meetingNaming };
    case "meeting_start": {
      const id = meetingItems.length + 1;
      meetingItems = [{ id, title: "", notes: "", startedAt: Date.now(), endedAt: null, turns: [], people: [], guests: [], summary: null, answers: [] }, ...meetingItems];
      meetingLive = id;
      return id;
    }
    case "meeting_stop":
      meetingItems = meetingItems.map((item) => (item.id === meetingLive ? { ...item, endedAt: Date.now() } : item));
      if (meetingLive !== null) void nameMeeting(meetingLive);
      meetingLive = null;
      meetingsNews();
      return undefined;
    case "meeting_rate":
      if (query.has("fail")) throw query.get("fail");
      return undefined;
    case "meeting_name":
      if (query.get("naming") === "fail") throw "failed";
      return nameMeeting((args as { id: number }).id);
    case "meetings":
      return meetingItems.map(({ turns, notes: _, summary: __, answers: ___, people: ____, guests: _____, ...row }) => ({ ...row, preview: turns.map((turn) => turn.text).join(" ") }));
    case "meetings_find": {
      // The app finds every spelling; here only what is typed as it is written.
      const wanted = String((args as { typed: string }).typed).toLowerCase();
      const parts = (text: string) => {
        const from = text.toLowerCase().indexOf(wanted);
        if (from === -1) return [{ text, found: false }];
        const to = from + wanted.length;
        return [
          { text: text.slice(0, from), found: false },
          { text: text.slice(from, to), found: true },
          { text: text.slice(to), found: false },
        ];
      };
      return meetingItems.flatMap(({ id, title, startedAt, endedAt, turns }) => {
        const turn = turns.find(({ text }) => text.toLowerCase().includes(wanted));
        if (!turn && !title.toLowerCase().includes(wanted)) return [];
        return [{ id, title: parts(title), startedAt, endedAt, foundIn: turn ? "text" : null, excerpt: parts((turn ?? turns[0])?.text ?? ""), startMs: turn?.startMs ?? null }];
      });
    }
    case "meeting":
      return meetingItems.find((item) => item.id === (args as { id: number }).id) ?? null;
    case "meeting_set_title":
    case "meeting_set_notes": {
      const { id, ...change } = args as { id: number; title?: string; notes?: string };
      meetingItems = meetingItems.map((item) => (item.id === id ? { ...item, ...change } : item));
      return undefined;
    }
    case "meeting_person_name": {
      const { id, person, name } = args as { id: number; person: number; name: string };
      meetingItems = meetingItems.map((item) => (item.id === id ? { ...item, people: withName(item.people, person, name) } : item));
      return undefined;
    }
    case "meeting_people_merge": {
      const { id, from, into } = args as { id: number; from: number; into: number };
      meetingItems = meetingItems.map((item) => (item.id === id ? withMerged(item, from, into) : item));
      return undefined;
    }
    case "meeting_summarize": {
      const { id, template } = args as { id: number; template: MeetingTemplate };
      // `?summary=draft` gets no further than the draft; `=quota` (or plan, offline, signed_out) fails that way.
      if (query.get("summary") === "draft") {
        const nextSteps = [{ action: "Sinov natijasini yuboriş", owner: "Siz", due: "juma kuni", startMs: 19_000 }];
        const draft = { title: "", tldr: "Sinov ikki kun davom etadi, keyin yangi versiya çiqadi.", topics: [], decisions: [], nextSteps, openQuestions: [], template, draft: true };
        meetingItems = meetingItems.map((item) => (item.id === id ? { ...item, summary: draft } : item));
      }
      if (query.has("summary")) throw query.get("summary");
      const summary = {
        title: "Yangi versiya rejasi",
        tldr: "Yangi versiya juma kunigi sinov natijasidan keyin çiqadi. Dizayn tayyor.",
        topics: [
          { title: "Yangi versiya", points: [{ text: "Dizayn tayyor, faqat sinov qolgan.", startMs: 9000 }, { text: "Mijozga avval qisqa taqdimot körsatiladi, keyin sinov havolasi beriladi.", startMs: 12_000 }] },
          { title: "Sinov", points: [{ text: "Sinovda ön kişi qatnaşadi, natijalar bitta jadvalga yiğiladi.", startMs: 16_000 }] },
        ],
        decisions: [{ text: "Sinovga ikki kun beriladi.", startMs: 19_000 }],
        nextSteps: [{ action: "Sinov natijasini yuboriş", owner: "Siz", due: "juma kuni", startMs: 19_000 }],
        openQuestions: [{ text: "Yangi versiya aynan qaysi kuni çiqadi?", startMs: 2000 }],
        template,
        language: "uz-Latn" as const,
      };
      const had = meetingItems.find((item) => item.id === id)?.summary;
      const keep = (kept: Meeting["summary"]) => {
        meetingItems = meetingItems.map((item) => (item.id === id ? { ...item, summary: kept } : item));
        meetingsNews();
      };
      return (async () => {
        meetingSumming = [id];
        meetingsNews();
        await later(2500);
        if (!had) keep({ ...summary, topics: [], decisions: [], openQuestions: [], draft: true });
        await later(3500);
        meetingSumming = [];
        keep(summary);
      })();
    }
    case "meeting_translate": {
      // `?translate=plan` (or offline, failed) fails that way.
      const { id, locale } = args as { id: number; locale: "ru" };
      return new Promise((done, failed) =>
        setTimeout(() => {
          if (query.has("translate")) return failed(query.get("translate"));
          meetingItems = meetingItems.map((item) => {
            if (item.id !== id || !item.summary) return item;
            const { translations, ...original } = item.summary;
            const told: Meeting["summary"] = {
              ...original,
              language: locale,
              tldr: "Новая версия выйдет после пятничных результатов проверки. Дизайн готов.",
              topics: [{ title: "Новая версия", points: [{ text: "Дизайн готов, осталась только проверка.", startMs: 9000 }] }],
              decisions: [{ text: "На проверку даётся два дня.", startMs: 19_000 }],
              nextSteps: [{ action: "Отправить результат проверки", owner: "Вы", due: "в пятницу", startMs: 19_000 }],
              openQuestions: [{ text: "В какой день выйдет новая версия?", startMs: 2000 }],
            };
            return { ...item, summary: { ...item.summary, translations: { ...translations, [locale]: told } } };
          });
          done(undefined);
        }, 1800),
      );
    }
    case "meeting_ask": {
      if (query.has("ask")) throw query.get("ask");
      const { id, question, command } = args as { id: number; question: string; command: MeetingCommand | null };
      const answer: MeetingAnswer = command
        ? { question, command, answer: "Salom! Bugungi suhbat uçun rahmat. Kelişganimizdek, sinov ikki kun davom etadi va juma kuni natijani yuboraman.\n\nSavol bölsa, yozing.", moments: [19_000] }
        : question
        ? { question, answer: "Juma kuni: sinov ikki kun davom etadi, natijani siz yuborasiz.", moments: [16_000, 19_000] }
        : { question, answer: "- Hozir sinov muddati haqida gapirilyapti.\n- Sizdan juma kuni natijani yuboriş söraldi.\n- Dizayn tayyor.", moments: [9000, 19_000] };
      return new Promise((done) =>
        setTimeout(() => {
          meetingItems = meetingItems.map((item) => (item.id === id ? { ...item, answers: [...item.answers, answer] } : item));
          done(undefined);
        }, 2200),
      );
    }
    case "assistants":
      return { here: devAssistants, snippet: '{ "mcpServers": { "yozma": {} } }', last: { client: "claude-code", at: now - 3 * 60_000 } };
    case "assistant_connect": {
      // `?mcp=fail` fails.
      const { id, on } = args as { id: string; on: boolean };
      return new Promise((done, failed) =>
        setTimeout(() => {
          if (query.get("mcp") === "fail") return failed("failed");
          devAssistants = devAssistants.map((one) => (one.id === id ? { ...one, connected: on } : one));
          done(undefined);
        }, 900),
      );
    }
    case "assistant_signals":
      return devSignals;
    case "assistant_signals_set":
      // `?signals=fail` fails.
      if (query.get("signals") === "fail") throw "failed";
      devSignals = (args as { on: boolean }).on;
      return undefined;
    case "recalls":
      return recallItems;
    case "recalls_clear":
      recallItems = [];
      return undefined;
    case "recall_ask": {
      // `?recall=plan` (or quota, none, offline, signed_out) fails that way.
      const fail = query.get("recall");
      const { question } = args as { question: string };
      const places = meetingItems.slice(0, 2).map(({ id, title, startedAt, turns }, index) => ({ meeting: id, title, startedAt, startMs: index === 0 ? (turns.at(-1)?.startMs ?? null) : null }));
      return new Promise((done, failed) =>
        setTimeout(() => {
          if (fail) return failed(fail);
          recallItems = [...recallItems, { id: Date.now(), question, answer: "Oxirgi kelişuv: ön ikki million söm, yarmi oldindan. Uni 21-dekabrdagi uçraşuvda Aziz aytgan, undan oldin ön beş million haqida gapirilgan edi.", sources: places }];
          done(undefined);
        }, 2200),
      );
    }
    case "calendar_state":
      return { links: calendars, events: calendars.length > 0 ? calendarEvents : [], reading: false };
    case "calendar_add": {
      const { link } = args as { link: string };
      const fails = { bad: "bad_link", offline: "offline", gone: "gone", page: "not_calendar" };
      const failed = Object.entries(fails).find(([word]) => link.includes(word))?.[1];
      return new Promise((done, fail) =>
        setTimeout(() => {
          if (failed) return fail(failed);
          calendars = [...calendars, { id: Math.max(0, ...calendars.map((one) => one.id)) + 1, name: "Yangi kalendar", host: "calendar.google.com", problem: null }];
          done(undefined);
        }, 1200),
      );
    }
    case "calendar_remove":
      calendars = calendars.filter((one) => one.id !== (args as { id: number }).id);
      return undefined;
    case "calendar_join":
      if (query.has("fail")) throw query.get("fail");
      return undefined;
    case "meeting_delete":
      meetingItems = meetingItems.filter((item) => item.id !== (args as { id: number }).id);
      return undefined;
    case "file_history":
      return fileItems;
    case "delete_file_history_item":
      fileItems = fileItems.filter((item) => item.id !== (args as { id: number }).id);
      return undefined;
    case "clear_file_history":
      fileItems = [];
      return undefined;
    case "take_opened_file": {
      const path = opened;
      opened = null;
      return path;
    }
    case "history_sync":
      if (sync === null) throw "signed_out";
      return {
        state: sync === "free" ? "not_on_plan" : sync === "waiting" ? "waiting" : sync === "on" ? "on" : "off",
        code: sync === "waiting" ? "482913" : null,
        waiting: sync === "on" ? [{ deviceId: "d-2", platform: "android", registeredAt: now }] : [],
        recovery: true,
        items: 1284,
        limitItems: 10000,
        meetings: query.get("meetings") ?? "on",
      };
    case "history_sync_on":
      return { kind: "first", recoveryCode: "K7M2-QXAB-4ZTR-9PLW-HN3C-E6YD-RU5S-VB2F", code: null };
    case "history_sync_new_code":
      return "TQ4M-8XNA-WZ3K-P7RC-JD2E-5LHY-UB6V-SG9F";
    case "history_sync_approve":
    case "history_sync_meetings":
    case "history_sync_recover":
    case "history_sync_off":
    case "history_sync_start_over":
      return undefined;
    case "file_cancel":
    case "copy_text":
    case "mic_test_start":
    case "mic_test_stop":
    case "open_mic_settings":
    case "shortcut_capture_start":
    case "shortcut_capture_stop":
    case "open_keyboard_settings":
      return undefined;
    case "shortcut_capture_take":
      return null;
    // `?mac` shows the Mac's windows: `=old` with one switch, `=new` as on macOS 27.3, `=chosen` with only
    // some apps allowed there, `=blocked` or `=asking` for the microphone, `=misplaced`.
    case "system_access": {
      const mac = query.get("mac") ?? "";
      // `?linux` is X11, where nothing is asked, and `?linux=wayland` is the other one.
      const allowed = Date.now() > typingGivenAt || (!["old", "new", "chosen", "asking"].includes(mac) && query.get("linux") !== "wayland");
      return {
        typing: allowed ? "all" : mac === "chosen" ? "chosen" : "no",
        picker: ["new", "chosen", "asking"].includes(mac),
        mic: mac === "blocked" ? "blocked" : mac === "asking" ? "not_asked" : "given",
        misplaced: mac === "misplaced",
      } satisfies SystemAccess;
    }
    case "first_try":
      return undefined;
    case "ask_for_typing":
      // `&slow` leaves the help on the screen.
      if (!query.has("slow")) typingGivenAt = Date.now() + 2500;
      return undefined;
    case "open_again":
      return undefined;
    case "fn_key_free":
      return query.get("fn") !== "busy";
    default:
      throw new Error(`no stand-in for ${command}`);
  }
}, { shouldMockEvents: true });
