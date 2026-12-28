//! The error catalog: every failure the user can meet, in all four interface languages,
//! each with one concrete thing to do about it.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Locale {
    #[default]
    UzLatin,
    UzCyrillic,
    Russian,
    English,
}

impl Locale {
    pub const ALL: [Locale; 4] = [Locale::UzLatin, Locale::UzCyrillic, Locale::Russian, Locale::English];

    pub fn as_str(self) -> &'static str {
        match self {
            Locale::UzLatin => "uz-Latn",
            Locale::UzCyrillic => "uz-Cyrl",
            Locale::Russian => "ru",
            Locale::English => "en",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|locale| locale.as_str() == value)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ErrorCode {
    MicDeniedGlobal,
    MicDeniedDesktop,
    MicNotFound,
    MicBusy,
    MicSilent,
    NetOffline,
    AuthExpired,
    /// On the free Gemini tier only named test accounts may dictate.
    AccessRestricted,
    QuotaExceeded,
    SttTimeout,
    SttFailed,
    SttEmpty,
    TargetElevated,
    TargetPassword,
    TargetNotEditable,
    /// macOS does not let Yozma type into other apps: the text is on the clipboard.
    TypingNotAllowed,
    TargetFocusChanged,
    TargetUncertain,
    InsertFailed,
    ClipboardBusy,
    HotkeyConflict,
    /// The coding assistant that was meant is not open.
    AssistantGone,
    /// It has asked something, such as whether it may run a command: words written now could be taken for a yes.
    AssistantAsks,
    /// Something the person has not sent yet stands where the words would go.
    AssistantBusy,
    /// Not certain enough that the words would arrive as words.
    AssistantUnsure,
}

/// What the bar offers next to the message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recovery {
    None,
    /// Send the audio still held in memory again.
    Retry,
    /// The text is ready; put it on the clipboard.
    Copy,
    OpenMicPrivacySettings,
    OpenSoundSettings,
    /// The one step left is signing in, so the bar offers it instead of just saying so.
    SignIn,
    /// The words ran out: the Hub says when they come back and which plans go further.
    ShowPlans,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Message {
    pub text: &'static str,
    /// Label of the recovery button; empty when there is no button.
    pub action: &'static str,
}

impl ErrorCode {
    pub const ALL: [ErrorCode; 25] = [
        ErrorCode::MicDeniedGlobal,
        ErrorCode::MicDeniedDesktop,
        ErrorCode::MicNotFound,
        ErrorCode::MicBusy,
        ErrorCode::MicSilent,
        ErrorCode::NetOffline,
        ErrorCode::AuthExpired,
        ErrorCode::AccessRestricted,
        ErrorCode::QuotaExceeded,
        ErrorCode::SttTimeout,
        ErrorCode::SttFailed,
        ErrorCode::SttEmpty,
        ErrorCode::TargetElevated,
        ErrorCode::TargetPassword,
        ErrorCode::TargetNotEditable,
        ErrorCode::TypingNotAllowed,
        ErrorCode::TargetFocusChanged,
        ErrorCode::TargetUncertain,
        ErrorCode::InsertFailed,
        ErrorCode::ClipboardBusy,
        ErrorCode::HotkeyConflict,
        ErrorCode::AssistantGone,
        ErrorCode::AssistantAsks,
        ErrorCode::AssistantBusy,
        ErrorCode::AssistantUnsure,
    ];

    /// Stable identifier, stored in the database and sent to the UI.
    pub fn as_str(self) -> &'static str {
        match self {
            ErrorCode::MicDeniedGlobal => "MIC_DENIED_GLOBAL",
            ErrorCode::MicDeniedDesktop => "MIC_DENIED_DESKTOP",
            ErrorCode::MicNotFound => "MIC_NOT_FOUND",
            ErrorCode::MicBusy => "MIC_BUSY",
            ErrorCode::MicSilent => "MIC_SILENT",
            ErrorCode::NetOffline => "NET_OFFLINE",
            ErrorCode::AuthExpired => "AUTH_EXPIRED",
            ErrorCode::AccessRestricted => "ACCESS_RESTRICTED",
            ErrorCode::QuotaExceeded => "QUOTA_EXCEEDED",
            ErrorCode::SttTimeout => "STT_TIMEOUT",
            ErrorCode::SttFailed => "STT_FAILED",
            ErrorCode::SttEmpty => "STT_EMPTY",
            ErrorCode::TargetElevated => "TARGET_ELEVATED",
            ErrorCode::TargetPassword => "TARGET_PASSWORD",
            ErrorCode::TargetNotEditable => "TARGET_NOT_EDITABLE",
            ErrorCode::TypingNotAllowed => "TYPING_NOT_ALLOWED",
            ErrorCode::TargetFocusChanged => "TARGET_FOCUS_CHANGED",
            ErrorCode::TargetUncertain => "TARGET_UNCERTAIN",
            ErrorCode::InsertFailed => "INSERT_FAILED",
            ErrorCode::ClipboardBusy => "CLIPBOARD_BUSY",
            ErrorCode::HotkeyConflict => "HOTKEY_CONFLICT",
            ErrorCode::AssistantGone => "ASSISTANT_GONE",
            ErrorCode::AssistantAsks => "ASSISTANT_ASKS",
            ErrorCode::AssistantBusy => "ASSISTANT_BUSY",
            ErrorCode::AssistantUnsure => "ASSISTANT_UNSURE",
        }
    }

    pub fn recovery(self) -> Recovery {
        match self {
            ErrorCode::MicDeniedGlobal | ErrorCode::MicDeniedDesktop => Recovery::OpenMicPrivacySettings,
            ErrorCode::MicNotFound | ErrorCode::MicSilent => Recovery::OpenSoundSettings,
            ErrorCode::NetOffline | ErrorCode::SttTimeout | ErrorCode::SttFailed => Recovery::Retry,
            ErrorCode::TargetElevated
            | ErrorCode::TargetPassword
            | ErrorCode::TargetNotEditable
            | ErrorCode::TypingNotAllowed
            | ErrorCode::TargetFocusChanged
            | ErrorCode::TargetUncertain
            | ErrorCode::InsertFailed
            | ErrorCode::ClipboardBusy
            | ErrorCode::AssistantGone
            | ErrorCode::AssistantAsks
            | ErrorCode::AssistantBusy
            | ErrorCode::AssistantUnsure => Recovery::Copy,
            ErrorCode::AuthExpired => Recovery::SignIn,
            ErrorCode::QuotaExceeded => Recovery::ShowPlans,
            ErrorCode::MicBusy | ErrorCode::AccessRestricted | ErrorCode::SttEmpty | ErrorCode::HotkeyConflict => Recovery::None,
        }
    }

    pub fn message(self, locale: Locale) -> Message {
        self.message_on(locale, cfg!(target_os = "macos"))
    }

    fn message_on(self, locale: Locale, mac: bool) -> Message {
        if mac && self == ErrorCode::MicDeniedGlobal {
            let (text, action) = mac_denied(locale);
            return Message { text, action };
        }
        if !mac && self == ErrorCode::TypingNotAllowed {
            let (text, action) = copied_with_ctrl(locale);
            return Message { text, action };
        }
        let (text, action) = match locale {
            Locale::UzLatin => self.uz_latin(),
            Locale::UzCyrillic => self.uz_cyrillic(),
            Locale::Russian => self.russian(),
            Locale::English => self.english(),
        };
        Message { text, action }
    }

    fn uz_latin(self) -> (&'static str, &'static str) {
        match self {
            ErrorCode::MicDeniedGlobal => ("Windows mikrofonga ruxsat bermagan", "Sozlamani oçiş"),
            ErrorCode::MicDeniedDesktop => ("“Iş stoli ilovalariga ruxsat” kaliti öçiq", "Sozlamani oçiş"),
            ErrorCode::MicNotFound => ("Mikrofon topilmadi", "Ovoz sozlamalari"),
            ErrorCode::MicBusy => ("Mikrofonni boşqa dastur band qilgan", ""),
            ErrorCode::MicSilent => ("Mikrofondan ovoz kelmayapti", "Ovoz sozlamalari"),
            ErrorCode::NetOffline => ("Internet yöq, ovoz xotirada turibdi", "Qayta uriniş"),
            ErrorCode::AuthExpired => ("Diktant uçun kiriş kerak", "Kiriş"),
            ErrorCode::AccessRestricted => ("Bu akkauntga hozirça ruxsat yöq", ""),
            ErrorCode::QuotaExceeded => ("Söz limiti tugadi", "Tariflar"),
            ErrorCode::SttTimeout => ("Javob juda keç keldi", "Qayta uriniş"),
            ErrorCode::SttFailed => ("Matnga aylantirib bölmadi", "Qayta uriniş"),
            ErrorCode::SttEmpty => ("Ovoz eşitilmadi", ""),
            ErrorCode::TargetElevated => ("Oyna administrator huquqida, matn tayyor", "Nusxalaş"),
            ErrorCode::TargetPassword => ("Parol maydoniga kiritilmaydi, matn tayyor", "Nusxalaş"),
            ErrorCode::TargetNotEditable => ("Matn maydoniga bosing, matn tayyor", "Nusxalaş"),
            ErrorCode::TypingNotAllowed => ("Nusxalandi, ⌘V bosing", "Nusxalaş"),
            ErrorCode::TargetFocusChanged => ("Oyna özgardi, matn tayyor", "Nusxalaş"),
            ErrorCode::TargetUncertain => ("Maydonni tekşirib bölmadi, matn tayyor", "Nusxalaş"),
            ErrorCode::InsertFailed => ("Kiritib bölmadi, matn tayyor", "Nusxalaş"),
            ErrorCode::ClipboardBusy => ("Clipboard band, matn tayyor", "Nusxalaş"),
            ErrorCode::HotkeyConflict => ("Tugmani boşqa dastur egallagan", ""),
            ErrorCode::AssistantGone => ("Oçiq yordamçi topilmadi, matn tayyor", "Nusxalaş"),
            ErrorCode::AssistantAsks => ("Yordamçi javobingizni kutyapti, yozilmadi", "Nusxalaş"),
            ErrorCode::AssistantBusy => ("Yordamçida yuborilmagan matn turibdi", "Nusxalaş"),
            ErrorCode::AssistantUnsure => ("Yordamçiga yozib bölmadi, matn tayyor", "Nusxalaş"),
        }
    }

    fn uz_cyrillic(self) -> (&'static str, &'static str) {
        match self {
            ErrorCode::MicDeniedGlobal => ("Windows микрофонга рухсат бермаган", "Созламани очиш"),
            ErrorCode::MicDeniedDesktop => ("“Иш столи иловаларига рухсат” калити ўчиқ", "Созламани очиш"),
            ErrorCode::MicNotFound => ("Микрофон топилмади", "Овоз созламалари"),
            ErrorCode::MicBusy => ("Микрофонни бошқа дастур банд қилган", ""),
            ErrorCode::MicSilent => ("Микрофондан овоз келмаяпти", "Овоз созламалари"),
            ErrorCode::NetOffline => ("Интернет йўқ, овоз хотирада турибди", "Қайта уриниш"),
            ErrorCode::AuthExpired => ("Диктант учун кириш керак", "Кириш"),
            ErrorCode::AccessRestricted => ("Бу аккаунтга ҳозирча рухсат йўқ", ""),
            ErrorCode::QuotaExceeded => ("Сўз лимити тугади", "Тарифлар"),
            ErrorCode::SttTimeout => ("Жавоб жуда кеч келди", "Қайта уриниш"),
            ErrorCode::SttFailed => ("Матнга айлантириб бўлмади", "Қайта уриниш"),
            ErrorCode::SttEmpty => ("Овоз эшитилмади", ""),
            ErrorCode::TargetElevated => ("Ойна администратор ҳуқуқида, матн тайёр", "Нусхалаш"),
            ErrorCode::TargetPassword => ("Парол майдонига киритилмайди, матн тайёр", "Нусхалаш"),
            ErrorCode::TargetNotEditable => ("Матн майдонига босинг, матн тайёр", "Нусхалаш"),
            ErrorCode::TypingNotAllowed => ("Нусхаланди, ⌘V босинг", "Нусхалаш"),
            ErrorCode::TargetFocusChanged => ("Ойна ўзгарди, матн тайёр", "Нусхалаш"),
            ErrorCode::TargetUncertain => ("Майдонни текшириб бўлмади, матн тайёр", "Нусхалаш"),
            ErrorCode::InsertFailed => ("Киритиб бўлмади, матн тайёр", "Нусхалаш"),
            ErrorCode::ClipboardBusy => ("Clipboard банд, матн тайёр", "Нусхалаш"),
            ErrorCode::HotkeyConflict => ("Тугмани бошқа дастур эгаллаган", ""),
            ErrorCode::AssistantGone => ("Очиқ ёрдамчи топилмади, матн тайёр", "Нусхалаш"),
            ErrorCode::AssistantAsks => ("Ёрдамчи жавобингизни кутяпти, ёзилмади", "Нусхалаш"),
            ErrorCode::AssistantBusy => ("Ёрдамчида юборилмаган матн турибди", "Нусхалаш"),
            ErrorCode::AssistantUnsure => ("Ёрдамчига ёзиб бўлмади, матн тайёр", "Нусхалаш"),
        }
    }

    fn russian(self) -> (&'static str, &'static str) {
        match self {
            ErrorCode::MicDeniedGlobal => ("Windows запрещает доступ к микрофону", "Открыть настройки"),
            ErrorCode::MicDeniedDesktop => ("Выключен доступ для классических приложений", "Открыть настройки"),
            ErrorCode::MicNotFound => ("Микрофон не найден", "Настройки звука"),
            ErrorCode::MicBusy => ("Микрофон занят другой программой", ""),
            ErrorCode::MicSilent => ("С микрофона не идёт звук", "Настройки звука"),
            ErrorCode::NetOffline => ("Нет интернета, запись осталась в памяти", "Повторить"),
            ErrorCode::AuthExpired => ("Чтобы диктовать, нужно войти", "Войти"),
            ErrorCode::AccessRestricted => ("Для этого аккаунта доступ пока закрыт", ""),
            ErrorCode::QuotaExceeded => ("Лимит слов исчерпан", "Тарифы"),
            ErrorCode::SttTimeout => ("Ответ пришёл слишком поздно", "Повторить"),
            ErrorCode::SttFailed => ("Не удалось распознать речь", "Повторить"),
            ErrorCode::SttEmpty => ("Речь не услышана", ""),
            ErrorCode::TargetElevated => ("Окно запущено от администратора, текст готов", "Копировать"),
            ErrorCode::TargetPassword => ("В поле пароля текст не вставляется, текст готов", "Копировать"),
            ErrorCode::TargetNotEditable => ("Нажмите на поле ввода, текст готов", "Копировать"),
            ErrorCode::TypingNotAllowed => ("Скопировано, нажмите ⌘V", "Копировать"),
            ErrorCode::TargetFocusChanged => ("Окно сменилось, текст готов", "Копировать"),
            ErrorCode::TargetUncertain => ("Не удалось проверить поле, текст готов", "Копировать"),
            ErrorCode::InsertFailed => ("Не удалось вставить, текст готов", "Копировать"),
            ErrorCode::ClipboardBusy => ("Буфер обмена занят, текст готов", "Копировать"),
            ErrorCode::HotkeyConflict => ("Клавишу заняла другая программа", ""),
            ErrorCode::AssistantGone => ("Открытый помощник не найден, текст готов", "Копировать"),
            ErrorCode::AssistantAsks => ("Помощник ждёт вашего ответа, не отправлено", "Копировать"),
            ErrorCode::AssistantBusy => ("У помощника уже есть неотправленный текст", "Копировать"),
            ErrorCode::AssistantUnsure => ("Не удалось написать помощнику, текст готов", "Копировать"),
        }
    }

    fn english(self) -> (&'static str, &'static str) {
        match self {
            ErrorCode::MicDeniedGlobal => ("Windows is blocking the microphone", "Open settings"),
            ErrorCode::MicDeniedDesktop => ("“Let desktop apps access” is off", "Open settings"),
            ErrorCode::MicNotFound => ("No microphone found", "Sound settings"),
            ErrorCode::MicBusy => ("Another app is using the microphone", ""),
            ErrorCode::MicSilent => ("No sound from the microphone", "Sound settings"),
            ErrorCode::NetOffline => ("No internet, your audio is still in memory", "Try again"),
            ErrorCode::AuthExpired => ("Sign in to dictate", "Sign in"),
            ErrorCode::AccessRestricted => ("This account has no access yet", ""),
            ErrorCode::QuotaExceeded => ("Word limit reached", "Plans"),
            ErrorCode::SttTimeout => ("The answer took too long", "Try again"),
            ErrorCode::SttFailed => ("Could not transcribe that", "Try again"),
            ErrorCode::SttEmpty => ("No speech heard", ""),
            ErrorCode::TargetElevated => ("Window runs as administrator, text is ready", "Copy"),
            ErrorCode::TargetPassword => ("Never typed into password fields, text is ready", "Copy"),
            ErrorCode::TargetNotEditable => ("Click a text field, text is ready", "Copy"),
            ErrorCode::TypingNotAllowed => ("Copied, press ⌘V", "Copy"),
            ErrorCode::TargetFocusChanged => ("The window changed, text is ready", "Copy"),
            ErrorCode::TargetUncertain => ("Could not check this field, text is ready", "Copy"),
            ErrorCode::InsertFailed => ("Could not insert, text is ready", "Copy"),
            ErrorCode::ClipboardBusy => ("Clipboard is busy, text is ready", "Copy"),
            ErrorCode::HotkeyConflict => ("Another app took this key", ""),
            ErrorCode::AssistantGone => ("No open assistant found, text is ready", "Copy"),
            ErrorCode::AssistantAsks => ("The assistant is waiting for your answer, not sent", "Copy"),
            ErrorCode::AssistantBusy => ("The assistant already has unsent text", "Copy"),
            ErrorCode::AssistantUnsure => ("Could not write to the assistant, text is ready", "Copy"),
        }
    }
}

/// Wayland can keep Yozma from typing too, and the key to paste with is another one there.
fn copied_with_ctrl(locale: Locale) -> (&'static str, &'static str) {
    match locale {
        Locale::UzLatin => ("Nusxalandi, Ctrl+V bosing", "Nusxalaş"),
        Locale::UzCyrillic => ("Нусхаланди, Ctrl+V босинг", "Нусхалаш"),
        Locale::Russian => ("Скопировано, нажмите Ctrl+V", "Копировать"),
        Locale::English => ("Copied, press Ctrl+V", "Copy"),
    }
}

/// The one message that names the system.
fn mac_denied(locale: Locale) -> (&'static str, &'static str) {
    match locale {
        Locale::UzLatin => ("macOS mikrofonga ruxsat bermagan", "Sozlamani oçiş"),
        Locale::UzCyrillic => ("macOS микрофонга рухсат бермаган", "Созламани очиш"),
        Locale::Russian => ("macOS запрещает доступ к микрофону", "Открыть настройки"),
        Locale::English => ("macOS is blocking the microphone", "Open settings"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_code_has_a_message_in_every_language() {
        for code in ErrorCode::ALL {
            for locale in Locale::ALL {
                assert!(!code.message(locale).text.is_empty(), "{code:?} {locale:?}");
            }
        }
    }

    #[test]
    fn a_button_exists_exactly_when_there_is_a_recovery() {
        for code in ErrorCode::ALL {
            for locale in Locale::ALL {
                let has_button = !code.message(locale).action.is_empty();
                assert_eq!(has_button, code.recovery() != Recovery::None, "{code:?} {locale:?}");
            }
        }
    }

    #[test]
    fn being_outside_the_trial_is_not_something_a_retry_fixes() {
        assert_eq!(ErrorCode::AccessRestricted.recovery(), Recovery::None);
        assert_eq!(ErrorCode::AccessRestricted.as_str(), "ACCESS_RESTRICTED");
    }

    #[test]
    fn a_mac_is_not_told_about_windows() {
        for locale in Locale::ALL {
            let message = ErrorCode::MicDeniedGlobal.message_on(locale, true);
            assert!(message.text.contains("macOS") && !message.text.contains("Windows"), "{locale:?}");
            assert_eq!(message.action, ErrorCode::MicDeniedGlobal.message_on(locale, false).action);
        }
    }

    #[test]
    fn identifiers_are_unique() {
        let mut names: Vec<_> = ErrorCode::ALL.iter().map(|code| code.as_str()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), ErrorCode::ALL.len());
    }

    #[test]
    fn cyrillic_messages_only_keep_product_names_in_latin() {
        for code in ErrorCode::ALL {
            let message = code.message(Locale::UzCyrillic);
            for text in [message.text, message.action] {
                let cleaned =
                    text.replace("Windows", "").replace("macOS", "").replace("Clipboard", "").replace("⌘V", "").replace("Ctrl+V", "");
                assert!(!cleaned.chars().any(|ch| ch.is_ascii_alphabetic()), "{code:?}: {text}");
            }
        }
    }

    #[test]
    fn official_uzbek_letters_are_used() {
        for code in ErrorCode::ALL {
            let message = code.message(Locale::UzLatin);
            assert!(!message.text.contains('\''), "{code:?}");
            assert!(!message.action.contains('\''), "{code:?}");
        }
    }

    #[test]
    fn locale_round_trips() {
        for locale in Locale::ALL {
            assert_eq!(Locale::parse(locale.as_str()), Some(locale));
        }
        assert_eq!(Locale::parse("fr"), None);
    }
}
