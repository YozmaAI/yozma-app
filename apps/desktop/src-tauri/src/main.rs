#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! The Windows app: a tray icon around the dictation core, plus the Hub window.
//!
//! The core does not depend on anything here. The WebView2 behind the Hub costs hundreds of
//! megabytes, so it exists only while the Hub is open and is destroyed when it closes.

mod bar_card;
mod call_card;
mod gift;
mod guide_card;
mod help;
mod hub_window;
mod news;
mod popup;
mod updates;
mod uses;

use serde::{Deserialize, Serialize};
#[cfg_attr(target_os = "macos", allow(unused_imports))]
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, RunEvent, State, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_notification::NotificationExt;
use updates::Updates;
use yozma_app::assistants::connect::{self, Assistant, Places};
use yozma_app::assistants::{self, MCP_SETTING};
use yozma_app::recall::Recalled;
use yozma_app::{
    ASSISTANT_KEY_SETTING, ASSISTANT_VOICE_SETTING, Account, App, AppConfig, AudioChoice, CalendarNews, CalendarProblem, CloudLink,
    DEFAULT_ASSISTANT_KEY, DictationKey, ErrorKind, ExcerptPart, FileError, FileInput, FileProgress, FileReadError, FoundIn, HistorySync,
    HistorySyncError, LENGTH_SETTING, LoginCheck, MeetingError, MeetingFound, MeetingNews, MeetingRow, MeetingTurn, MicPermission,
    OPEN_HUB_LINK, Provider, REMIND_SETTING, Referral, SUMMARY_SETTING, StartError, SttChoice, SyncDetails, TITLE_SETTING, TurnedOn,
    WISHES_SETTING, find, forward_deep_link, mic_permission, opened_files, page_in_link,
};
use yozma_core::Locale;
use yozma_core::library::NoteMeta;
use yozma_core::ports::SessionStore;
use yozma_core::settings::{Cleanup, Retention};
use yozma_core::transforms::Transform;
use yozma_store::reminders::{Reminder, Reminders, reminder_line};
use yozma_store::{NoteRow, USAGE_COUNTS_SETTING};
use yozma_text::{ApostropheStyle, DictionaryEntry, LocalTime, Repeat, Script, TermKind, TextStyle, find_spoken_time};
use yozma_win::system::{register_url_scheme, set_run_at_login, show_error};

pub(crate) const HUB_LABEL: &str = "hub";
const HISTORY_ROWS: u32 = 500;
const MAX_MIC_NAME: usize = 256;
const MAX_TRANSFORM_KEY: usize = 64;
const MAX_WISHES_CHARS: usize = 500;
const LATENCY_WINDOW: u32 = 100;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SessionDto {
    id: String,
    state: String,
    started_at_ms: u64,
    word_count: u32,
    app_category: String,
    error_code: Option<String>,
    release_to_text_ms: Option<u64>,
    duration_ms: u64,
    text: Option<String>,
    has_audio: bool,
    original: Option<String>,
    hands_free: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LatencyDto {
    count: u32,
    p50_ms: u64,
    p95_ms: u64,
}

#[derive(Serialize)]
struct SettingsDto {
    language_hints: String,
    script: &'static str,
    apostrophe: &'static str,
    locale: &'static str,
    retention: &'static str,
    bar_position: &'static str,
    sounds: &'static str,
    save_audio: &'static str,
    /// Changed only through `voice_donation_set`, after the backend has the answer.
    voice_donation: &'static str,
    /// Learning a word when someone fixes a dictation in the field right after it.
    dictionary_learning: String,
    /// Whether how often each part of Yozma is used is counted and sent, as numbers only.
    usage_counts: String,
    kotib_detect: String,
    /// Whether a meeting in the calendar is reminded of.
    kotib_remind: String,
    /// Whether a meeting is summed up as soon as it ends.
    kotib_summary: String,
    /// Whether a meeting without a name gets one as it ends.
    kotib_title: String,
    /// `short`, `normal` or `detailed`: how long summaries are.
    kotib_length: String,
    /// What the person wants of every summary, in their own words.
    kotib_wishes: String,
    /// Whether the person's AI assistants may read the summaries of their meetings.
    kotib_mcp: String,
    theme: String,
    mic_device: String,
    hotkey: String,
    /// Whether another key talks to the coding assistant that is open, and which key that is.
    assistant_voice: String,
    assistant_key: String,
    launch_at_login: String,
    new_alphabet_keyboard: String,
    style_personal: &'static str,
    style_work: &'static str,
    style_email: &'static str,
    style_other: &'static str,
    style_own: String,
    cleanup: &'static str,
    transforms_enabled: &'static str,
    transform_auto: String,
    onboarded: bool,
    /// Words shown while speaking, where the plan has them (Plus and up).
    live_text: &'static str,
    /// "device" or "cloud": which model hears first, where the plan has the cloud model.
    speech_engine: &'static str,
    /// This build hears on the computer (`local-stt`), so the two settings above mean something.
    on_device: bool,
}

#[derive(Serialize)]
struct MicDeviceDto {
    id: String,
    name: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct StatsDto {
    words: u64,
    speaking_ms: u64,
    days: Vec<i64>,
    voice_profile_words: u64,
}

#[derive(Serialize)]
struct DayDto {
    day: i64,
    words: u64,
}

#[derive(Serialize)]
struct AppUseDto {
    category: String,
    words: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct InsightsDto {
    words: u64,
    speaking_ms: u64,
    fixes: u64,
    dictionary_fixes: u64,
    /// Words said in each local hour of the day, midnight first.
    hours: Vec<u64>,
    /// How many words open the voice profile.
    voice_profile_words: u64,
    saved_hours: f64,
    days: Vec<DayDto>,
    apps: Vec<AppUseDto>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DictionaryWordDto {
    term: String,
    sounds_like: Vec<String>,
    /// The Hub only tells apart what someone wrote from what came with the app.
    source: &'static str,
}

impl From<DictionaryEntry> for DictionaryWordDto {
    fn from(entry: DictionaryEntry) -> Self {
        Self { source: if entry.kind == TermKind::User { "user" } else { "seed" }, term: entry.term, sounds_like: entry.sounds_like }
    }
}

/// A word Yozma learned from a fix, or one it was sure of but had no room for on the plan.
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct LearnedWordDto {
    term: String,
    /// What was heard instead; empty when only the spelling was learned.
    heard: String,
    /// False when a word already there only learned another way it gets misheard.
    new_word: bool,
}

/// Sent to the Hub when a fix taught the dictionary words, for its note with Undo.
const WORD_LEARNED: &str = "word-learned";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ImportedWordDto {
    term: String,
    sounds_like: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct NoteDto {
    id: i64,
    body: String,
    created_at: i64,
    updated_at: i64,
    /// Milliseconds since 1970, UTC.
    remind_at: Option<i64>,
    /// "daily" or "weekly", only with a reminder.
    repeat: Option<&'static str>,
    done: bool,
    pinned: bool,
}

impl From<NoteRow> for NoteDto {
    fn from(row: NoteRow) -> Self {
        Self {
            id: row.id,
            body: row.body,
            created_at: row.created_at,
            updated_at: row.updated_at,
            remind_at: row.meta.remind_at,
            repeat: row.meta.repeat.map(Repeat::as_str),
            done: row.meta.done,
            pinned: row.meta.pinned,
        }
    }
}

/// A moment on the computer's own clock, as the Hub reads it.
#[derive(Serialize, Deserialize)]
struct LocalTimeDto {
    year: i32,
    month: u32,
    day: u32,
    hour: u32,
    minute: u32,
}

/// A time said in a note, for the Hub to offer as its reminder.
#[derive(Serialize)]
struct SpokenTimeDto {
    at: LocalTimeDto,
    repeat: Option<&'static str>,
}

#[derive(Serialize)]
struct SnippetDto {
    id: i64,
    trigger: String,
    body: String,
}

#[derive(Serialize)]
struct TransformDto {
    key: String,
    name: String,
    custom: bool,
    digit: Option<u8>,
    prompt: String,
}

impl From<Transform> for TransformDto {
    fn from(transform: Transform) -> Self {
        Self { key: transform.key, name: transform.name, custom: transform.custom, digit: transform.digit, prompt: transform.prompt }
    }
}

#[derive(Serialize)]
struct MicLevelDto {
    level: f32,
    failure: Option<&'static str>,
    listening: &'static str,
}

#[derive(Serialize)]
struct KeyStateDto {
    held: bool,
    presses: u32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AuthStateDto {
    /// False when dictation does not go through the backend, as with a local key in development.
    available: bool,
    signed_in: bool,
    /// `cancelled` or `failed`, about the login that just ended.
    login_problem: Option<&'static str>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AccountDto {
    display_name: Option<String>,
    email: Option<String>,
    plan: String,
    plan_until: Option<u64>,
    used_words: u64,
    limit_words: Option<u64>,
    period: String,
    /// When the words of this week or month start over, in milliseconds since the epoch.
    resets_at: u64,
    payments_enabled: bool,
    runpay_enabled: bool,
    /// The plan RunPay renews each month, while it still will. `None` when nothing renews.
    renewing_plan: Option<String>,
    /// Referral discounts waiting for the next payment, and their percent. 0 when none.
    referral_discount_available: u64,
    referral_discount_percent: u64,
    free_tier: bool,
    allowed: bool,
    voice_donation_enabled: bool,
    /// `info` or `maintenance`, with the text, while the owner has one up.
    announcement: Option<AnnouncementDto>,
    update_required: bool,
    /// The place in line while the account waits to be let in.
    waitlist_position: Option<u64>,
    /// This account went through the setup on a computer before, here or elsewhere.
    onboarded_desktop: bool,
    /// How many words of their own the plan keeps in the dictionary. `None` is no limit.
    dictionary_words: Option<u32>,
    /// Files and voice messages to text. `None` when the backend did not say.
    files: Option<bool>,
    /// Seconds of files left this month. `None` is no limit, or not known.
    file_seconds_left: Option<u64>,
    /// News on Telegram: `none` when there is no bot to offer, else `off`, `paused` or `on`.
    telegram: &'static str,
}

#[derive(Serialize)]
struct AnnouncementDto {
    kind: String,
    text: String,
}

impl From<Account> for AccountDto {
    fn from(account: Account) -> Self {
        Self {
            display_name: account.display_name,
            email: account.email,
            plan: account.plan,
            plan_until: account.plan_until,
            used_words: account.quota.used_words,
            limit_words: account.quota.limit_words,
            period: account.quota.period,
            resets_at: account.quota.resets_at,
            payments_enabled: account.payments_enabled,
            runpay_enabled: account.runpay_enabled,
            renewing_plan: account.subscription.filter(|sub| sub.renewing).map(|sub| sub.plan),
            referral_discount_available: account.referral_discount.as_ref().map_or(0, |discount| discount.available),
            referral_discount_percent: account.referral_discount.as_ref().map_or(0, |discount| discount.percent),
            free_tier: account.access.free_tier,
            allowed: account.access.allowed,
            voice_donation_enabled: account.voice_donation_enabled,
            announcement: account.announcement.map(|note| AnnouncementDto { kind: note.kind, text: note.text }),
            update_required: account.update_required,
            waitlist_position: account.waitlist.map(|place| place.position),
            onboarded_desktop: account.onboarded.desktop,
            files: account.entitlements.as_ref().map(|entitlements| entitlements.features.files),
            file_seconds_left: account.entitlements.as_ref().and_then(|entitlements| entitlements.file_seconds_left()),
            telegram: match account.telegram {
                telegram if telegram.linked && telegram.on => "on",
                telegram if telegram.linked => "paused",
                telegram if telegram.available => "off",
                _ => "none",
            },
            dictionary_words: account.entitlements.and_then(|entitlements| entitlements.limits.dictionary_terms),
        }
    }
}

#[derive(Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
enum LoginCheckDto {
    Verified { account: Box<AccountDto> },
    NoLogin,
    NoAnswer,
}

/// Errors reach the Hub as a plain string, already free of any text the user dictated.
/// What the Hub reads when a new word does not fit the plan. The same text is in `words.ts`.
const DICTIONARY_FULL: &str = "DICTIONARY_FULL";

fn describe(error: impl std::fmt::Display) -> String {
    error.to_string()
}

fn cloud<'a>(app: &'a State<'_, App>) -> Result<&'a CloudLink, String> {
    app.cloud().ok_or_else(|| "this build does not use the backend".to_string())
}

/// One file at a time: the stop switch of the one being turned into text.
#[derive(Default)]
struct FileJob(std::sync::Mutex<Option<Arc<AtomicBool>>>);

/// A file is being turned into text.
pub(crate) fn is_transcribing(handle: &AppHandle) -> bool {
    handle.state::<FileJob>().0.lock().unwrap().is_some()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FileDoneDto {
    text: String,
    seconds: u64,
    seconds_left: Option<u64>,
    /// Its place in the Files page's history, or null when nothing is kept.
    history_id: Option<i64>,
}

/// One file in the Files page's history.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FileHistoryDto {
    id: i64,
    name: String,
    seconds: u64,
    created_at: u64,
    text: String,
}

/// How many files the Files page lists. Older ones stay until the retention period takes them.
const FILE_HISTORY_LIMIT: u32 = 500;

/// `code` is one of plan, quota, too_long, unsupported, broken, empty, cancelled, offline,
/// signed_out, busy and failed. `text` is what came back before a stop.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FileFailDto {
    code: &'static str,
    text: String,
    seconds: u64,
    left: u64,
}

impl FileFailDto {
    fn code(code: &'static str) -> Self {
        Self { code, text: String::new(), seconds: 0, left: 0 }
    }
}

impl From<FileError> for FileFailDto {
    fn from(error: FileError) -> Self {
        match error {
            FileError::Unreadable(FileReadError::Unsupported) => Self::code("unsupported"),
            FileError::Unreadable(FileReadError::Broken(detail)) => {
                log::warn!("a file could not be read: {detail}");
                Self::code("broken")
            }
            FileError::Empty => Self::code("empty"),
            FileError::TooLong { seconds, left } => Self { code: "too_long", text: String::new(), seconds, left },
            FileError::Cancelled { text } => Self { text, ..Self::code("cancelled") },
            FileError::Cloud { kind, text } => Self { text, ..Self::code(cloud_code(kind)) },
        }
    }
}

fn cloud_code(kind: ErrorKind) -> &'static str {
    match kind {
        ErrorKind::PlanRequired | ErrorKind::AccessRestricted => "plan",
        ErrorKind::QuotaExceeded => "quota",
        ErrorKind::Offline | ErrorKind::Timeout => "offline",
        ErrorKind::AuthExpired => "signed_out",
        _ => "failed",
    }
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct FileProgressDto {
    /// reading, then sending.
    stage: &'static str,
    part: u32,
    parts: u32,
    seconds: u64,
}

/// A file dropped on the Hub: Tauri hands over its path.
#[tauri::command]
async fn file_transcribe_path(handle: AppHandle, app: State<'_, App>, path: String) -> Result<FileDoneDto, FileFailDto> {
    run_file_job(handle, &app, FileInput::Path(PathBuf::from(path))).await
}

/// A file picked in the Hub, read there: the bytes come as the body, the extension and the file's
/// name in headers. The name is percent-encoded there, since a header carries ASCII only.
#[tauri::command]
async fn file_transcribe_bytes(
    handle: AppHandle,
    app: State<'_, App>,
    request: tauri::ipc::Request<'_>,
) -> Result<FileDoneDto, FileFailDto> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err(FileFailDto::code("unsupported"));
    };
    let extension = request
        .headers()
        .get("x-file-extension")
        .and_then(|value| value.to_str().ok())
        .map(|value| value.trim_start_matches('.').to_ascii_lowercase())
        .unwrap_or_default();
    let name = request.headers().get("x-file-name").and_then(|value| value.to_str().ok()).map(percent_decode).unwrap_or_default();
    run_file_job(handle, &app, FileInput::Bytes { bytes: bytes.clone(), extension, name }).await
}

/// `encodeURIComponent` undone. Whatever does not decode stays as it came.
fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let hex = |at: usize| bytes.get(at).and_then(|byte| (*byte as char).to_digit(16));
        match (bytes[index], hex(index + 1), hex(index + 2)) {
            (b'%', Some(high), Some(low)) => {
                out.push((high * 16 + low) as u8);
                index += 3;
            }
            (byte, _, _) => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_string())
}

/// How many meetings the Kotib page lists.
const MEETINGS_LIMIT: u32 = 500;
/// Said to the Hub with each sentence of the meeting under way, and when one begins or ends.
const MEETING_SAID: &str = "meeting-said";
const MEETINGS_CHANGED: &str = "meetings-changed";
const CALENDAR_CHANGED: &str = "calendar-changed";

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct MeetingTurnDto {
    /// `you` or `them`.
    side: &'static str,
    start_ms: u64,
    text: String,
    /// Which of the others it was, from 1, when they could be told apart.
    person: Option<u32>,
}

impl From<MeetingTurn> for MeetingTurnDto {
    fn from(turn: MeetingTurn) -> Self {
        Self { side: turn.side.as_str(), start_ms: turn.start_ms, text: turn.text, person: turn.person }
    }
}

#[derive(Serialize, Clone)]
struct MeetingSaidDto {
    id: i64,
    turn: MeetingTurnDto,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MeetingStateDto {
    available: bool,
    recording: Option<i64>,
    finishing: Option<i64>,
    mic_problem: Option<&'static str>,
    only_mic: bool,
    /// A summary is being written for these.
    summarizing: Vec<i64>,
    /// And a name for these.
    naming: Vec<i64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MeetingRowDto {
    id: i64,
    title: String,
    started_at: u64,
    ended_at: Option<u64>,
    preview: String,
}

#[derive(Serialize)]
struct MeetingPersonDto {
    person: u32,
    name: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MeetingDto {
    id: i64,
    title: String,
    notes: String,
    started_at: u64,
    ended_at: Option<u64>,
    turns: Vec<MeetingTurnDto>,
    /// Those who were given a name.
    people: Vec<MeetingPersonDto>,
    /// Names of those the calendar says were invited.
    guests: Vec<String>,
    summary: Option<serde_json::Value>,
    answers: Vec<serde_json::Value>,
}

/// Whether Kotib is shown here: the backend opens it account by account, and builds made for trying
/// things always show it. What it said last is kept, for a start without a network.
#[derive(Default)]
struct KotibGate {
    open: AtomicBool,
    watching: OnceLock<()>,
}

const KOTIB_OPEN: &str = "kotib_open";

fn kotib_shown(handle: &AppHandle) -> bool {
    handle.state::<KotibGate>().open.load(Ordering::SeqCst)
}

fn open_kotib(handle: &AppHandle, open: bool) {
    // Hearing the other side of a call is not written for Linux yet.
    if cfg!(target_os = "linux") {
        return;
    }
    let (gate, core) = (handle.state::<KotibGate>(), handle.state::<App>());
    let open = open || cfg!(debug_assertions) || cfg!(feature = "dev-sources");
    let state = core.meetings().state();
    // A meeting being written down needs its page until it ends. The next answer closes it.
    if !state.available || (!open && state.recording.is_some()) || gate.open.swap(open, Ordering::SeqCst) == open {
        return;
    }
    core.set_meeting_key(open);
    let _ = handle.emit(MEETINGS_CHANGED, ());
    if open {
        gate.watching.get_or_init(|| watch_for_meetings(handle, &core));
    }
}

/// Calls that begin and end, and what the calendar has next. For as long as Yozma runs.
fn watch_for_meetings(handle: &AppHandle, core: &App) {
    let for_card = handle.clone();
    core.meetings().watch_calls(move |news| {
        if kotib_shown(&for_card) && for_card.state::<App>().flags().allows(yozma_app::flags::KOTIB_CALLS) {
            call_card::tell(&for_card, news);
        }
    });
    let for_card = handle.clone();
    core.calendars().watch(move |news| {
        if !kotib_shown(&for_card) {
            return;
        }
        if news == CalendarNews::Changed {
            let _ = for_card.emit(CALENDAR_CHANGED, ());
        }
        call_card::tell_of_meeting(&for_card, news);
    });
}

#[tauri::command(async)]
fn meeting_state(handle: AppHandle, app: State<'_, App>) -> MeetingStateDto {
    let state = app.meetings().state();
    MeetingStateDto {
        available: state.available && kotib_shown(&handle),
        recording: state.recording,
        finishing: state.finishing,
        mic_problem: state.mic_problem.map(|code| code.as_str()),
        only_mic: state.only_mic,
        summarizing: app.being_summarized(),
        naming: app.being_named(),
    }
}

/// Fails with unavailable, busy, no_sound or storage. Opening the devices can take a second.
#[tauri::command(async)]
fn meeting_start(handle: AppHandle, app: State<'_, App>) -> Result<i64, &'static str> {
    if !kotib_shown(&handle) {
        return Err(MeetingError::Unavailable.as_str());
    }
    app.meetings().start().map_err(MeetingError::as_str)
}

#[tauri::command(async)]
fn meeting_stop(app: State<'_, App>) {
    app.meetings().stop();
}

#[tauri::command(async)]
fn meetings(app: State<'_, App>) -> Result<Vec<MeetingRowDto>, String> {
    let rows = app.store().meetings(MEETINGS_LIMIT).map_err(describe)?;
    let dto = |row: MeetingRow| MeetingRowDto {
        id: row.id,
        title: row.title,
        started_at: row.started_at_ms,
        ended_at: row.ended_at_ms,
        preview: row.preview,
    };
    Ok(rows.into_iter().map(dto).collect())
}

#[derive(Serialize)]
struct ExcerptPartDto {
    text: String,
    found: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MeetingFoundDto {
    id: i64,
    title: Vec<ExcerptPartDto>,
    started_at: u64,
    ended_at: Option<u64>,
    /// `notes`, `summary`, `text` or `ask`.
    found_in: Option<&'static str>,
    excerpt: Vec<ExcerptPartDto>,
    start_ms: Option<u64>,
}

/// The meetings with all these words in them, however they are spelled.
#[tauri::command(async)]
fn meetings_find(app: State<'_, App>, typed: String) -> Result<Vec<MeetingFoundDto>, String> {
    let parts = |parts: Vec<ExcerptPart>| parts.into_iter().map(|part| ExcerptPartDto { text: part.text, found: part.found }).collect();
    let dto = |found: MeetingFound| MeetingFoundDto {
        id: found.id,
        title: parts(found.title),
        started_at: found.started_at_ms,
        ended_at: found.ended_at_ms,
        found_in: found.found_in.map(FoundIn::as_str),
        excerpt: parts(found.excerpt),
        start_ms: found.start_ms,
    };
    Ok(find::find(app.store(), &typed, MEETINGS_LIMIT).map_err(describe)?.into_iter().map(dto).collect())
}

#[tauri::command(async)]
fn meeting(app: State<'_, App>, id: i64) -> Result<Option<MeetingDto>, String> {
    let found = app.store().meeting(id).map_err(describe)?;
    Ok(found.map(|meeting| MeetingDto {
        id: meeting.id,
        title: meeting.title,
        notes: meeting.notes,
        started_at: meeting.started_at_ms,
        ended_at: meeting.ended_at_ms,
        turns: meeting.turns.into_iter().map(MeetingTurnDto::from).collect(),
        people: meeting.people.into_iter().map(|one| MeetingPersonDto { person: one.person, name: one.name }).collect(),
        guests: meeting.guests.and_then(|guests| serde_json::from_str(&guests).ok()).unwrap_or_default(),
        answers: meeting.answers.iter().filter_map(|said| serde_json::from_str(said).ok()).collect(),
        summary: meeting.summary.and_then(|summary| serde_json::from_str(&summary).ok()),
    }))
}

#[tauri::command]
fn meeting_set_title(app: State<'_, App>, id: i64, title: String) -> Result<(), String> {
    app.store().set_meeting_title(id, &title).map_err(describe)
}

#[tauri::command]
fn meeting_set_notes(app: State<'_, App>, id: i64, notes: String) -> Result<(), String> {
    app.store().set_meeting_notes(id, &notes).map_err(describe)
}

#[derive(Serialize)]
struct CalendarLinkDto {
    id: i64,
    name: String,
    host: String,
    /// `offline`, `gone` or `not_calendar`.
    problem: Option<&'static str>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CalendarEventDto {
    id: String,
    title: String,
    start_at: u64,
    end_at: u64,
    can_join: bool,
    guests: Vec<String>,
}

#[derive(Serialize)]
struct CalendarStateDto {
    links: Vec<CalendarLinkDto>,
    events: Vec<CalendarEventDto>,
    reading: bool,
}

/// The calendars Kotib reads, and the meetings of the week ahead in them.
#[tauri::command(async)]
fn calendar_state(app: State<'_, App>) -> CalendarStateDto {
    let state = app.calendars().state();
    let link = |row: yozma_app::CalendarRow| CalendarLinkDto {
        id: row.id,
        name: row.name,
        host: row.host,
        problem: row.problem.map(CalendarProblem::as_str),
    };
    CalendarStateDto {
        links: state.links.into_iter().map(link).collect(),
        events: state
            .events
            .into_iter()
            .filter(|event| event.meeting)
            .map(|event| CalendarEventDto {
                can_join: event.join_url.is_some(),
                id: event.id,
                title: event.title,
                start_at: event.start_ms,
                end_at: event.end_ms,
                guests: event.guests,
            })
            .collect(),
        reading: state.reading,
    }
}

/// Fails with bad_link, offline, gone, not_calendar, full, known or failed.
#[tauri::command]
async fn calendar_add(handle: AppHandle, app: State<'_, App>, link: String) -> Result<(), &'static str> {
    app.calendars().add(&link).await.map_err(CalendarProblem::as_str)?;
    let _ = handle.emit(CALENDAR_CHANGED, ());
    Ok(())
}

#[tauri::command(async)]
fn calendar_remove(handle: AppHandle, app: State<'_, App>, id: i64) {
    app.calendars().remove(id);
    let _ = handle.emit(CALENDAR_CHANGED, ());
}

/// Opens the link of a meeting in the calendar, by its id there: the page never gives an address.
#[tauri::command(async)]
fn calendar_join(app: State<'_, App>, id: String) {
    if let Some(url) = app.calendars().join_url(&id) {
        yozma_win::system::open_uri(&url);
    }
}

/// Names one of the others in everything they said. An empty name takes the name away.
#[tauri::command(async)]
fn meeting_person_name(handle: AppHandle, app: State<'_, App>, id: i64, person: u32, name: String) -> Result<(), String> {
    app.store().name_meeting_person(id, person, &name).map_err(describe)?;
    let _ = handle.emit(MEETINGS_CHANGED, ());
    Ok(())
}

/// Two numbers were one person: all that `from` said becomes `into`'s.
#[tauri::command(async)]
fn meeting_people_merge(handle: AppHandle, app: State<'_, App>, id: i64, from: u32, into: u32) -> Result<(), String> {
    app.store().merge_meeting_people(id, from, into).map_err(describe)?;
    let _ = handle.emit(MEETINGS_CHANGED, ());
    Ok(())
}

/// Fails with plan, quota, limit, offline, signed_out, not_ready or failed. Written in the Hub's
/// language. `template` is the kind of meeting. The Hub reads the meeting again when a draft is
/// there, and when the whole summary is.
#[tauri::command]
async fn meeting_summarize(handle: AppHandle, app: State<'_, App>, id: i64, template: String) -> Result<(), &'static str> {
    let locale = app.store().settings().locale;
    let changed = || {
        let _ = handle.emit(MEETINGS_CHANGED, ());
    };
    let done = app.summarize_meeting(id, &template, locale, changed).await;
    changed();
    done
}

/// Fails as `meeting_summarize` does. Its summary in another language, kept beside it.
#[tauri::command]
async fn meeting_translate(handle: AppHandle, app: State<'_, App>, id: i64, locale: String) -> Result<(), &'static str> {
    let to = yozma_core::Locale::parse(&locale).ok_or("failed")?;
    app.translate_summary(id, to).await?;
    let _ = handle.emit(MEETINGS_CHANGED, ());
    Ok(())
}

/// Fails as `meeting_summarize` does. Whether its summary was of use, and nothing else.
#[tauri::command]
async fn meeting_rate(app: State<'_, App>, id: i64, useful: bool) -> Result<(), &'static str> {
    app.rate_summary(id, useful).await
}

/// Fails as `meeting_summarize` does. For a meeting without a name; one it has is left alone.
#[tauri::command]
async fn meeting_name(handle: AppHandle, app: State<'_, App>, id: i64) -> Result<(), &'static str> {
    let locale = app.store().settings().locale;
    let changed = || {
        let _ = handle.emit(MEETINGS_CHANGED, ());
    };
    let done = app.name_meeting(id, locale, changed).await;
    changed();
    done
}

/// A meeting has all its text: summed up at once, if the person wants that, and named.
fn sum_up_finished(handle: &AppHandle, id: i64) {
    let handle = handle.clone();
    tauri::async_runtime::spawn(async move {
        let app = handle.state::<App>();
        let locale = app.store().settings().locale;
        let changed = || {
            let _ = handle.emit(MEETINGS_CHANGED, ());
        };
        // A summary brings a name with it.
        app.summarize_finished(id, locale, changed).await;
        app.name_finished(id, locale, changed).await;
        changed();
    });
}

/// The same with a question, or a command in its place, also while the meeting goes on. Without
/// either: what was missed.
#[tauri::command]
async fn meeting_ask(
    handle: AppHandle,
    app: State<'_, App>,
    id: i64,
    question: String,
    command: Option<String>,
) -> Result<(), &'static str> {
    let locale = app.store().settings().locale;
    app.ask_meeting(id, &question, command, locale).await?;
    let _ = handle.emit(MEETINGS_CHANGED, ());
    Ok(())
}

/// Where an answer about all the meetings comes from.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RecallSourceDto {
    meeting: i64,
    title: String,
    started_at: u64,
    start_ms: Option<u64>,
}

#[derive(Serialize)]
struct RecallDto {
    id: i64,
    question: String,
    answer: String,
    sources: Vec<RecallSourceDto>,
}

/// What was asked about all the meetings, the oldest first.
#[tauri::command(async)]
fn recalls(app: State<'_, App>) -> Result<Vec<RecallDto>, String> {
    let store = app.store();
    let mut asked = Vec::new();
    for one in store.recalls().map_err(describe)? {
        let Ok(said) = serde_json::from_str::<Recalled>(&one.said) else { continue };
        let mut sources = Vec::new();
        for from in said.sources {
            if let Some(mark) = store.meeting_mark(&from.uid).map_err(describe)? {
                sources.push(RecallSourceDto {
                    meeting: mark.id,
                    title: mark.title,
                    started_at: mark.started_at_ms,
                    start_ms: from.start_ms,
                });
            }
        }
        asked.push(RecallDto { id: one.id, question: said.question, answer: said.answer, sources });
    }
    Ok(asked)
}

/// `utc_offset_minutes` as in `stats`: "last week" is the person's own.
#[tauri::command]
async fn recall_ask(app: State<'_, App>, question: String, utc_offset_minutes: i32) -> Result<(), &'static str> {
    let locale = app.store().settings().locale;
    app.ask_meetings(&question, locale, -utc_offset_minutes).await
}

#[tauri::command(async)]
fn recalls_clear(app: State<'_, App>) -> Result<(), String> {
    app.store().delete_recalls().map_err(describe)
}

#[derive(Serialize)]
struct AssistantDto {
    /// `claude-code`, `codex` or `claude`.
    id: &'static str,
    connected: bool,
}

#[derive(Serialize)]
struct AssistantsDto {
    /// Those on this computer.
    here: Vec<AssistantDto>,
    /// What goes into the settings of any other.
    snippet: String,
    /// Which one read something last, and when: `{ client, at }`.
    last: Option<serde_json::Value>,
}

/// The AI assistants that may read the summaries of meetings, once `kotib_mcp` is on.
#[tauri::command(async)]
fn assistants(app: State<'_, App>) -> Result<AssistantsDto, String> {
    let exe = std::env::current_exe().map_err(describe)?;
    let places = Places::here();
    let here = |places: &Places| {
        let found = Assistant::ALL.into_iter().filter(|one| places.has(*one));
        found.map(|one| AssistantDto { id: one.as_str(), connected: places.knows(one, &exe) }).collect()
    };
    let last = app.store().hub_setting(assistants::LAST_SETTING).map_err(describe)?;
    Ok(AssistantsDto {
        here: places.as_ref().map(here).unwrap_or_default(),
        snippet: connect::snippet(&exe),
        last: last.and_then(|last| serde_json::from_str(&last).ok()),
    })
}

/// Tells the assistant about Yozma, or takes that out again. Fails with not_found or failed.
#[tauri::command(async)]
fn assistant_connect(app: State<'_, App>, id: String, on: bool) -> Result<(), &'static str> {
    let assistant = Assistant::parse(&id).ok_or("not_found")?;
    let places = Places::here().ok_or("not_found")?;
    if !on {
        return places.disconnect(assistant);
    }
    places.connect(assistant, &std::env::current_exe().map_err(|_| "failed")?)?;
    app.store().count_use("kotib.mcp_connect");
    Ok(())
}

/// Whether Claude Code tells when it is done, for the bar to say so. `None` where there is no Claude Code.
#[tauri::command(async)]
fn assistant_signals() -> Option<bool> {
    Places::here()?.signals(&std::env::current_exe().ok()?)
}

/// Fails with not_found or failed.
#[tauri::command(async)]
fn assistant_signals_set(on: bool) -> Result<(), &'static str> {
    Places::here().ok_or("not_found")?.set_signals(&std::env::current_exe().map_err(|_| "failed")?, on)
}

/// One being recorded is stopped first.
#[tauri::command(async)]
fn meeting_delete(app: State<'_, App>, id: i64) -> Result<(), String> {
    if app.meetings().state().recording == Some(id) {
        app.meetings().stop();
    }
    app.store().delete_meeting(id).map_err(describe)
}

/// The files turned into text, newest first.
#[tauri::command]
fn file_history(app: State<'_, App>) -> Result<Vec<FileHistoryDto>, String> {
    let rows = app.store().file_history(FILE_HISTORY_LIMIT).map_err(describe)?;
    Ok(rows
        .into_iter()
        .map(|row| FileHistoryDto { id: row.id, name: row.name, seconds: row.seconds, created_at: row.created_at_ms, text: row.text })
        .collect())
}

#[tauri::command]
fn delete_file_history_item(app: State<'_, App>, id: i64) -> Result<(), String> {
    app.store().delete_file_transcript(id).map_err(describe)
}

#[tauri::command]
fn clear_file_history(app: State<'_, App>) -> Result<(), String> {
    app.store().clear_file_history().map_err(describe)
}

/// An audio file the system asked Yozma to open ("Open with", a double click on a voice message
/// saved from Telegram), waiting for the Hub to take it to the Files page.
#[derive(Default)]
struct OpenedFile(std::sync::Mutex<Option<PathBuf>>);

/// Told to the Hub when a file is waiting, so an open Hub takes it at once.
const FILE_OPENED: &str = "file-opened";

/// The file waiting for the Files page, once: taking it clears it.
#[tauri::command]
fn take_opened_file(opened: State<'_, OpenedFile>) -> Option<String> {
    opened.0.lock().unwrap().take().map(|path| path.to_string_lossy().into_owned())
}

/// On the main thread: the Hub comes to the front and goes to the Files page with this file. The
/// plan is asked there, the same as for a file dropped on the window.
fn hand_file_to_hub(handle: &AppHandle, path: PathBuf) {
    *handle.state::<OpenedFile>().0.lock().unwrap() = Some(path);
    open_hub(handle);
    let _ = handle.emit(FILE_OPENED, ());
}

/// Another Yozma is running: it gets the file this process was started with, or else is asked to
/// show its window. `false` when nothing is listening.
fn hand_to_running_app(file: Option<&Path>) -> bool {
    match file.and_then(opened_files::message_for) {
        Some(message) => forward_deep_link(&message),
        None => forward_deep_link(OPEN_HUB_LINK),
    }
}

#[tauri::command]
fn file_cancel(job: State<'_, FileJob>) {
    if let Some(cancel) = job.0.lock().unwrap().as_ref() {
        cancel.store(true, Ordering::Relaxed);
    }
}

async fn run_file_job(handle: AppHandle, app: &App, file: FileInput) -> Result<FileDoneDto, FileFailDto> {
    let link = app.cloud().ok_or(FileFailDto::code("signed_out"))?;
    // The plan's word first, so a free account hears so before a long file is read. The backend
    // checks again on every part.
    let account = link.account().await.map_err(|error| FileFailDto::code(cloud_code(error.kind)))?;
    let entitlements = account.entitlements;
    if entitlements.as_ref().is_some_and(|entitlements| !entitlements.features.files) {
        return Err(FileFailDto::code("plan"));
    }
    let seconds_left = entitlements.and_then(|entitlements| entitlements.file_seconds_left());

    let cancel = Arc::new(AtomicBool::new(false));
    {
        let job = handle.state::<FileJob>();
        let mut running = job.0.lock().unwrap();
        if running.is_some() {
            return Err(FileFailDto::code("busy"));
        }
        *running = Some(cancel.clone());
    }
    let worker = handle.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let progress = |step: FileProgress| {
            let dto = match step {
                FileProgress::Reading { seconds } => FileProgressDto { stage: "reading", part: 0, parts: 0, seconds },
                FileProgress::Sending { part, parts, seconds } => FileProgressDto { stage: "sending", part, parts, seconds },
            };
            let _ = worker.emit("file-progress", dto);
        };
        worker.state::<App>().transcribe_file(file, seconds_left, &progress, &cancel)
    })
    .await;
    *handle.state::<FileJob>().0.lock().unwrap() = None;
    let done = result.map_err(|error| {
        log::error!("the file job stopped: {error}");
        FileFailDto::code("failed")
    })??;
    Ok(FileDoneDto { text: done.text, seconds: done.seconds, seconds_left: done.seconds_left, history_id: done.history_id })
}

/// The history sync, for the privacy settings.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct HistorySyncDto {
    /// not_on_plan, off, waiting or on.
    state: &'static str,
    /// While waiting: the six digits to match on a device that has the key.
    code: Option<String>,
    waiting: Vec<WaitingDeviceDto>,
    recovery: bool,
    items: u64,
    limit_items: Option<u64>,
    /// Kotib's meetings: on, off, or locked when the plan does not have them on other computers. While the
    /// sync itself is off: whether they go once it is turned on. `None` where there is nothing to say.
    meetings: Option<&'static str>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WaitingDeviceDto {
    device_id: String,
    platform: String,
    registered_at: u64,
}

/// first (with the recovery code, shown once), joined, or waiting (with the digits).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TurnedOnDto {
    kind: &'static str,
    recovery_code: Option<String>,
    code: Option<String>,
}

/// plan, wrong_code, no_key, full, offline, signed_out or failed.
fn history_code(error: HistorySyncError) -> String {
    match error {
        HistorySyncError::NotOnPlan => "plan",
        HistorySyncError::WrongCode => "wrong_code",
        HistorySyncError::NoKey => "no_key",
        HistorySyncError::Full => "full",
        HistorySyncError::Cloud(error) if matches!(error.kind, ErrorKind::Offline | ErrorKind::Timeout) => "offline",
        HistorySyncError::Cloud(error) if error.kind == ErrorKind::AuthExpired => "signed_out",
        other => {
            log::warn!("history sync: {other}");
            "failed"
        }
    }
    .to_string()
}

#[tauri::command]
async fn history_sync(handle: AppHandle, app: State<'_, App>) -> Result<HistorySyncDto, String> {
    let link = cloud(&app)?;
    let sync = link.history_sync().await.map_err(history_code)?;
    let wanted = link.meeting_sync().await.map_err(history_code)?;
    let (HistorySync::Off { meetings: usage } | HistorySync::On(SyncDetails { meetings: usage, .. })) = &sync else {
        return Ok(sync_dto(sync, None));
    };
    let on = wanted.unwrap_or(matches!(sync, HistorySync::Off { .. }));
    let meetings = usage.filter(|_| kotib_shown(&handle)).map(|usage| match (usage.allowed, on) {
        (false, _) => "locked",
        (true, true) => "on",
        (true, false) => "off",
    });
    Ok(sync_dto(sync, meetings))
}

fn sync_dto(sync: HistorySync, meetings: Option<&'static str>) -> HistorySyncDto {
    let empty = |state| HistorySyncDto { state, code: None, waiting: Vec::new(), recovery: false, items: 0, limit_items: None, meetings };
    match sync {
        HistorySync::NotOnPlan => empty("not_on_plan"),
        HistorySync::Off { .. } => empty("off"),
        HistorySync::WaitingForApproval { code } => HistorySyncDto { code: Some(code), ..empty("waiting") },
        HistorySync::On(details) => HistorySyncDto {
            waiting: details
                .waiting
                .into_iter()
                .map(|device| WaitingDeviceDto {
                    device_id: device.device_id,
                    platform: device.platform,
                    registered_at: device.registered_at,
                })
                .collect(),
            recovery: details.recovery,
            items: details.usage.items,
            limit_items: details.usage.limit_items,
            ..empty("on")
        },
    }
}

#[tauri::command]
async fn history_sync_on(handle: AppHandle, app: State<'_, App>) -> Result<TurnedOnDto, String> {
    Ok(match cloud(&app)?.turn_on_history_sync(kotib_shown(&handle)).await.map_err(history_code)? {
        TurnedOn::First { recovery_code } => TurnedOnDto { kind: "first", recovery_code: Some(recovery_code), code: None },
        TurnedOn::Joined => TurnedOnDto { kind: "joined", recovery_code: None, code: None },
        TurnedOn::WaitingForApproval { code } => TurnedOnDto { kind: "waiting", recovery_code: None, code: Some(code) },
    })
}

#[tauri::command]
async fn history_sync_meetings(app: State<'_, App>, on: bool) -> Result<(), String> {
    cloud(&app)?.set_meeting_sync(on).await.map_err(history_code)
}

#[tauri::command]
async fn history_sync_approve(app: State<'_, App>, device_id: String, code: String) -> Result<(), String> {
    cloud(&app)?.approve_history_device(device_id, code).await.map_err(history_code)
}

#[tauri::command]
async fn history_sync_recover(app: State<'_, App>, code: String) -> Result<(), String> {
    cloud(&app)?.recover_history(code).await.map_err(history_code)
}

#[tauri::command]
async fn history_sync_new_code(app: State<'_, App>) -> Result<String, String> {
    cloud(&app)?.new_history_recovery_code().await.map_err(history_code)
}

#[tauri::command]
async fn history_sync_off(app: State<'_, App>) -> Result<(), String> {
    cloud(&app)?.turn_off_history_sync().await.map_err(history_code)
}

#[tauri::command]
async fn history_sync_start_over(app: State<'_, App>) -> Result<(), String> {
    cloud(&app)?.start_history_over().await.map_err(history_code)
}

#[tauri::command]
fn auth_state(app: State<'_, App>) -> AuthStateDto {
    let link = app.cloud();
    AuthStateDto {
        available: link.is_some(),
        signed_in: link.is_some_and(CloudLink::is_signed_in),
        login_problem: link.and_then(CloudLink::login_problem),
    }
}

#[tauri::command]
fn sign_in(app: State<'_, App>, provider: String) -> Result<(), String> {
    let provider = Provider::parse(&provider).ok_or_else(|| format!("unknown provider {provider}"))?;
    cloud(&app)?.begin_login(provider, app.store().settings().locale);
    Ok(())
}

/// True once after the bar's "plans" button, so the Hub shows them when it comes to the front.
#[tauri::command]
fn take_plans_request(app: State<'_, App>) -> bool {
    app.take_plans_request()
}

#[tauri::command]
async fn account(app: State<'_, App>, updates: State<'_, Updates>) -> Result<AccountDto, String> {
    let mut account: AccountDto = cloud(&app)?.account().await.map_err(describe)?.into();
    // It is replaced by itself. The person hears of it only when that does not work.
    account.update_required &= updates.needs_the_person();
    Ok(account)
}

/// `invalid` when the code cannot be used, so the Hub can tell that apart from having no internet.
#[tauri::command]
async fn redeem_promo(app: State<'_, App>, code: String) -> Result<AccountDto, String> {
    match cloud(&app)?.redeem_promo(code).await {
        Ok(account) => Ok(account.into()),
        Err(error) if error.kind == ErrorKind::PromoInvalid => Err("invalid".to_string()),
        Err(error) => Err(describe(error)),
    }
}

/// This account's invite code and link, with what inviting friends has earned so far.
#[tauri::command]
async fn referral(app: State<'_, App>) -> Result<Referral, String> {
    cloud(&app)?.referral().await.map_err(describe)
}

/// `invalid` when the friend's code cannot be used, so the Hub can tell that apart from no internet.
#[tauri::command]
async fn enter_referral(app: State<'_, App>, code: String) -> Result<Referral, String> {
    match cloud(&app)?.enter_referral(code).await {
        Ok(referral) => Ok(referral),
        Err(error) if error.kind == ErrorKind::ReferralInvalid => Err("invalid".to_string()),
        Err(error) => Err(describe(error)),
    }
}

#[tauri::command]
async fn check_login(app: State<'_, App>) -> Result<LoginCheckDto, String> {
    let link = cloud(&app)?;
    Ok(match link.check_login().await {
        LoginCheck::Verified(account) => {
            // Someone who went through the setup on another computer does not go through it again.
            if link.settle_onboarding(&account) {
                app.settings_changed();
            }
            LoginCheckDto::Verified { account: Box::new(account.into()) }
        }
        LoginCheck::NoLogin => LoginCheckDto::NoLogin,
        LoginCheck::NoAnswer => LoginCheckDto::NoAnswer,
    })
}

#[tauri::command]
async fn sign_out(app: State<'_, App>) -> Result<(), String> {
    app.forget_last_text();
    cloud(&app)?.sign_out().await;
    Ok(())
}

/// With `meetings`, those kept on this computer go too, once the account is gone. Fails with
/// "meetings" when only they could not be deleted.
#[tauri::command]
async fn delete_account(handle: AppHandle, app: State<'_, App>, meetings: bool) -> Result<(), String> {
    app.forget_last_text();
    cloud(&app)?.delete_account().await.map_err(describe)?;
    if !meetings {
        return Ok(());
    }
    let forgotten = app.forget_meetings();
    let _ = handle.emit(MEETINGS_CHANGED, ());
    let _ = handle.emit(CALENDAR_CHANGED, ());
    forgotten.map_err(|error| {
        log::error!("meetings: not deleted with the account: {error}");
        "meetings".into()
    })
}

#[tauri::command]
fn recent_sessions(app: State<'_, App>) -> Result<Vec<SessionDto>, String> {
    app.store().purge_expired().map_err(describe)?;
    let rows = app.store().history(HISTORY_ROWS).map_err(describe)?;
    Ok(rows
        .into_iter()
        .map(|row| SessionDto {
            id: row.id,
            state: row.state,
            started_at_ms: row.started_at_ms,
            word_count: row.word_count,
            app_category: row.app_category,
            error_code: row.error_code,
            release_to_text_ms: row.release_to_text_ms,
            duration_ms: row.duration_ms,
            text: row.text,
            has_audio: row.has_audio,
            original: row.original,
            hands_free: row.hands_free,
        })
        .collect())
}

/// The audio as WAV bytes, straight to the page without turning them into text on the way.
#[tauri::command]
fn session_audio(app: State<'_, App>, id: String) -> Result<tauri::ipc::Response, String> {
    app.session_wav(&id).map(tauri::ipc::Response::new).ok_or_else(|| "no audio".to_string())
}

/// Writes into Downloads under a name made safe here, never over an existing file, and returns where.
fn save_to_downloads(name: &str, extension: &str, bytes: &[u8]) -> Result<String, String> {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).ok_or("no home folder")?;
    let folder = std::path::PathBuf::from(home).join("Downloads");
    std::fs::create_dir_all(&folder).map_err(describe)?;
    let safe: String = name.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.')).take(60).collect();
    let stem = if safe.trim().is_empty() { "Yozma".to_string() } else { safe.trim().to_string() };
    let mut path = folder.join(format!("{stem}.{extension}"));
    for copy in 2..100 {
        if !path.exists() {
            break;
        }
        path = folder.join(format!("{stem} ({copy}).{extension}"));
    }
    std::fs::write(&path, bytes).map_err(describe)?;
    Ok(path.display().to_string())
}

/// Saves the audio into Downloads and returns where. The name comes from the Hub, made safe here.
#[tauri::command]
fn export_session_audio(app: State<'_, App>, id: String, name: String) -> Result<String, String> {
    let wav = app.session_wav(&id).ok_or("no audio")?;
    save_to_downloads(&name, "wav", &wav)
}

/// A file's text into Downloads as a .txt, and where it went. The WebView's own download link does
/// nothing inside the app window, so the Files page saves through here.
#[tauri::command]
fn save_text_file(text: String, name: String) -> Result<String, String> {
    save_to_downloads(&name, "txt", text.as_bytes())
}

#[tauri::command]
fn delete_session(app: State<'_, App>, id: String) -> Result<(), String> {
    app.store().delete_session(&id).map_err(describe)
}

/// "Undo AI edit": the text from before cleanup or a style becomes the one kept.
#[tauri::command]
fn restore_original(app: State<'_, App>, id: String) -> Result<Option<String>, String> {
    app.store().restore_original(&id).map_err(describe)
}

#[tauri::command]
async fn retry_session(app: State<'_, App>, id: String) -> Result<String, String> {
    app.retry_session(&id).await
}

#[tauri::command]
async fn send_feedback(app: State<'_, App>, transcript: String, expected: String) -> Result<(), String> {
    cloud(&app)?.send_feedback(transcript, expected).await.map_err(describe)
}

#[tauri::command]
fn latency(app: State<'_, App>) -> Result<LatencyDto, String> {
    let summary = app.store().latency_summary(LATENCY_WINDOW).map_err(describe)?;
    Ok(LatencyDto { count: summary.count, p50_ms: summary.p50_ms, p95_ms: summary.p95_ms })
}

#[tauri::command]
fn stats(app: State<'_, App>, utc_offset_minutes: i32) -> Result<StatsDto, String> {
    let stats = app.store().usage_stats(utc_offset_minutes).map_err(describe)?;
    Ok(StatsDto {
        words: stats.words,
        speaking_ms: stats.speaking_ms,
        days: stats.days,
        voice_profile_words: yozma_store::VOICE_PROFILE_WORDS,
    })
}

#[tauri::command]
fn insights(app: State<'_, App>, utc_offset_minutes: i32) -> Result<InsightsDto, String> {
    let insights = app.store().insights(utc_offset_minutes).map_err(describe)?;
    Ok(InsightsDto {
        saved_hours: insights.saved_hours(),
        words: insights.words,
        speaking_ms: insights.speaking_ms,
        fixes: insights.fixes,
        dictionary_fixes: insights.dictionary_fixes,
        hours: insights.hours.to_vec(),
        voice_profile_words: yozma_store::VOICE_PROFILE_WORDS,
        days: insights.days.into_iter().map(|(day, words)| DayDto { day, words }).collect(),
        apps: insights.apps.into_iter().map(|(category, words)| AppUseDto { category, words }).collect(),
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CountedDto {
    text: String,
    count: u32,
}

impl From<(String, u32)> for CountedDto {
    fn from((text, count): (String, u32)) -> Self {
        Self { text, count }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct VoiceProfileDto {
    /// Kept dictations it was read from. Zero when no history is kept.
    dictations: u32,
    words: u32,
    sentences: u32,
    top_word: Option<CountedDto>,
    catchphrase: Option<CountedDto>,
    most_fixed: Option<CountedDto>,
}

/// Read from the history here and now; nothing of it is kept or sent.
#[tauri::command]
fn voice_profile(app: State<'_, App>) -> Result<VoiceProfileDto, String> {
    let profile = app.store().voice_profile().map_err(describe)?;
    Ok(VoiceProfileDto {
        dictations: profile.text.dictations,
        words: profile.text.words,
        sentences: profile.text.sentences,
        top_word: profile.text.top_word.map(Into::into),
        catchphrase: profile.text.catchphrase.map(Into::into),
        most_fixed: profile.most_fixed.map(Into::into),
    })
}

/// Yes or no to donating voices, recorded on the backend before anything changes here.
#[tauri::command]
async fn voice_donation_set(app: State<'_, App>, granted: bool, version: String) -> Result<(), String> {
    cloud(&app)?.set_voice_donation(granted, version).await.map_err(describe)?;
    app.settings_changed();
    Ok(())
}

/// Every voice given so far, deleted. Works whether or not donating is on.
#[tauri::command]
async fn voice_delete(app: State<'_, App>) -> Result<u64, String> {
    cloud(&app)?.delete_voices().await.map_err(describe)
}

/// `null` while too few people can be compared, or offline.
#[tauri::command]
async fn pace_rank(app: State<'_, App>) -> Result<Option<u8>, String> {
    cloud(&app)?.pace_rank().await.map_err(describe)
}

/// Someone's own words first: the starting list is long.
#[tauri::command]
fn dictionary_list(app: State<'_, App>) -> Vec<DictionaryWordDto> {
    let mut words = app.store().dictionary();
    words.sort_by_key(|word| word.kind != TermKind::User);
    let learned = app.store().learned_terms().unwrap_or_default();
    words
        .into_iter()
        .map(|entry| {
            let is_learned = learned.contains(&entry.term);
            let mut dto = DictionaryWordDto::from(entry);
            if is_learned {
                dto.source = "learned";
            }
            dto
        })
        .collect()
}

#[tauri::command]
fn dictionary_add(app: State<'_, App>, term: String, sounds_like: Vec<String>) -> Result<(), String> {
    app.store().add_term(&term, &sounds_like).map_err(|error| match error {
        // The Hub tells this apart from a bad word, and offers the plans.
        yozma_store::StoreError::DictionaryFull(_) => DICTIONARY_FULL.to_string(),
        other => describe(other),
    })?;
    app.store().count_use("feature.dictionary_add");
    app.settings_changed();
    Ok(())
}

#[tauri::command]
fn dictionary_delete(app: State<'_, App>, term: String) -> Result<(), String> {
    app.store().delete_term(&term).map_err(describe)?;
    app.settings_changed();
    Ok(())
}

/// Undo on the "Yozma learned" note: the word, or only the mishearing it learned, goes, and the
/// same fix is never learned again. False when there was nothing left to undo.
#[tauri::command]
fn dictionary_unlearn(handle: AppHandle, app: State<'_, App>, term: String, heard: String) -> Result<bool, String> {
    let undone = app.store().unlearn(&term, &heard).map_err(describe)?;
    if undone {
        app.settings_changed();
        // An open Dictionary page shows the word gone at once.
        let _ = handle.emit("library-changed", ());
    }
    Ok(undone)
}

/// Words Yozma was sure of while the plan's dictionary was full, newest first.
#[tauri::command]
fn dictionary_waiting(app: State<'_, App>) -> Result<Vec<LearnedWordDto>, String> {
    let waiting = app.store().waiting_for_room().map_err(describe)?;
    Ok(waiting.into_iter().map(|(term, heard)| LearnedWordDto { term, heard, new_word: true }).collect())
}

#[tauri::command]
fn dictionary_accept_waiting(app: State<'_, App>, term: String, heard: String) -> Result<bool, String> {
    let added = app.store().accept_waiting(&term, &heard).map_err(|error| match error {
        yozma_store::StoreError::DictionaryFull(_) => DICTIONARY_FULL.to_string(),
        other => describe(other),
    })?;
    app.settings_changed();
    Ok(added)
}

#[tauri::command]
fn dictionary_dismiss_waiting(app: State<'_, App>, term: String, heard: String) -> Result<(), String> {
    app.store().dismiss_waiting(&term, &heard).map_err(describe)
}

#[tauri::command]
fn dictionary_import(app: State<'_, App>, words: Vec<ImportedWordDto>) -> u32 {
    let words: Vec<(String, Vec<String>)> = words.into_iter().map(|word| (word.term, word.sounds_like)).collect();
    let kept = app.store().import_terms(&words);
    app.settings_changed();
    kept
}

#[tauri::command]
fn snippets_list(app: State<'_, App>) -> Result<Vec<SnippetDto>, String> {
    let rows = app.store().snippet_rows().map_err(describe)?;
    Ok(rows.into_iter().map(|row| SnippetDto { id: row.id, trigger: row.trigger, body: row.body }).collect())
}

#[tauri::command]
fn snippet_save(app: State<'_, App>, id: Option<i64>, trigger: String, body: String) -> Result<(), String> {
    app.store().save_snippet(id, &trigger, &body).map_err(describe)?;
    app.settings_changed();
    Ok(())
}

#[tauri::command]
fn snippet_delete(app: State<'_, App>, id: i64) -> Result<(), String> {
    app.store().delete_snippet(id).map_err(describe)?;
    app.settings_changed();
    Ok(())
}

#[tauri::command]
fn notes_list(app: State<'_, App>) -> Result<Vec<NoteDto>, String> {
    let rows = app.store().note_rows().map_err(describe)?;
    Ok(rows.into_iter().map(NoteDto::from).collect())
}

/// A note's reminder, done tick and pin, all at once.
#[tauri::command]
fn note_set_meta(
    app: State<'_, App>,
    reminders: State<'_, Reminders>,
    id: i64,
    remind_at: Option<i64>,
    repeat: Option<String>,
    done: bool,
    pinned: bool,
) -> Result<(), String> {
    let repeat = match repeat.as_deref() {
        None => None,
        Some(value) => Some(Repeat::parse(value).ok_or("unknown repeat")?),
    };
    app.store().set_note_meta(id, NoteMeta { remind_at, repeat, done, pinned }).map_err(describe)?;
    reminders.nudge();
    Ok(())
}

/// The time said in a note, read from the words, relative to `now` on the computer's clock.
#[tauri::command]
fn note_spoken_time(text: String, now: LocalTimeDto) -> Option<SpokenTimeDto> {
    if text.chars().count() > MAX_NOTE_SCAN {
        return None;
    }
    let now = LocalTime::new(now.year, now.month, now.day, now.hour, now.minute);
    let found = find_spoken_time(&text, now)?;
    let at = found.at;
    Some(SpokenTimeDto {
        at: LocalTimeDto { year: at.year, month: at.month, day: at.day, hour: at.hour, minute: at.minute },
        repeat: found.repeat.map(Repeat::as_str),
    })
}

/// The note whose reminder showed a moment ago, once: a click on the notification brings the Hub,
/// which then opens it.
#[tauri::command]
fn take_reminded_note(shown: State<'_, ReminderShown>) -> Option<i64> {
    shown.take()
}

#[tauri::command]
fn note_save(app: State<'_, App>, id: Option<i64>, body: String) -> Result<i64, String> {
    app.store().save_note(id, &body).map_err(describe)
}

#[tauri::command]
fn note_delete(app: State<'_, App>, id: i64) -> Result<(), String> {
    app.store().delete_note(id).map_err(describe)
}

#[tauri::command]
fn transforms_list(app: State<'_, App>) -> Vec<TransformDto> {
    app.store().transforms().into_iter().map(TransformDto::from).collect()
}

#[tauri::command]
fn transform_save(app: State<'_, App>, key: Option<String>, name: String, digit: Option<u8>, prompt: String) -> Result<(), String> {
    app.store().save_transform(key.as_deref(), &name, digit, &prompt).map_err(describe)?;
    app.transforms_changed();
    Ok(())
}

#[tauri::command]
fn transform_delete(app: State<'_, App>, key: String) -> Result<(), String> {
    app.store().delete_transform(&key).map_err(describe)?;
    app.transforms_changed();
    Ok(())
}

#[tauri::command]
fn transforms_reset(app: State<'_, App>) -> Result<(), String> {
    app.store().reset_transforms().map_err(describe)?;
    app.transforms_changed();
    Ok(())
}

#[tauri::command]
fn mic_devices() -> Vec<MicDeviceDto> {
    yozma_app::input_device_names().into_iter().map(|name| MicDeviceDto { id: name.clone(), name }).collect()
}

/// What the Hub keeps for itself, with what it means when nothing has been chosen yet.
fn hub_setting_or(app: &App, key: &str, default: &str) -> String {
    app.store().hub_setting(key).ok().flatten().unwrap_or_else(|| default.to_string())
}

#[tauri::command]
fn settings(app: State<'_, App>) -> SettingsDto {
    let settings = app.store().settings();
    SettingsDto {
        language_hints: settings.language_hints.join(","),
        script: if settings.script == Script::Cyrillic { "cyrillic" } else { "latin" },
        apostrophe: match settings.apostrophe {
            ApostropheStyle::New => "new",
            ApostropheStyle::Official => "official",
            ApostropheStyle::Ascii => "ascii",
        },
        locale: settings.locale.as_str(),
        retention: settings.retention.as_str(),
        bar_position: settings.bar_position.as_str(),
        sounds: if settings.sounds { "on" } else { "off" },
        save_audio: if settings.save_audio { "on" } else { "off" },
        voice_donation: if settings.donate_voice { "on" } else { "off" },
        dictionary_learning: hub_setting_or(&app, yozma_store::LEARNING_SETTING, "on"),
        usage_counts: hub_setting_or(&app, USAGE_COUNTS_SETTING, "on"),
        theme: hub_setting_or(&app, "theme", "system"),
        kotib_detect: hub_setting_or(&app, call_card::SETTING, "on"),
        kotib_summary: hub_setting_or(&app, SUMMARY_SETTING, "off"),
        kotib_title: hub_setting_or(&app, TITLE_SETTING, "on"),
        kotib_length: hub_setting_or(&app, LENGTH_SETTING, "normal"),
        kotib_wishes: hub_setting_or(&app, WISHES_SETTING, ""),
        kotib_mcp: hub_setting_or(&app, MCP_SETTING, "off"),
        kotib_remind: hub_setting_or(&app, REMIND_SETTING, "on"),
        mic_device: hub_setting_or(&app, "mic_device", ""),
        hotkey: hub_setting_or(&app, "hotkey", yozma_win::hook::DEFAULT_HOTKEY),
        assistant_voice: hub_setting_or(&app, ASSISTANT_VOICE_SETTING, "off"),
        assistant_key: hub_setting_or(&app, ASSISTANT_KEY_SETTING, DEFAULT_ASSISTANT_KEY),
        launch_at_login: hub_setting_or(&app, "launch_at_login", "off"),
        new_alphabet_keyboard: hub_setting_or(&app, yozma_win::alphabet::SETTING, "off"),
        style_personal: settings.style_personal.as_str(),
        style_work: settings.style_work.as_str(),
        style_email: settings.style_email.as_str(),
        style_other: settings.style_other.as_str(),
        style_own: settings.style_own,
        cleanup: settings.cleanup.as_str(),
        transforms_enabled: if settings.transforms_enabled { "on" } else { "off" },
        transform_auto: settings.transform_auto,
        onboarded: is_onboarded(&app),
        live_text: if settings.live_text { "on" } else { "off" },
        speech_engine: settings.speech_engine.as_str(),
        on_device: cfg!(feature = "local-stt"),
    }
}

/// Someone who has already dictated has nothing left to learn from the setup, whichever build
/// they started on.
fn is_onboarded(app: &App) -> bool {
    let finished = app.store().hub_setting("onboarded").ok().flatten().is_some();
    finished || app.store().has_dictated().unwrap_or(false)
}

#[tauri::command]
fn mic_test_start(app: State<'_, App>) {
    app.mic_test().start();
}

#[tauri::command]
fn mic_test_stop(app: State<'_, App>) {
    app.mic_test().stop();
}

#[tauri::command]
fn mic_level(app: State<'_, App>) -> MicLevelDto {
    MicLevelDto { level: app.mic_test().level(), failure: app.mic_test().failure(), listening: app.mic_test().listening() }
}

#[tauri::command]
fn open_mic_settings() {
    yozma_win::system::open_uri(yozma_win::system::MIC_SETTINGS);
}

#[tauri::command]
fn key_test_start(app: State<'_, App>) {
    app.hook().start_key_test();
}

#[tauri::command]
fn key_test_stop(app: State<'_, App>) {
    app.hook().stop_key_test();
}

/// Listens for the next key pressed, for choosing the dictation key. It reaches no app meanwhile.
#[tauri::command]
fn shortcut_capture_start(app: State<'_, App>) {
    app.hook().start_capture();
}

#[tauri::command]
fn shortcut_capture_stop(app: State<'_, App>) {
    app.hook().stop_capture();
}

/// The key pressed since capturing began, as the hook numbers it, once.
#[tauri::command]
fn shortcut_capture_take(app: State<'_, App>) -> Option<u32> {
    app.hook().take_capture()
}

/// Which build was opened here last, see `forget_older_build`.
const BUILD_MARK: &str = "build_mark";

#[derive(Serialize)]
struct SystemAccessDto {
    /// Whether Yozma may type the text into other apps: `all`, `chosen` ones only, or `no`.
    typing: &'static str,
    /// This macOS gives that through a list of apps and the Mac's password, not one switch.
    picker: bool,
    mic: &'static str,
    /// Opened from its disk image or from Downloads, where a Mac forgets what it allowed.
    misplaced: bool,
}

/// What macOS allows Yozma. On Windows there is nothing to ask for.
#[tauri::command(async)]
fn system_access() -> SystemAccessDto {
    SystemAccessDto {
        typing: yozma_win::system::typing().as_str(),
        picker: yozma_win::system::gives_typing_app_by_app(),
        mic: match mic_permission() {
            MicPermission::NotAsked => "not_asked",
            MicPermission::Blocked => "blocked",
            MicPermission::Given => "given",
        },
        misplaced: yozma_win::system::is_misplaced(),
    }
}

#[tauri::command(async)]
fn ask_for_typing() {
    yozma_win::system::ask_for_typing();
}

/// The setup's page waits for the first sentence, or no longer does.
#[tauri::command]
fn first_try(app: State<'_, App>, on: bool) {
    app.set_first_try(on);
}

/// The system's settings were in front, and have done their part.
#[tauri::command]
fn hub_to_front(handle: AppHandle) {
    let for_main = handle.clone();
    let _ = handle.run_on_main_thread(move || open_hub(&for_main));
}

/// For a permission a running app has not been told of.
#[tauri::command]
fn open_again(handle: AppHandle) {
    if yozma_win::system::open_again_after_quit(true) {
        handle.exit(0);
    }
}

#[tauri::command]
fn open_typing_settings() {
    yozma_win::system::open_uri(yozma_win::system::TYPING_SETTINGS);
}

#[tauri::command]
fn fn_key_free() -> bool {
    yozma_win::system::fn_key_is_free()
}

#[tauri::command]
fn open_keyboard_settings() {
    yozma_win::system::open_uri(yozma_win::system::KEYBOARD_SETTINGS);
}

#[tauri::command]
fn key_state(app: State<'_, App>) -> KeyStateDto {
    let probe = app.hook().key_test();
    KeyStateDto { held: probe.is_held(), presses: probe.presses() }
}

/// Only values the Hub can actually offer are accepted, so a bad call cannot corrupt settings.
fn is_valid_setting(key: &str, value: &str) -> bool {
    match key {
        "language_hints" => matches!(value, "uz-UZ,en-US" | "ru-RU,en-US"),
        "theme" => matches!(value, "system" | "light" | "dark"),
        // Any name: which microphones exist changes, and an unknown one falls back to the default.
        "mic_device" => value.len() <= MAX_MIC_NAME,
        "hotkey" | ASSISTANT_KEY_SETTING => DictationKey::parse(value).is_some(),
        ASSISTANT_VOICE_SETTING => matches!(value, "on" | "off"),
        "launch_at_login" => matches!(value, "on" | "off"),
        yozma_win::alphabet::SETTING => matches!(value, "on" | "off"),
        "onboarded" => value == "1",
        "bar_position" => yozma_core::settings::BarPosition::parse(value).is_some(),
        "sounds" => matches!(value, "on" | "off"),
        "save_audio" => matches!(value, "on" | "off"),
        "dictionary_learning" | call_card::SETTING | SUMMARY_SETTING | TITLE_SETTING | REMIND_SETTING | USAGE_COUNTS_SETTING => {
            matches!(value, "on" | "off")
        }
        MCP_SETTING => matches!(value, "on" | "off"),
        LENGTH_SETTING => matches!(value, "short" | "normal" | "detailed"),
        WISHES_SETTING => value.chars().count() <= MAX_WISHES_CHARS,
        "script" => matches!(value, "latin" | "cyrillic"),
        "apostrophe" => matches!(value, "new" | "official" | "ascii"),
        "locale" => yozma_core::Locale::parse(value).is_some(),
        "retention" => Retention::parse(value).is_some(),
        "style_personal" | "style_work" | "style_email" | "style_other" => TextStyle::parse(value).is_some(),
        "style_own" => value.chars().count() <= yozma_core::settings::MAX_OWN_STYLE_CHARS,
        "cleanup" => Cleanup::parse(value).is_some(),
        "transforms_enabled" => matches!(value, "on" | "off"),
        "live_text" => matches!(value, "on" | "off"),
        "speech_engine" => yozma_core::settings::SpeechEngine::parse(value).is_some(),
        // Any key: a transform that is gone by the time it matters simply does not run.
        "transform_auto" => value.len() <= MAX_TRANSFORM_KEY,
        _ => false,
    }
}

#[tauri::command]
fn set_setting(app: State<'_, App>, tray: State<'_, TrayMenu>, key: String, value: String) -> Result<(), String> {
    if !is_valid_setting(&key, &value) {
        return Err(format!("unknown setting {key}"));
    }
    // Windows first: a setting that says "on" must not outlive a failure to turn it on.
    if key == "launch_at_login" {
        let exe = std::env::current_exe().map_err(describe)?;
        set_run_at_login("Yozma", (value == "on").then_some(exe.as_path())).map_err(describe)?;
    }
    app.store().set_setting(&key, &value).map_err(describe)?;
    app.settings_changed();
    match key.as_str() {
        "locale" => tray.relabel(app.store().settings().locale),
        "retention" => app.store().purge_expired().map_err(describe)?,
        "mic_device" => app.choose_mic(&value),
        "transforms_enabled" => app.transforms_changed(),
        // The account hears of it, so that another computer skips the setup.
        "onboarded" => {
            if let Some(link) = app.cloud() {
                link.setup_finished();
            }
        }
        "hotkey" => {
            if let Some(hotkey) = DictationKey::parse(&value) {
                app.hook().set_hotkey(hotkey);
            }
        }
        #[cfg(windows)]
        ASSISTANT_VOICE_SETTING | ASSISTANT_KEY_SETTING => app.assistant_key_changed(),
        yozma_win::alphabet::SETTING => app.hook().set_new_alphabet(value == "on"),
        _ => {}
    }
    Ok(())
}

/// Only open the requested provider's checkout, never an arbitrary URL from the backend.
fn is_payment_address(provider: &str, url: &str) -> bool {
    match provider {
        // RunPay answers on its own domain and on its subdomains: live checkouts come from
        // `app.runpay.uz`, not `runpay.uz`, so the whole domain has to count.
        "runpay" => tauri::Url::parse(url).is_ok_and(|parsed| {
            let host = parsed.host_str().unwrap_or_default().to_ascii_lowercase();
            parsed.scheme() == "https"
                && (host == "runpay.uz" || host.ends_with(".runpay.uz"))
                && parsed.path().strip_prefix("/o/").is_some_and(|order| !order.trim_matches('/').is_empty())
        }),
        "payme" => url.starts_with("https://checkout.paycom.uz/"),
        "click" => url.starts_with("https://my.click.uz/"),
        _ => false,
    }
}

#[tauri::command]
async fn pay_for_plan(app: State<'_, App>, plan: String, provider: String) -> Result<(), String> {
    let url = cloud(&app)?.payment_url(plan, provider.clone()).await.map_err(describe)?;
    if !is_payment_address(&provider, &url) {
        return Err("unexpected payment address".into());
    }
    yozma_win::system::open_uri(&url);
    Ok(())
}

/// Stops the monthly subscription; the time already paid for runs out as usual.
#[tauri::command]
async fn cancel_subscription(app: State<'_, App>) -> Result<(), String> {
    cloud(&app)?.cancel_subscription().await.map_err(describe)?;
    Ok(())
}

/// Opens Yozma's bot in the browser, on this account's own link.
#[tauri::command]
async fn telegram_open(app: State<'_, App>) -> Result<(), String> {
    let url = cloud(&app)?.telegram_link().await.map_err(describe)?;
    yozma_win::system::open_uri(&url);
    Ok(())
}

/// Pauses the messages there, or lets them come again.
#[tauri::command]
async fn telegram_switch(app: State<'_, App>, on: bool) -> Result<(), String> {
    cloud(&app)?.switch_telegram(on).await.map_err(describe)
}

/// The chat is forgotten.
#[tauri::command]
async fn telegram_unlink(app: State<'_, App>) -> Result<(), String> {
    cloud(&app)?.unlink_telegram().await.map_err(describe)
}

/// Custom plans and purchases without online checkout go through Telegram.
/// A fixed address: nothing the page sends can change where this goes.
#[tauri::command]
fn open_sales_chat() {
    yozma_win::system::open_uri("https://t.me/abdumuminov_samir");
}

/// Where the first try after setup can happen, chosen from a fixed list: the page names only
/// which one, never an address.
fn try_place_address(place: &str) -> Option<&'static str> {
    match place {
        "ai" => Some("https://chatgpt.com/"),
        "document" => Some("https://docs.new/"),
        "email" => Some("https://mail.google.com/mail/?view=cm&fs=1"),
        _ => None,
    }
}

#[tauri::command]
fn open_try_place(place: String) -> Result<(), String> {
    let address = try_place_address(&place).ok_or("unknown place")?;
    yozma_win::system::open_uri(address);
    Ok(())
}

/// Only these pages, on the app's own site, whatever the page asks for.
#[tauri::command]
fn open_legal_page(app: State<'_, App>, page: String) -> Result<(), String> {
    let path = match page.as_str() {
        "terms" => "terms",
        "privacy" => "privacy",
        // For whoever the update does not reach.
        "download" => "download",
        _ => return Err("unknown page".into()),
    };
    let prefix = match app.store().settings().locale {
        yozma_core::Locale::UzLatin => "",
        yozma_core::Locale::UzCyrillic => "uz-cyrl/",
        yozma_core::Locale::Russian => "ru/",
        yozma_core::Locale::English => "en/",
    };
    yozma_win::system::open_uri(&format!("https://yozma.app/{prefix}{path}/"));
    Ok(())
}

#[tauri::command]
async fn record_consent(app: State<'_, App>, version: String) -> Result<(), String> {
    cloud(&app)?.record_consent(version).await.map_err(describe)
}

#[tauri::command]
async fn record_survey(app: State<'_, App>, source: Option<String>, uses: Vec<String>, role: Option<String>) -> Result<(), String> {
    cloud(&app)?.record_survey(source, uses, role).await.map_err(describe)
}

#[tauri::command]
fn update_ready(updates: State<'_, Updates>) -> Option<String> {
    updates.ready_version().filter(|_| updates.needs_the_person())
}

/// How much of an update under way has come, in percent. Each new number is also told as an event.
#[tauri::command]
fn update_progress(updates: State<'_, Updates>) -> Option<u8> {
    updates.progress()
}

#[tauri::command]
async fn update_check(handle: AppHandle) -> Result<Option<String>, String> {
    updates::check_now(handle).await
}

#[tauri::command]
fn update_install(handle: AppHandle) -> Result<(), String> {
    updates::install(&handle)
}

/// Whether this is the copy the installer put in place, not a build run from some folder.
#[cfg(windows)]
fn is_installed_copy(exe: &Path, local_app_data: Option<&Path>) -> bool {
    local_app_data.is_some_and(|base| exe.starts_with(base.join("Yozma")))
}

/// On a Mac the app is whatever bundle it was dragged out of the disk image as.
#[cfg(target_os = "macos")]
fn this_copy_is_installed() -> bool {
    std::env::current_exe().is_ok_and(|exe| exe.to_string_lossy().contains(".app/Contents/MacOS/"))
}

/// From the package, or an AppImage, which is whole wherever it lies.
#[cfg(target_os = "linux")]
fn this_copy_is_installed() -> bool {
    yozma_win::system::app_image().is_some() || std::env::current_exe().is_ok_and(|exe| exe.starts_with("/usr"))
}

#[cfg(windows)]
fn this_copy_is_installed() -> bool {
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    // The installer lets a person pick another folder, and that copy must still get security fixes.
    std::env::current_exe().is_ok_and(|exe| is_installed_copy(&exe, local.as_deref()) || exe.with_file_name("uninstall.exe").exists())
}

/// Dictation is for whenever the thought comes, so an installed copy starts with Windows from the
/// first time, and whatever the person chooses after that stands, updates included.
fn start_with_windows_once(core: &App) {
    if !this_copy_is_installed() || core.store().hub_setting("launch_at_login").ok().flatten().is_some() {
        return;
    }
    let turned_on = std::env::current_exe().map_err(describe).and_then(|exe| set_run_at_login("Yozma", Some(&exe)).map_err(describe));
    match turned_on {
        Ok(()) => {
            let _ = core.store().set_setting("launch_at_login", "on");
        }
        Err(error) => log::warn!("could not start with Windows: {error}"),
    }
}

/// Counted, and said to nobody: what is new is on the site, and in the Hub's settings.
fn count_if_updated(core: &App) {
    let store = core.store();
    let last = store.hub_setting("last_version").ok().flatten();
    let _ = store.set_setting("last_version", yozma_app::APP_VERSION);
    let used_before = last.is_some() || store.hub_setting("onboarded").ok().flatten().is_some();
    if this_copy_is_installed() && used_before && last.as_deref() != Some(yozma_app::APP_VERSION) {
        store.count_use("update.installed");
    }
}

/// Long enough for any note; a longer text is not read for a time.
const MAX_NOTE_SCAN: usize = 20_000;
/// A click on a reminder brings the Hub within this long; later, opening the Hub is just that.
const REMINDER_CLICK_WINDOW: std::time::Duration = std::time::Duration::from_secs(10 * 60);

/// The note of the reminder shown last, and when, until the Hub takes it.
#[derive(Default)]
struct ReminderShown(std::sync::Mutex<Option<(i64, std::time::Instant)>>);

/// The meeting the call card asked for, until the Hub takes it.
#[derive(Default)]
struct MeetingToOpen(ReminderShown);

impl ReminderShown {
    fn set(&self, id: i64) {
        *self.0.lock().unwrap() = Some((id, std::time::Instant::now()));
    }

    fn take(&self) -> Option<i64> {
        self.0.lock().unwrap().take().filter(|(_, at)| at.elapsed() < REMINDER_CLICK_WINDOW).map(|(id, _)| id)
    }
}

/// A reminder's notification title, in the language of the interface.
fn reminder_title(locale: Locale, reminder: &Reminder) -> String {
    match (reminder, locale) {
        (Reminder::One { late: false, .. }, Locale::UzLatin) => "Eslatma".into(),
        (Reminder::One { late: false, .. }, Locale::UzCyrillic) => "Эслатма".into(),
        (Reminder::One { late: false, .. }, Locale::Russian) => "Напоминание".into(),
        (Reminder::One { late: false, .. }, Locale::English) => "Reminder".into(),
        (Reminder::One { late: true, .. }, Locale::UzLatin) => "Ötib ketgan eslatma".into(),
        (Reminder::One { late: true, .. }, Locale::UzCyrillic) => "Ўтиб кетган эслатма".into(),
        (Reminder::One { late: true, .. }, Locale::Russian) => "Пропущенное напоминание".into(),
        (Reminder::One { late: true, .. }, Locale::English) => "Missed reminder".into(),
        (Reminder::Missed { count, .. }, Locale::UzLatin) => format!("{count} ta eslatma ötib ketdi"),
        (Reminder::Missed { count, .. }, Locale::UzCyrillic) => format!("{count} та эслатма ўтиб кетди"),
        (Reminder::Missed { count, .. }, Locale::Russian) => format!("Пропущено напоминаний: {count}"),
        (Reminder::Missed { count, .. }, Locale::English) => format!("{count} missed reminders"),
    }
}

/// On the reminders' thread: the system's own notification, and the Hub, if open, reads again.
fn show_reminder(handle: &AppHandle, reminder: &Reminder) {
    let locale = handle.state::<App>().store().settings().locale;
    let body = match reminder {
        Reminder::One { note, .. } => reminder_line(&note.body),
        Reminder::Missed { latest, .. } => reminder_line(&latest.body),
    };
    handle.state::<ReminderShown>().set(reminder.note_id());
    if let Err(error) = handle.notification().builder().title(reminder_title(locale, reminder)).body(body).show() {
        log::warn!("could not show a reminder: {error}");
    }
    let _ = handle.emit("library-changed", ());
}

/// The tray menu's two lines, in the language of the interface.
fn tray_labels(locale: Locale) -> (&'static str, &'static str) {
    match locale {
        Locale::UzLatin => ("Yozma'ni ochish", "Chiqish"),
        Locale::UzCyrillic => ("Yozma'ни очиш", "Чиқиш"),
        Locale::Russian => ("Открыть Yozma", "Выйти"),
        Locale::English => ("Open Yozma", "Quit"),
    }
}

#[cfg(not(target_os = "linux"))]
fn build_tray(app: &tauri::App, tray: TrayIconBuilder<tauri::Wry>) -> tauri::Result<()> {
    tray.build(app).map(|_| ())
}

/// A Linux desktop may have no library for tray icons, and then the one that would load it panics.
/// Yozma does without: opening it again from the list of apps shows the Hub.
#[cfg(target_os = "linux")]
fn build_tray(app: &tauri::App, tray: TrayIconBuilder<tauri::Wry>) -> tauri::Result<()> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| tray.build(app))) {
        Ok(built) => built.map(|_| ()),
        Err(_) => {
            log::warn!("this desktop has no tray icons");
            Ok(())
        }
    }
}

struct TrayMenu {
    open: MenuItem<tauri::Wry>,
    quit: MenuItem<tauri::Wry>,
}

impl TrayMenu {
    fn relabel(&self, locale: Locale) {
        let (open, quit) = tray_labels(locale);
        if let Err(error) = self.open.set_text(open).and_then(|()| self.quit.set_text(quit)) {
            log::warn!("could not relabel the tray menu: {error}");
        }
    }
}

#[tauri::command]
fn copy_text(text: String) -> Result<(), String> {
    yozma_win::clipboard::copy_text(&text).map_err(describe)
}

#[tauri::command]
fn clear_history(app: State<'_, App>) -> Result<(), String> {
    app.forget_last_text();
    app.store().clear_history().map_err(describe)
}

fn open_hub(handle: &AppHandle) {
    if let Some(window) = handle.get_webview_window(HUB_LABEL) {
        let _ = window.unminimize();
        let _ = window.set_focus();
        return;
    }
    let opening = hub_window::opening(handle);
    let built = WebviewWindowBuilder::new(handle, HUB_LABEL, WebviewUrl::App("index.html".into()))
        .title("Yozma")
        .inner_size(opening.size.0, opening.size.1)
        .min_inner_size(hub_window::SMALLEST.0, hub_window::SMALLEST.1)
        .maximized(opening.maximized)
        .center();
    // The window's own buttons are the system's on a Mac, sitting on the Hub's title bar.
    #[cfg(target_os = "macos")]
    let built = built.title_bar_style(tauri::TitleBarStyle::Overlay).hidden_title(true);
    #[cfg(not(target_os = "macos"))]
    let built = built.decorations(false);
    let built = built.build();
    match built {
        Ok(_) => handle.state::<App>().store().count_use("hub"),
        Err(error) => log::error!("could not open the Hub: {error}"),
    }
}

/// For testing without speaking and without a Google account: `YOZMA_AUDIO=wav:a.wav,b.wav`,
/// `YOZMA_STT=fake:text`, `YOZMA_STT=live:text` (its words come while you speak) or `YOZMA_STT=local-key`, and `YOZMA_API_URL=http://127.0.0.1:8787`.
/// Ordinary release builds have none of this, so they can only ever use the backend's tokens.
fn dev_overrides(config: &mut AppConfig) {
    if !(cfg!(debug_assertions) || cfg!(feature = "dev-sources")) {
        return;
    }
    if let Some(clips) = std::env::var("YOZMA_AUDIO").ok().and_then(|value| value.strip_prefix("wav:").map(String::from)) {
        config.audio = AudioChoice::Wav(clips.split(',').map(PathBuf::from).collect());
    }
    if let Ok(url) = std::env::var("YOZMA_API_URL") {
        config.stt = SttChoice::Backend { url };
    }
    match std::env::var("YOZMA_STT").ok().as_deref() {
        Some("local-key") => config.stt = SttChoice::LocalKey,
        Some(value) => {
            if let Some(text) = value.strip_prefix("fake:") {
                config.stt = SttChoice::Fake(text.to_string());
            } else if let Some(text) = value.strip_prefix("live:") {
                config.stt = SttChoice::FakeLive(text.to_string());
            }
        }
        None => {}
    }
}

/// `YOZMA_SIGN_IN=name` signs a debug build in to a backend running here in fake mode, with no browser.
fn dev_sign_in() -> Option<String> {
    if cfg!(debug_assertions) { std::env::var("YOZMA_SIGN_IN").ok().filter(|name| !name.is_empty()) } else { None }
}

/// When this process began, to tell how long a start takes.
static BORN: OnceLock<std::time::Instant> = OnceLock::new();

fn main() {
    // An assistant started it to ask about the meetings. No window, and nothing but answers on the output.
    if std::env::args().nth(1).as_deref() == Some("--mcp") {
        return yozma_app::assistants::run_bridge();
    }
    // Claude Code started it, to say how what it was asked goes on.
    if std::env::args().nth(1).as_deref() == Some(assistants::signals::ARGUMENT) {
        return assistants::signals::pass_on();
    }
    // The uninstaller, before the file goes: nobody is to be left calling for it.
    if std::env::args().nth(1).as_deref() == Some("--forget") {
        return Places::here().iter().for_each(Places::forget);
    }
    // Yozma itself started it, to write to a terminal: see `talk`.
    #[cfg(windows)]
    if std::env::args().nth(1).as_deref() == Some(yozma_app::talk::ARGUMENT) {
        return yozma_app::talk::run_errand();
    }
    let _ = BORN.set(std::time::Instant::now());
    #[cfg(target_os = "linux")]
    yozma_win::system::prepare_display();
    // The browser hands `yozma://` to a new process, but the running app is the one that asked.
    let link = std::env::args().skip(1).find(|arg| arg.starts_with("yozma://"));
    if link.as_deref().is_some_and(forward_deep_link) {
        return;
    }
    // "Open with → Yozma" on Windows starts Yozma with the file's path.
    let opened = opened_files::file_in_args(std::env::args_os().skip(1));

    let mut config = AppConfig::standard();
    dev_overrides(&mut config);
    let core = match App::start(config) {
        Ok(core) => core,
        // Someone started it again, looking for the window. There is nothing wrong to report.
        // Unless nobody did: the installer brings Yozma back quietly, and it may be back already.
        Err(StartError::AlreadyRunning) if std::env::args().any(|arg| arg == "--quiet") => return,
        Err(StartError::AlreadyRunning) if hand_to_running_app(opened.as_deref()) => return,
        Err(error) => {
            show_error("Yozma", &error.to_string());
            return;
        }
    };
    if let (Some(cloud), Some(name)) = (core.cloud(), dev_sign_in()) {
        // No link comes back from a browser then, so the installed app keeps `yozma://`.
        if !cloud.is_signed_in()
            && let Err(problem) = cloud.sign_in_fake(Provider::Google, &name)
        {
            log::error!("not signed in as {name}: {problem:?}");
        }
    } else if core.cloud().is_some() {
        match std::env::current_exe().map_err(|error| error.to_string()) {
            Ok(exe) => {
                if let Err(error) = register_url_scheme("yozma", "Yozma", &exe) {
                    log::error!("sign-in links will not reach this app: {error}");
                }
                #[cfg(target_os = "linux")]
                yozma_win::system::settle_in(&exe, include_bytes!("../icons/icon.png"));
            }
            Err(error) => log::error!("sign-in links will not reach this app: {error}"),
        }
    }

    let built = tauri::Builder::default()
        // By default tao registers for raw keyboard input, for device events nothing here uses.
        // While a process registered like that has focus, Windows skips its low-level hook: in the
        // Hub, Caps Lock went unseen, turned on capitals, and the key step could never succeed.
        .device_event_filter(tauri::DeviceEventFilter::Always)
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_notification::init())
        .manage(core)
        .manage(Updates::default())
        .manage(FileJob::default())
        .manage(help::Help::default())
        .manage(OpenedFile(std::sync::Mutex::new(opened)))
        .manage(ReminderShown::default())
        .manage(MeetingToOpen::default())
        .manage(KotibGate::default())
        .manage(gift::Gift::default())
        .manage(news::Desk::default())
        .manage(popup::PageRequest::default())
        .manage(uses::Reached::default())
        .manage(call_card::CallCard::default())
        .invoke_handler(tauri::generate_handler![
            update_ready,
            file_transcribe_path,
            file_transcribe_bytes,
            meeting_state,
            meeting_start,
            meeting_stop,
            meetings,
            meetings_find,
            meeting,
            meeting_set_title,
            meeting_set_notes,
            meeting_person_name,
            meeting_people_merge,
            calendar_state,
            calendar_add,
            calendar_remove,
            calendar_join,
            meeting_summarize,
            meeting_name,
            meeting_rate,
            meeting_translate,
            meeting_ask,
            recalls,
            recall_ask,
            recalls_clear,
            assistants,
            assistant_connect,
            assistant_signals,
            assistant_signals_set,
            meeting_delete,
            call_card::call_card,
            call_card::call_card_accept,
            call_card::call_card_close,
            call_card::take_opened_meeting,
            file_history,
            delete_file_history_item,
            clear_file_history,
            file_cancel,
            take_opened_file,
            history_sync,
            history_sync_on,
            history_sync_meetings,
            history_sync_approve,
            history_sync_recover,
            history_sync_new_code,
            history_sync_off,
            history_sync_start_over,
            update_check,
            update_progress,
            update_install,
            help::help_state,
            help::help_details,
            help::help_messages,
            help::help_seen,
            help::help_write,
            help::help_picture,
            help::page_failed,
            recent_sessions,
            latency,
            stats,
            take_plans_request,
            session_audio,
            export_session_audio,
            save_text_file,
            delete_session,
            restore_original,
            retry_session,
            send_feedback,
            insights,
            voice_profile,
            pace_rank,
            voice_donation_set,
            voice_delete,
            dictionary_list,
            dictionary_add,
            dictionary_delete,
            dictionary_unlearn,
            dictionary_waiting,
            dictionary_accept_waiting,
            dictionary_dismiss_waiting,
            dictionary_import,
            snippets_list,
            snippet_save,
            snippet_delete,
            transforms_list,
            transform_save,
            transform_delete,
            transforms_reset,
            mic_devices,
            settings,
            set_setting,
            copy_text,
            clear_history,
            auth_state,
            sign_in,
            account,
            redeem_promo,
            referral,
            enter_referral,
            pay_for_plan,
            cancel_subscription,
            telegram_open,
            telegram_switch,
            telegram_unlink,
            open_legal_page,
            open_sales_chat,
            open_try_place,
            notes_list,
            note_save,
            note_delete,
            note_set_meta,
            note_spoken_time,
            take_reminded_note,
            record_consent,
            record_survey,
            check_login,
            sign_out,
            delete_account,
            mic_test_start,
            mic_test_stop,
            mic_level,
            open_mic_settings,
            key_test_start,
            key_test_stop,
            key_state,
            shortcut_capture_start,
            shortcut_capture_stop,
            shortcut_capture_take,
            fn_key_free,
            system_access,
            first_try,
            ask_for_typing,
            open_typing_settings,
            open_again,
            hub_to_front,
            gift::gift_card,
            gift::gift_open,
            gift::gift_close,
            gift::gift_save,
            news::news_card,
            news::news_picture,
            news::news_shown,
            news::news_answer,
            news::news_close,
            popup::take_page_request,
            uses::used,
            guide_card::guide_show,
            guide_card::guide_hide,
            open_keyboard_settings
        ])
        .setup(|app| {
            let (open_label, quit_label) = tray_labels(app.state::<App>().store().settings().locale);
            let open = MenuItem::with_id(app, "open", open_label, true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", quit_label, true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&open, &quit])?;
            app.manage(TrayMenu { open: open.clone(), quit: quit.clone() });
            let mut tray = TrayIconBuilder::with_id("yozma")
                .tooltip("Yozma. Gapir.")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|handle, event| match event.id().as_ref() {
                    "open" => open_hub(handle),
                    "quit" => handle.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                        open_hub(tray.app_handle());
                    }
                });
            if let Some(icon) = app.default_window_icon() {
                tray = tray.icon(icon.clone());
            }
            build_tray(app, tray)?;
            let core = app.state::<App>();
            start_with_windows_once(&core);
            count_if_updated(&core);
            core.store().count_use("open");
            let took = BORN.get().map(std::time::Instant::elapsed).unwrap_or_default();
            log::info!("ready to dictate after {} ms", took.as_millis());
            core.store().count_use(uses::start_of(took));
            updates::start(app.handle().clone(), this_copy_is_installed());
            let for_bar = app.handle().clone();
            core.on_open_hub(move || {
                let for_main = for_bar.clone();
                let _ = for_bar.run_on_main_thread(move || open_hub(&for_main));
            });
            // Reminders show from the start, missed ones once; a repeating one then moves on.
            let for_reminders = app.handle().clone();
            let reminders = Reminders::start(core.store().clone(), move |reminder| show_reminder(&for_reminders, &reminder));
            app.manage(reminders.clone());
            // Words, snippets, notes, transforms or settings from another device: the open page reads again.
            let for_hub = app.handle().clone();
            core.on_library_pulled(move || {
                reminders.nudge();
                let _ = for_hub.emit("library-changed", ());
            });
            let for_hub = app.handle().clone();
            core.on_meetings_pulled(move || {
                let _ = for_hub.emit(MEETINGS_CHANGED, ());
            });
            // Kotib: each sentence as it is heard, for the page that is open.
            let for_hub = app.handle().clone();
            core.meetings().on_news(move |news| {
                let _ = match news {
                    MeetingNews::Said { id, turn } => for_hub.emit(MEETING_SAID, MeetingSaidDto { id: *id, turn: turn.clone().into() }),
                    MeetingNews::Changed => for_hub.emit(MEETINGS_CHANGED, ()),
                    MeetingNews::Finished { id } => {
                        sum_up_finished(&for_hub, *id);
                        for_hub.emit(MEETINGS_CHANGED, ())
                    }
                };
            });
            let for_key = app.handle().clone();
            core.on_meeting_key(move || call_card::toggle(&for_key));
            let for_sign = app.handle().clone();
            core.on_meeting_sign(move || {
                if let Some(id) = for_sign.state::<App>().meetings().state().recording {
                    for_sign.state::<MeetingToOpen>().0.set(id);
                }
                let for_main = for_sign.clone();
                let _ = for_sign.run_on_main_thread(move || open_hub(&for_main));
            });
            open_kotib(app.handle(), core.store().hub_setting(KOTIB_OPEN).ok().flatten().as_deref() == Some("on"));
            if let Some(link) = core.cloud() {
                let for_gate = app.handle().clone();
                link.on_account(move |account| {
                    if let Err(error) =
                        for_gate.state::<App>().store().set_setting(KOTIB_OPEN, if account.kotib_open { "on" } else { "off" })
                    {
                        log::error!("could not keep whether Kotib is open: {error}");
                    }
                    open_kotib(&for_gate, account.kotib_open);
                    help::tell(&for_gate, account);
                    gift::tell(&for_gate, account);
                    news::tell(&for_gate, account);
                    updates::tell(&for_gate, account);
                });
                // The first answer may have come before anyone here was listening for it.
                let for_first = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    if let Some(link) = for_first.state::<App>().cloud()
                        && link.is_signed_in()
                        && let Err(error) = link.account().await
                    {
                        log::warn!("could not read the profile at the start: {error}");
                    }
                });
            }
            // A fix taught the dictionary a word: the Hub says so, with Undo, if it is open.
            let for_hub = app.handle().clone();
            core.on_word_learned(move |words| {
                let words: Vec<LearnedWordDto> = words
                    .iter()
                    .map(|word| LearnedWordDto { term: word.term.clone(), heard: word.heard.clone(), new_word: word.new_word })
                    .collect();
                let _ = for_hub.emit(WORD_LEARNED, words);
                let _ = for_hub.emit("library-changed", ());
            });
            if let Some(link) = core.cloud() {
                // Back from the browser: this is what the person is looking for now.
                let handle = app.handle().clone();
                link.on_login_finished(move || {
                    let for_main = handle.clone();
                    let _ = handle.run_on_main_thread(move || open_hub(&for_main));
                });
                // A page a link on the site, in a letter or in Telegram leads to.
                let handle = app.handle().clone();
                link.on_page_asked(move |page| popup::go_to(&handle, page));
                // A file opened with Yozma while it was already running.
                let handle = app.handle().clone();
                link.on_file_opened(move |path| {
                    let for_main = handle.clone();
                    let _ = handle.run_on_main_thread(move || hand_file_to_hub(&for_main, path));
                });
            }
            // Normally the app starts quietly in the tray. Without a login it could not do anything,
            // and whoever has never been through the setup would not know it is there.
            let needs_login = core.cloud().is_some_and(|link| !link.is_signed_in());
            let needs_setup = !is_onboarded(&core);
            #[cfg(target_os = "macos")]
            yozma_win::hook::watch_modifiers();
            // Before anyone can have answered for this build. Never again after that.
            if let Some(mark) = yozma_win::system::build_mark()
                && core.store().hub_setting(BUILD_MARK).ok().flatten().as_deref() != Some(&mark)
            {
                if yozma_win::system::typing() == yozma_win::access::Typing::No {
                    yozma_win::system::forget_older_build();
                }
                if let Err(error) = core.store().set_setting(BUILD_MARK, &mark) {
                    log::warn!("keeping the build's mark: {error}");
                }
            }
            let file_waiting = app.state::<OpenedFile>().0.lock().unwrap().is_some();
            // An update puts Yozma back as it was, whatever the version before had been started with.
            let wanted = updates::came_back(core.store())
                .unwrap_or_else(|| std::env::args().any(|arg| arg == "--hub" || arg.starts_with("yozma://")));
            if let Some(page) = std::env::args().skip(1).find_map(|arg| page_in_link(&arg).map(str::to_string)) {
                popup::go_to(app.handle(), page);
            } else if needs_login || needs_setup || file_waiting || wanted {
                open_hub(app.handle());
            }
            Ok(())
        })
        .build(tauri::generate_context!());

    let app = match built {
        Ok(app) => app,
        Err(error) => {
            show_error("Yozma", &error.to_string());
            return;
        }
    };
    app.run(|handle, event| match event {
        // Closing the Hub destroys its WebView and frees the memory; dictation keeps running.
        // Only "Chiqish" in the tray menu carries an exit code.
        RunEvent::ExitRequested { api, code: None, .. } => api.prevent_exit(),
        // The page cannot be trusted to say goodbye: a microphone left open would stay open, and a
        // dictation key left in its test would stop dictating.
        RunEvent::WindowEvent { label, event: WindowEvent::CloseRequested { .. }, .. } if label == HUB_LABEL => hub_window::closing(handle),
        RunEvent::WindowEvent { label, event: WindowEvent::Focused(true), .. } if label == HUB_LABEL => hub_window::looked_at(handle),
        RunEvent::WindowEvent { label, event: WindowEvent::Destroyed, .. } if label == HUB_LABEL => {
            let core = handle.state::<App>();
            core.mic_test().stop();
            core.set_first_try(false);
            core.hook().stop_key_test();
            core.hook().stop_capture();
            guide_card::hide(handle);
        }
        RunEvent::WindowEvent { label, event: WindowEvent::Destroyed, .. } if label == gift::LABEL => gift::gone(handle),
        RunEvent::WindowEvent { label, event: WindowEvent::Destroyed, .. } if label == news::LABEL => news::gone(handle),
        // Managed state is not dropped on exit, so what must not be lost is finished here.
        RunEvent::Exit => {
            yozma_win::clipboard::wait_for_pending_restore();
            handle.state::<App>().store().flush();
        }
        // A click on the Dock icon, and a yozma:// link the system hands to the running app.
        #[cfg(target_os = "macos")]
        RunEvent::Reopen { .. } => open_hub(handle),
        // Also "Open With → Yozma" in the Finder, which comes as a file:// address. Only those are
        // files: a yozma:// link never opens one.
        #[cfg(target_os = "macos")]
        RunEvent::Opened { urls } => {
            for url in urls {
                if url.scheme() == "file" {
                    match url.to_file_path() {
                        Ok(path) if opened_files::openable(&path) => hand_file_to_hub(handle, path),
                        _ => log::warn!("a file Yozma does not open was handed over"),
                    }
                } else {
                    forward_deep_link(url.as_str());
                }
            }
        }
        _ => {}
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picked_files_name_comes_through_its_header_whole() {
        assert_eq!(percent_decode("ovozli%20xabar%20%E2%84%961.ogg"), "ovozli xabar №1.ogg");
        assert_eq!(percent_decode("%D0%B3%D0%BE%D0%BB%D0%BE%D1%81.m4a"), "голос.m4a");
        assert_eq!(percent_decode("plain.mp3"), "plain.mp3");
        assert_eq!(percent_decode("100%.wav"), "100%.wav", "a lone percent stays");
        assert_eq!(percent_decode("%FF.wav"), "%FF.wav", "what is not UTF-8 stays as it came");
    }

    #[test]
    fn the_first_try_opens_only_known_places() {
        assert_eq!(try_place_address("ai"), Some("https://chatgpt.com/"));
        assert!(try_place_address("email").is_some_and(|address| address.starts_with("https://mail.google.com/")));
        assert_eq!(try_place_address("note"), None);
        assert_eq!(try_place_address("https://example.com"), None);
    }

    #[test]
    fn checkout_is_limited_to_the_selected_provider() {
        assert!(is_payment_address("runpay", "https://runpay.uz/o/abc123?lang=uz"));
        assert!(
            is_payment_address("runpay", "https://app.runpay.uz/o/Abc123Def456Ghi789Jkl012Mno345Pq"),
            "the live API answers on app.runpay.uz"
        );
        for url in [
            "http://runpay.uz/o/x",
            "http://app.runpay.uz/o/x",
            "https://runpay.uz.example/o/x",
            "https://runpayuz/o/x",
            "https://runpay.uz/o/",
            "https://runpay.uz/o/../x",
            "https://my.click.uz/x",
        ] {
            assert!(!is_payment_address("runpay", url), "{url}");
        }
        assert!(is_payment_address("payme", "https://checkout.paycom.uz/x"));
        assert!(is_payment_address("click", "https://my.click.uz/x"));
    }

    #[test]
    fn the_tray_menu_speaks_every_language() {
        for locale in Locale::ALL {
            let (open, quit) = tray_labels(locale);
            assert!(open.contains("Yozma"), "{locale:?}");
            assert!(!quit.is_empty(), "{locale:?}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn only_the_copy_in_the_install_folder_counts_as_installed() {
        let local = Path::new("C:/Users/x/AppData/Local");
        assert!(is_installed_copy(Path::new("C:/Users/x/AppData/Local/Yozma/Yozma.exe"), Some(local)));
        assert!(!is_installed_copy(Path::new("D:/yozma/target/release/yozma-desktop.exe"), Some(local)));
        assert!(!is_installed_copy(Path::new("C:/Users/x/AppData/Local/Yozma2/Yozma.exe"), Some(local)));
        assert!(!is_installed_copy(Path::new("C:/Users/x/AppData/Local/Yozma/Yozma.exe"), None));
    }

    #[test]
    fn raw_input_stays_off_or_the_hook_goes_deaf_while_the_hub_has_focus() {
        // Nothing fails to compile and no unit test notices: only `key-step-e2e.mjs` would.
        assert!(include_str!("main.rs").contains(concat!(".device_event_filter(tauri::DeviceEventFilter::", "Always)")));
    }

    #[test]
    fn only_offered_setting_values_are_accepted() {
        assert!(is_valid_setting("script", "cyrillic"));
        assert!(is_valid_setting("locale", "uz-Cyrl"));
        assert!(is_valid_setting("retention", "never"));
        assert!(is_valid_setting("language_hints", "ru-RU,en-US"));
        assert!(is_valid_setting("theme", "dark"));
        assert!(is_valid_setting("kotib_detect", "off"));
        assert!(is_valid_setting("kotib_summary", "on"));
        assert!(is_valid_setting("kotib_title", "off"));
        assert!(is_valid_setting("kotib_remind", "off"));
        assert!(is_valid_setting("bar_position", "top"));
        assert!(!is_valid_setting("bar_position", "left"));
        assert!(is_valid_setting("sounds", "off"));
        assert!(!is_valid_setting("sounds", "loud"));
        assert!(is_valid_setting("mic_device", ""));
        assert!(is_valid_setting("mic_device", "(SHUNCCM) (USB)"));
        assert!(!is_valid_setting("mic_device", &"x".repeat(300)));
        #[cfg(windows)]
        assert!(is_valid_setting("hotkey", "vk:20"));
        assert!(is_valid_setting("hotkey", yozma_win::hook::DEFAULT_HOTKEY));
        assert!(is_valid_setting("new_alphabet_keyboard", "on"));
        assert!(!is_valid_setting("new_alphabet_keyboard", "yes"));
        #[cfg(windows)]
        assert!(is_valid_setting("hotkey", "mouse:x2"));
        #[cfg(windows)]
        assert!(is_valid_setting(ASSISTANT_KEY_SETTING, DEFAULT_ASSISTANT_KEY));
        assert!(!is_valid_setting(ASSISTANT_KEY_SETTING, "vk:65"), "a letter is needed for typing");
        assert!(is_valid_setting(ASSISTANT_VOICE_SETTING, "on") && !is_valid_setting(ASSISTANT_VOICE_SETTING, "yes"));
        assert!(!is_valid_setting("hotkey", "vk:13"), "Enter is needed for typing");
        assert!(is_valid_setting("launch_at_login", "on"));
        assert!(!is_valid_setting("launch_at_login", "yes"));
        assert!(is_valid_setting("style_work", "very_casual"));
        assert!(!is_valid_setting("style_work", "loud"));
        assert!(is_valid_setting("style_work", "own"));
        assert!(is_valid_setting("style_own", "Qisqa va samimiy"));
        assert!(!is_valid_setting("style_own", &"x".repeat(501)));
        assert!(is_valid_setting("cleanup", "medium"));
        assert!(!is_valid_setting("cleanup", "heavy"));
        assert!(is_valid_setting("transforms_enabled", "off"));
        assert!(is_valid_setting("live_text", "off"));
        assert!(is_valid_setting("speech_engine", "cloud"));
        assert!(!is_valid_setting("speech_engine", "server"));
        assert!(is_valid_setting("transform_auto", ""));
        assert!(!is_valid_setting("transform_auto", &"x".repeat(65)));
        assert!(is_valid_setting("onboarded", "1"));
        assert!(!is_valid_setting("onboarded", "0"), "the setup is only ever finished, never undone");
        assert!(!is_valid_setting("theme", "neon"));
        assert!(!is_valid_setting("script", "arabic"));
        assert!(!is_valid_setting("language_hints", "uz-UZ"), "alone it turned Russian into Uzbek");
        assert!(!is_valid_setting("anything", "x"));
    }
}
