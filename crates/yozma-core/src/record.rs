//! What gets remembered about a dictation: never audio, and text only on this machine.

/// Timings of one dictation in milliseconds, for measuring against the latency target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LatencyReport {
    pub mic_open_ms: Option<u64>,
    /// From the key press until the provider could accept audio.
    pub stt_ready_ms: Option<u64>,
    /// From letting go until the text reached the target. The number the target is about.
    pub release_to_text_ms: Option<u64>,
    /// From end of audio until the transcript arrived.
    pub stt_final_ms: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InsertMethod {
    Paste,
    Type,
    /// Yozma's own page puts it in its field.
    Page,
    Undo,
}

impl InsertMethod {
    pub fn as_str(self) -> &'static str {
        match self {
            InsertMethod::Paste => "paste",
            InsertMethod::Type => "type",
            InsertMethod::Page => "page",
            InsertMethod::Undo => "undo",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InsertionAttempt {
    pub id: String,
    pub method: Option<InsertMethod>,
    /// `ok`, `refused` or `failed`.
    pub result: &'static str,
    pub error_code: Option<&'static str>,
    pub at_ms: u64,
}

/** A dictation's audio, IMA ADPCM (`crate::adpcm`). Shared, and shown in logs by its size only. */
#[derive(Clone, PartialEq, Eq)]
pub struct RecordedAudio(pub std::sync::Arc<Vec<u8>>);

impl std::fmt::Debug for RecordedAudio {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "RecordedAudio({} bytes)", self.0.len())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SessionRecord {
    pub id: String,
    pub state: String,
    pub trigger: &'static str,
    pub locale_hint: String,
    pub started_at_ms: u64,
    pub ended_at_ms: Option<u64>,
    pub duration_ms: u64,
    pub word_count: u32,
    /// Words the dictionary, cleanup and style changed, for the statistics.
    pub fixes: u32,
    /// Of those, the ones the dictionary put right.
    pub dictionary_fixes: u32,
    /// A broad category only: which programs someone uses is nobody's business.
    pub app_category: &'static str,
    pub stt_provider: String,
    pub stt_model: String,
    pub error_code: Option<&'static str>,
    pub latency: LatencyReport,
    pub raw: Option<String>,
    pub normalized: Option<String>,
    pub final_text: Option<String>,
    pub attempts: Vec<InsertionAttempt>,
    /// Set once, when the dictation ends, if audio is kept. Later saves of the row leave it alone.
    pub audio: Option<RecordedAudio>,
}

// Windows process names (a Mac's app names arrive in the same form, see `mac/target.rs`), then
// Android package names. Compared in lowercase.
const BROWSERS: &[&str] = &[
    "chrome.exe",
    "msedge.exe",
    "firefox.exe",
    "opera.exe",
    "brave.exe",
    "browser.exe",
    "safari.exe",
    "arc.exe",
    "com.android.chrome",
    "org.mozilla.firefox",
    "com.opera.browser",
    "com.opera.mini.native",
    "com.microsoft.emmx",
    "com.brave.browser",
    "com.yandex.browser",
    "com.sec.android.app.sbrowser",
    "com.mi.globalbrowser",
    "com.android.browser",
];
const CHAT: &[&str] = &[
    "telegram.exe",
    "discord.exe",
    "slack.exe",
    "teams.exe",
    "ms-teams.exe",
    "whatsapp.exe",
    "viber.exe",
    "signal.exe",
    "messenger.exe",
    "skype.exe",
    "zoom.exe",
    "org.telegram.messenger",
    "org.telegram.messenger.web",
    "org.thunderdog.challegram",
    "com.whatsapp",
    "com.whatsapp.w4b",
    "com.discord",
    "com.viber.voip",
    "org.thoughtcrime.securesms",
    "com.facebook.orca",
    "com.instagram.android",
    "com.slack",
    "com.microsoft.teams",
    "us.zoom.videomeetings",
    "com.skype.raider",
    "com.google.android.apps.messaging",
    "com.samsung.android.messaging",
    "com.android.mms",
];
const OFFICE: &[&str] = &[
    "winword.exe",
    "wps.exe",
    "et.exe",
    "wpp.exe",
    "excel.exe",
    "powerpnt.exe",
    "1cv8.exe",
    "1cv8c.exe",
    "pages.exe",
    "numbers.exe",
    "keynote.exe",
    "com.google.android.apps.docs.editors.docs",
    "com.google.android.apps.docs.editors.sheets",
    "com.microsoft.office.word",
    "com.microsoft.office.officehubrow",
    "cn.wps.moffice_eng",
];
const EMAIL: &[&str] = &[
    "outlook.exe",
    "olk.exe",
    "thunderbird.exe",
    "mailspring.exe",
    "mail.exe",
    "com.google.android.gm",
    "com.microsoft.office.outlook",
    "com.samsung.android.email.provider",
    "ru.mail.mailapp",
    "ru.yandex.mail",
];
const AI: &[&str] = &[
    "chatgpt.exe",
    "claude.exe",
    "copilot.exe",
    "com.openai.chatgpt",
    "com.anthropic.claude",
    "com.google.android.apps.bard",
    "com.microsoft.copilot",
];
const CODE: &[&str] = &["code.exe", "devenv.exe", "idea64.exe", "pycharm64.exe", "webstorm64.exe", "cursor.exe", "xcode.exe", "zed.exe"];
const TERMINALS: &[&str] = &[
    "windowsterminal.exe",
    "conhost.exe",
    "cmd.exe",
    "powershell.exe",
    "pwsh.exe",
    "mintty.exe",
    "putty.exe",
    "kitty.exe",
    "terminal.exe",
    "iterm2.exe",
    "warp.exe",
    "com.termux",
];
const NOTES: &[&str] = &[
    "notepad.exe",
    "notepad++.exe",
    "wordpad.exe",
    "obsidian.exe",
    "notes.exe",
    "notion.exe",
    "com.google.android.keep",
    "com.samsung.android.app.notes",
    "com.miui.notes",
    "md.obsidian",
    "notion.id",
    "com.microsoft.office.onenote",
];

pub fn app_category(process_name: &str) -> &'static str {
    let name = process_name.to_ascii_lowercase();
    let name = name.as_str();
    if BROWSERS.contains(&name) {
        "browser"
    } else if CHAT.contains(&name) {
        "chat"
    } else if OFFICE.contains(&name) {
        "office"
    } else if EMAIL.contains(&name) {
        "email"
    } else if AI.contains(&name) {
        "ai"
    } else if CODE.contains(&name) {
        "code"
    } else if TERMINALS.contains(&name) {
        "terminal"
    } else if NOTES.contains(&name) {
        "notes"
    } else {
        "other"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn categories_ignore_case_and_never_echo_the_program() {
        assert_eq!(app_category("Telegram.EXE"), "chat");
        assert_eq!(app_category("wps.exe"), "office");
        assert_eq!(app_category("OUTLOOK.EXE"), "email");
        assert_eq!(app_category("chatgpt.exe"), "ai");
        assert_eq!(app_category("secret-tool.exe"), "other");
    }

    #[test]
    fn android_packages_fall_into_the_same_kinds() {
        assert_eq!(app_category("org.telegram.messenger"), "chat");
        assert_eq!(app_category("com.whatsapp"), "chat");
        assert_eq!(app_category("com.google.android.gm"), "email");
        assert_eq!(app_category("com.android.chrome"), "browser");
        assert_eq!(app_category("com.openai.chatgpt"), "ai");
        assert_eq!(app_category("com.google.android.keep"), "notes");
        assert_eq!(app_category("com.termux"), "terminal");
        assert_eq!(app_category("uz.some.bank"), "other");
    }

    #[test]
    fn every_kind_is_one_the_server_knows() {
        // packages/shared SttApp: a kind the server does not know is dropped, never an error, but
        // it would lose its formatting.
        const SERVER: [&str; 9] = ["browser", "chat", "office", "email", "ai", "code", "terminal", "notes", "other"];
        for name in BROWSERS.iter().chain(CHAT).chain(OFFICE).chain(EMAIL).chain(AI).chain(CODE).chain(TERMINALS).chain(NOTES) {
            assert!(SERVER.contains(&app_category(name)), "{name}");
            assert_ne!(app_category(name), "other", "{name} is listed, so it has a kind");
        }
    }
}
