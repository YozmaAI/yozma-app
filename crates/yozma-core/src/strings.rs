//! Bar wording other than errors, in all four interface languages.

use crate::assistant::{Assistant, Turn};
use crate::errors::Locale;
use crate::ports::Notice;
use std::borrow::Cow;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Label {
    /// Shown when hovering the idle bar.
    Hint,
    /// Shown when hovering the clock of a meeting.
    Meeting,
    Undo,
    Original,
    Cancelled,
    Restore,
    /// Accessible name for the × button.
    Close,
    /// Lets an assistant have what was said.
    Send,
    /// Keeps it from the assistant.
    Keep,
    /// Shows the assistant's window.
    Open,
}

impl Label {
    pub const ALL: [Label; 10] = [
        Label::Hint,
        Label::Meeting,
        Label::Undo,
        Label::Original,
        Label::Cancelled,
        Label::Restore,
        Label::Close,
        Label::Send,
        Label::Keep,
        Label::Open,
    ];

    pub fn text(self, locale: Locale) -> &'static str {
        match (self, locale) {
            (Label::Hint, Locale::UzLatin) => "Bosing yoki tugmani bosib turib gapiring",
            (Label::Hint, Locale::UzCyrillic) => "Босинг ёки тугмани босиб туриб гапиринг",
            (Label::Hint, Locale::Russian) => "Нажмите или удерживайте клавишу и говорите",
            (Label::Hint, Locale::English) => "Click, or hold the key and speak",
            (Label::Meeting, Locale::UzLatin) => "Uçraşuv yozilyapti. Oçiş uçun bosing",
            (Label::Meeting, Locale::UzCyrillic) => "Учрашув ёзиляпти. Очиш учун босинг",
            (Label::Meeting, Locale::Russian) => "Встреча записывается. Нажмите, чтобы открыть",
            (Label::Meeting, Locale::English) => "Writing down the meeting. Click to open",
            (Label::Undo, Locale::UzLatin) => "Bekor qiliş",
            (Label::Undo, Locale::UzCyrillic) => "Бекор қилиш",
            (Label::Undo, Locale::Russian) => "Отменить",
            (Label::Undo, Locale::English) => "Undo",
            (Label::Original, Locale::UzLatin) => "Asl matn",
            (Label::Original, Locale::UzCyrillic) => "Асл матн",
            (Label::Original, Locale::Russian) => "Исходный текст",
            (Label::Original, Locale::English) => "Original",
            (Label::Cancelled, Locale::UzLatin) => "Bekor qilindi",
            (Label::Cancelled, Locale::UzCyrillic) => "Бекор қилинди",
            (Label::Cancelled, Locale::Russian) => "Отменено",
            (Label::Cancelled, Locale::English) => "Cancelled",
            (Label::Restore, Locale::UzLatin) => "Qaytariş",
            (Label::Restore, Locale::UzCyrillic) => "Қайтариш",
            (Label::Restore, Locale::Russian) => "Вернуть",
            (Label::Restore, Locale::English) => "Bring back",
            (Label::Close, Locale::UzLatin) => "Yopiş",
            (Label::Close, Locale::UzCyrillic) => "Ёпиш",
            (Label::Close, Locale::Russian) => "Закрыть",
            (Label::Close, Locale::English) => "Close",
            (Label::Send, Locale::UzLatin) => "Yuboriş",
            (Label::Send, Locale::UzCyrillic) => "Юбориш",
            (Label::Send, Locale::Russian) => "Отправить",
            (Label::Send, Locale::English) => "Send",
            (Label::Keep, Locale::UzLatin) => "Yubormaslik",
            (Label::Keep, Locale::UzCyrillic) => "Юбормаслик",
            (Label::Keep, Locale::Russian) => "Не отправлять",
            (Label::Keep, Locale::English) => "Do not send",
            (Label::Open, Locale::UzLatin) => "Oçiş",
            (Label::Open, Locale::UzCyrillic) => "Очиш",
            (Label::Open, Locale::Russian) => "Открыть",
            (Label::Open, Locale::English) => "Open",
        }
    }
}

pub fn notice_text(notice: Notice, locale: Locale) -> Cow<'static, str> {
    match notice {
        Notice::Learned(words) => Cow::Owned(format!("{}: {}", learned(locale), words.as_str())),
        Notice::Told(to) => Cow::Owned(told(to, locale)),
        Notice::Turned(who, turn) => Cow::Owned(turned(who, turn, locale)),
        notice => Cow::Borrowed(fixed_text(notice, locale)),
    }
}

fn told(to: Assistant, locale: Locale) -> String {
    let name = to.name();
    match locale {
        Locale::UzLatin => format!("{name}ʼga yuborildi"),
        Locale::UzCyrillic => format!("{name}'га юборилди"),
        Locale::Russian => format!("Отправлено в {name}"),
        Locale::English => format!("Sent to {name}"),
    }
}

fn turned(who: Assistant, turn: Turn, locale: Locale) -> String {
    let name = who.name();
    match (turn, locale) {
        (Turn::Finished, Locale::UzLatin) => format!("{name} tugatdi"),
        (Turn::Finished, Locale::UzCyrillic) => format!("{name} тугатди"),
        (Turn::Finished, Locale::Russian) => format!("{name}: готово"),
        (Turn::Finished, Locale::English) => format!("{name} is done"),
        (Turn::Asks, Locale::UzLatin) => format!("{name} javobingizni kutyapti"),
        (Turn::Asks, Locale::UzCyrillic) => format!("{name} жавобингизни кутяпти"),
        (Turn::Asks, Locale::Russian) => format!("{name} ждёт вашего ответа"),
        (Turn::Asks, Locale::English) => format!("{name} is waiting for you"),
        (Turn::Failed, Locale::UzLatin) => format!("{name} töxtab qoldi"),
        (Turn::Failed, Locale::UzCyrillic) => format!("{name} тўхтаб қолди"),
        (Turn::Failed, Locale::Russian) => format!("{name}: работа прервалась"),
        (Turn::Failed, Locale::English) => format!("{name} has stopped"),
    }
}

/// Over the listening pill, while something is being said to an assistant.
pub fn listens(who: Assistant, locale: Locale) -> String {
    let name = who.name();
    match locale {
        Locale::UzLatin => format!("{name} tinglayapti"),
        Locale::UzCyrillic => format!("{name} тинглаяпти"),
        Locale::Russian => format!("{name} слушает"),
        Locale::English => format!("{name} is listening"),
    }
}

fn learned(locale: Locale) -> &'static str {
    match locale {
        Locale::UzLatin => "Luğatga qöşildi",
        Locale::UzCyrillic => "Луғатга қўшилди",
        Locale::Russian => "Добавлено в словарь",
        Locale::English => "Added to the dictionary",
    }
}

fn fixed_text(notice: Notice, locale: Locale) -> &'static str {
    match (notice, locale) {
        (Notice::Learned(_), locale) => learned(locale),
        // They name who: `told` and `turned`.
        (Notice::Told(_) | Notice::Turned(..), _) => "",
        (Notice::NoAssistant, Locale::UzLatin) => "Oçiq yordamçi topilmadi",
        (Notice::NoAssistant, Locale::UzCyrillic) => "Очиқ ёрдамчи топилмади",
        (Notice::NoAssistant, Locale::Russian) => "Открытый помощник не найден",
        (Notice::NoAssistant, Locale::English) => "No open assistant found",
        (Notice::Busy, Locale::UzLatin) => "Oldingisi tugayapti",
        (Notice::Busy, Locale::UzCyrillic) => "Олдингиси тугаяпти",
        (Notice::Busy, Locale::Russian) => "Предыдущая ещё обрабатывается",
        (Notice::Busy, Locale::English) => "Finishing the previous one",
        (Notice::Copied, Locale::UzLatin) => "Nusxalandi",
        (Notice::Copied, Locale::UzCyrillic) => "Нусхаланди",
        (Notice::Copied, Locale::Russian) => "Скопировано",
        (Notice::Copied, Locale::English) => "Copied",
        (Notice::NothingToInsert, Locale::UzLatin) => "Hali matn yöq",
        (Notice::NothingToInsert, Locale::UzCyrillic) => "Ҳали матн йўқ",
        (Notice::NothingToInsert, Locale::Russian) => "Пока нет текста",
        (Notice::NothingToInsert, Locale::English) => "Nothing yet",
        (Notice::TooShort, Locale::UzLatin) => "Juda qisqa, bosib turib gapiring",
        (Notice::TooShort, Locale::UzCyrillic) => "Жуда қисқа, босиб туриб гапиринг",
        (Notice::TooShort, Locale::Russian) => "Слишком коротко, удерживайте и говорите",
        (Notice::TooShort, Locale::English) => "Too short, hold and speak",
        (Notice::UndoRefused, Locale::UzLatin) => "Bekor qilib bölmadi",
        (Notice::UndoRefused, Locale::UzCyrillic) => "Бекор қилиб бўлмади",
        (Notice::UndoRefused, Locale::Russian) => "Отменить не получилось",
        (Notice::UndoRefused, Locale::English) => "Could not undo",
        (Notice::LastInserted, Locale::UzLatin) => "Kiritildi",
        (Notice::LastInserted, Locale::UzCyrillic) => "Киритилди",
        (Notice::LastInserted, Locale::Russian) => "Вставлено",
        (Notice::LastInserted, Locale::English) => "Inserted",
        (Notice::Transformed, Locale::UzLatin) => {
            if cfg!(target_os = "macos") {
                "Almaştirildi, ⌘Z qaytaradi"
            } else {
                "Almaştirildi, Ctrl+Z qaytaradi"
            }
        }
        (Notice::Transformed, Locale::UzCyrillic) => {
            if cfg!(target_os = "macos") {
                "Алмаштирилди, ⌘Z қайтаради"
            } else {
                "Алмаштирилди, Ctrl+Z қайтаради"
            }
        }
        (Notice::Transformed, Locale::Russian) => {
            if cfg!(target_os = "macos") {
                "Заменено, ⌘Z вернёт"
            } else {
                "Заменено, Ctrl+Z вернёт"
            }
        }
        (Notice::Transformed, Locale::English) => {
            if cfg!(target_os = "macos") {
                "Replaced, ⌘Z brings it back"
            } else {
                "Replaced, Ctrl+Z brings it back"
            }
        }
        (Notice::NothingSelected, Locale::UzLatin) => "Avval matnni belgilang",
        (Notice::NothingSelected, Locale::UzCyrillic) => "Аввал матнни белгиланг",
        (Notice::NothingSelected, Locale::Russian) => "Сначала выделите текст",
        (Notice::NothingSelected, Locale::English) => "Select some text first",
        (Notice::PaidTransform, Locale::UzLatin) => "Bu tahrir Plus va Pro tariflarida",
        (Notice::PaidTransform, Locale::UzCyrillic) => "Бу таҳрир Plus ва Pro тарифларида",
        (Notice::PaidTransform, Locale::Russian) => "Эта правка доступна в Plus и Pro",
        (Notice::PaidTransform, Locale::English) => "This edit comes with Plus and Pro",
        (Notice::TransformFailed, Locale::UzLatin) => "Özgartirib bölmadi",
        (Notice::TransformFailed, Locale::UzCyrillic) => "Ўзгартириб бўлмади",
        (Notice::TransformFailed, Locale::Russian) => "Не удалось изменить текст",
        (Notice::TransformFailed, Locale::English) => "Could not change the text",
        (Notice::UpdateReady, Locale::UzLatin) => "Yangi versiya tayyor: Yozmaʼni oçing",
        (Notice::UpdateReady, Locale::UzCyrillic) => "Янги версия тайёр: Yozma'ни очинг",
        (Notice::UpdateReady, Locale::Russian) => "Новая версия готова: откройте Yozma",
        (Notice::UpdateReady, Locale::English) => "New version ready: open Yozma",
        (Notice::Answered, Locale::UzLatin) => "Yozma javob berdi: Yordamʼni oçing",
        (Notice::Answered, Locale::UzCyrillic) => "Yozma жавоб берди: Ёрдамни очинг",
        (Notice::Answered, Locale::Russian) => "Yozma ответила: откройте Помощь",
        (Notice::Answered, Locale::English) => "Yozma answered you: open Help",
        (Notice::VoiceReady, Locale::UzLatin) => "Ovoz profilingiz tayyor: Yozmaʼni oçing",
        (Notice::VoiceReady, Locale::UzCyrillic) => "Овоз профилингиз тайёр: Yozma'ни очинг",
        (Notice::VoiceReady, Locale::Russian) => "Голосовой профиль готов: откройте Yozma",
        (Notice::VoiceReady, Locale::English) => "Your voice profile is ready: open Yozma",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notices() -> [Notice; 20] {
        [
            Notice::Busy,
            Notice::Copied,
            Notice::NothingToInsert,
            Notice::TooShort,
            Notice::UndoRefused,
            Notice::LastInserted,
            Notice::Transformed,
            Notice::NothingSelected,
            Notice::PaidTransform,
            Notice::TransformFailed,
            Notice::UpdateReady,
            Notice::Answered,
            Notice::VoiceReady,
            Notice::Learned(crate::ports::ShortText::new("")),
            Notice::NoAssistant,
            Notice::Told(Assistant::Claude),
            Notice::Told(Assistant::Codex),
            Notice::Turned(Assistant::Claude, Turn::Finished),
            Notice::Turned(Assistant::Codex, Turn::Asks),
            Notice::Turned(Assistant::Claude, Turn::Failed),
        ]
    }

    #[test]
    fn nothing_is_left_blank_in_any_language() {
        for locale in Locale::ALL {
            for label in Label::ALL {
                assert!(!label.text(locale).is_empty());
            }
            for notice in notices() {
                assert!(!notice_text(notice, locale).is_empty());
            }
        }
    }

    #[test]
    fn cyrillic_wording_only_keeps_the_key_name_and_our_name_in_latin() {
        for label in Label::ALL {
            let text = label.text(Locale::UzCyrillic).replace("Caps Lock", "");
            assert!(!text.chars().any(|ch| ch.is_ascii_alphabetic()), "{label:?}");
        }
        for notice in notices() {
            let text = notice_text(notice, Locale::UzCyrillic)
                .replace("Yozma", "")
                .replace("Ctrl+Z", "")
                .replace("⌘Z", "")
                .replace("Claude Code", "")
                .replace("Codex", "")
                .replace("Plus", "")
                .replace("Pro", "");
            let text = text.trim_end_matches([':', ' ']);
            assert!(!text.chars().any(|ch| ch.is_ascii_alphabetic()), "{notice:?}");
        }
    }

    #[test]
    fn a_learned_word_is_named_in_every_language_and_cut_to_fit() {
        let notice = Notice::Learned(crate::ports::ShortText::new("Payme, Clarion"));
        assert_eq!(notice_text(notice, Locale::UzLatin), "Luğatga qöşildi: Payme, Clarion");
        assert_eq!(notice_text(notice, Locale::Russian), "Добавлено в словарь: Payme, Clarion");
        let long = "Ўзбекистон ".repeat(20);
        let cut = crate::ports::ShortText::new(&long);
        assert!(cut.as_str().ends_with('…') && cut.as_str().len() <= 120);
    }
}
