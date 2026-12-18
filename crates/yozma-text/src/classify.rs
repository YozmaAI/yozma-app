/// Best guess at a single word's language. `Unknown` means the sentence decides.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    Uzbek,
    Russian,
    English,
    Unknown,
}

const UZBEK_CYRILLIC_WORDS: &[&str] = &[
    "ва",
    "бу",
    "шу",
    "у",
    "мен",
    "сен",
    "биз",
    "сиз",
    "улар",
    "бор",
    "учун",
    "билан",
    "лекин",
    "аммо",
    "эса",
    "бир",
    "икки",
    "уч",
    "беш",
    "олти",
    "етти",
    "саккиз",
    "ўн",
    "кун",
    "соат",
    "бугун",
    "эртага",
    "кеча",
    "кейин",
    "энди",
    "яна",
    "жуда",
    "яхши",
    "нима",
    "ким",
    "қачон",
    "катта",
    "кичик",
    "иш",
    "уй",
    "ота",
    "она",
    "бола",
    "болалар",
    "дўст",
    "салом",
    "раҳмат",
    "марта",
    "та",
    "ни",
    "да",
    "дан",
    "га",
    "деб",
    "эди",
    "экан",
    "керак",
    "мумкин",
    "жума",
    "шанба",
    "якшанба",
    "душанба",
    "сешанба",
    "чоршанба",
    "пайшанба",
    "тайёр",
];

const RUSSIAN_WORDS: &[&str] = &[
    "и",
    "в",
    "на",
    "не",
    "что",
    "это",
    "я",
    "он",
    "она",
    "мы",
    "вы",
    "они",
    "с",
    "по",
    "за",
    "для",
    "как",
    "но",
    "а",
    "то",
    "все",
    "так",
    "его",
    "её",
    "от",
    "из",
    "к",
    "до",
    "же",
    "ли",
    "бы",
    "или",
    "если",
    "когда",
    "уже",
    "ещё",
    "еще",
    "очень",
    "можно",
    "нужно",
    "надо",
    "сейчас",
    "сегодня",
    "завтра",
    "вчера",
    "потом",
    "кстати",
    "короче",
    "давай",
    "слушай",
    "нормально",
    "пожалуйста",
    "спасибо",
    "здравствуйте",
    "привет",
    "договор",
    "оплата",
    "заказ",
    "скидка",
    "отчёт",
    "отчет",
    "клиент",
    "менеджер",
    "принципе",
    "занят",
    "перенести",
];

const RUSSIAN_SUFFIXES: &[&str] = &[
    "ого", "его", "ому", "ему", "ать", "ять", "ить", "еть", "ется", "ются", "ться", "ость", "ости", "ение", "ание", "ный", "ная", "ное",
    "ные", "ных", "ыми", "ими", "ешь", "ишь", "ете", "ите", "ая", "ое", "ые", "ся",
];

const UZBEK_SUFFIXES: &[&str] = &[
    "лар",
    "ларни",
    "ларга",
    "ларда",
    "лардан",
    "нинг",
    "ган",
    "моқ",
    "миз",
    "мон",
    "гача",
    "лик",
    "чи",
    "ди",
    "дим",
    "дик",
    "ман",
    "сан",
    "ни",
    "га",
    "да",
    "дан",
    "ми",
];

/// Common English words Gemini may keep in Latin inside Uzbek speech.
/// Words with `w` or a lone `c` are caught by spelling, since Uzbek Latin has neither.
const ENGLISH_WORDS: &[&str] = &[
    "the",
    "and",
    "for",
    "you",
    "are",
    "this",
    "that",
    "with",
    "have",
    "not",
    "but",
    "from",
    "they",
    "will",
    "your",
    "meeting",
    "deadline",
    "feedback",
    "deploy",
    "update",
    "server",
    "online",
    "link",
    "email",
    "post",
    "file",
    "task",
    "bug",
    "fix",
    "review",
    "design",
    "startup",
    "pitch",
    "deck",
    "team",
    "marketing",
    "manager",
    "overtime",
    "zoom",
    "google",
    "telegram",
    "instagram",
    "excel",
    "drive",
    "production",
    "code",
    "laptop",
    "powerbank",
    "report",
    "project",
    "app",
    "chat",
    "message",
    "call",
    "sprint",
    "release",
    "backend",
    "frontend",
];

fn lower(word: &str) -> String {
    word.to_lowercase()
}

/// Classifies a Cyrillic word as Uzbek or Russian from letters, common words and endings.
pub fn classify_cyrillic_word(word: &str) -> Language {
    let word = lower(word);
    // These letters exist only in Uzbek Cyrillic, or only in Russian.
    if word.chars().any(|c| matches!(c, 'ў' | 'қ' | 'ғ' | 'ҳ')) {
        return Language::Uzbek;
    }
    if word.chars().any(|c| matches!(c, 'щ' | 'ы')) {
        return Language::Russian;
    }
    if RUSSIAN_WORDS.contains(&word.as_str()) {
        return Language::Russian;
    }
    if UZBEK_CYRILLIC_WORDS.contains(&word.as_str()) {
        return Language::Uzbek;
    }
    if word.chars().count() >= 5 {
        if RUSSIAN_SUFFIXES.iter().any(|suffix| word.ends_with(suffix)) {
            return Language::Russian;
        }
        if UZBEK_SUFFIXES.iter().any(|suffix| word.ends_with(suffix)) {
            return Language::Uzbek;
        }
    }
    Language::Unknown
}

/// Classifies a Latin word as Uzbek or English, for conversion to Cyrillic.
pub fn classify_latin_word(word: &str) -> Language {
    let word = lower(word);
    if word.contains(['ʻ', 'ʼ', 'ö', 'ğ', 'ş', 'ç']) || word.contains("o'") || word.contains("g'") {
        return Language::Uzbek;
    }
    if ENGLISH_WORDS.contains(&word.as_str()) {
        return Language::English;
    }
    let without_ch = word.replace("ch", "");
    if word.contains('w') || without_ch.contains('c') {
        return Language::English;
    }
    Language::Unknown
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uzbek_only_letters_decide_immediately() {
        assert_eq!(classify_cyrillic_word("қиламиз"), Language::Uzbek);
        assert_eq!(classify_cyrillic_word("Ўзбек"), Language::Uzbek);
    }

    #[test]
    fn russian_only_letters_decide_immediately() {
        assert_eq!(classify_cyrillic_word("вы"), Language::Russian);
        assert_eq!(classify_cyrillic_word("ещё"), Language::Russian);
        assert_eq!(classify_cyrillic_word("щука"), Language::Russian);
    }

    #[test]
    fn common_words_and_endings_decide_the_rest() {
        assert_eq!(classify_cyrillic_word("бугун"), Language::Uzbek);
        assert_eq!(classify_cyrillic_word("ишлардан"), Language::Uzbek);
        assert_eq!(classify_cyrillic_word("договор"), Language::Russian);
        assert_eq!(classify_cyrillic_word("новая"), Language::Russian);
        assert_eq!(classify_cyrillic_word("директор"), Language::Unknown);
    }

    #[test]
    fn latin_words_with_foreign_letters_are_english() {
        assert_eq!(classify_latin_word("feedback"), Language::English);
        assert_eq!(classify_latin_word("meeting"), Language::English);
        assert_eq!(classify_latin_word("Windows"), Language::English);
        assert_eq!(classify_latin_word("choy"), Language::Unknown);
        assert_eq!(classify_latin_word("oʻqituvchi"), Language::Uzbek);
    }
}
