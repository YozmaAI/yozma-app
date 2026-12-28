use crate::{ApostropheStyle, is_apostrophe_like, is_cyrillic, split_words};

const CYRILLIC_VOWELS: &str = "аеёиоуэюяў";
const LATIN_VOWELS: &str = "aeiou";

/// Loanwords whose Latin spelling cannot be mapped back by rule.
const LATIN_TO_CYRILLIC_EXCEPTIONS: &[(&str, &str)] = &[
    ("sirk", "цирк"),
    ("sement", "цемент"),
    ("sex", "цех"),
    ("sentner", "центнер"),
    ("kompyuter", "компьютер"),
    ("yanvar", "январь"),
    ("fevral", "февраль"),
    ("aprel", "апрель"),
    ("iyun", "июнь"),
    ("iyul", "июль"),
    ("sentyabr", "сентябрь"),
    ("oktyabr", "октябрь"),
    ("noyabr", "ноябрь"),
    ("dekabr", "декабрь"),
    ("obyekt", "объект"),
    ("subyekt", "субъект"),
    ("konsert", "концерт"),
    ("ishoq", "исҳоқ"),
    ("mushaf", "мусҳаф"),
    ("pitsa", "пицца"),
];

/// What follows `ts` in loanwords, where the two letters stand for one sound: `militsiya`,
/// `statsionar`, `ofitsial`, `meditsina`, `klassitsizm`, `defitsit`, `genotsid`, `spetsifik`,
/// `mototsikl`, `publitsist`.
const TS_LOAN_I: &[&str] = &["iy", "io", "ia", "ie", "ina", "izm", "ist", "it", "id", "if", "ik"];

/// Whether `ts` after a vowel is the one sound `ц`, from the letters after it. In Uzbek's own words a
/// `t` often just meets an ending or another word: `ket-sa`, `ket-sin`, `sifat-siz`, `hayot-sevar`,
/// `adabiyot-shunos`. There they stay two letters.
fn ts_is_one_sound(rest: &[char]) -> bool {
    let rest: String = rest.iter().collect();
    match rest.chars().next() {
        Some('h' | 'a' | 'ö') => false,
        Some('o') => !rest[1..].starts_with(is_apostrophe_like),
        Some('e') => !rest.starts_with("eva"),
        Some('i') => TS_LOAN_I.iter().any(|loan| rest.starts_with(loan)),
        _ => true,
    }
}

/// Applies the source letter's case to its multi-letter replacement: `Ш` becomes `Sh`
/// in `Шаҳар` and `SH` in `ШАҲАР`.
fn push_cased(out: &mut String, latin: &str, upper: bool, word_is_upper: bool) {
    if !upper {
        out.push_str(latin);
    } else if word_is_upper {
        out.extend(latin.chars().flat_map(char::to_uppercase));
    } else {
        let mut chars = latin.chars();
        if let Some(first) = chars.next() {
            out.extend(first.to_uppercase());
        }
        out.push_str(chars.as_str());
    }
}

/// A lone capital is a title-case word, not an all-caps one.
fn is_all_upper(chars: &[char]) -> bool {
    let letters = chars.iter().filter(|ch| ch.is_alphabetic());
    letters.clone().count() > 1 && letters.clone().all(|ch| ch.is_uppercase())
}

/// Converts Uzbek Cyrillic to Latin by the official rules. Non-Cyrillic text is untouched.
pub fn cyrillic_to_latin(text: &str, style: ApostropheStyle) -> String {
    let mut out = String::with_capacity(text.len() + text.len() / 4);
    for (run, is_word) in split_words(text) {
        if is_word && run.chars().any(is_cyrillic) {
            word_to_latin(run, style, &mut out);
        } else {
            out.push_str(run);
        }
    }
    out
}

fn word_to_latin(word: &str, style: ApostropheStyle, out: &mut String) {
    let chars: Vec<char> = word.chars().collect();
    let word_is_upper = is_all_upper(&chars);
    for (index, &ch) in chars.iter().enumerate() {
        let lower = ch.to_lowercase().next().unwrap_or(ch);
        let upper = ch.is_uppercase();
        let prev = index.checked_sub(1).map(|i| chars[i].to_lowercase().next().unwrap_or(chars[i]));
        let next = chars.get(index + 1).map(|c| c.to_lowercase().next().unwrap_or(*c));
        let at_start = prev.is_none_or(|p| !p.is_alphabetic());
        let after_vowel = prev.is_some_and(|p| CYRILLIC_VOWELS.contains(p));

        let turned = style.turned_comma();
        let tutuq = style.tutuq();
        let new = style == ApostropheStyle::New;
        let latin: String = match lower {
            'а' => "a".into(),
            'б' => "b".into(),
            'в' => "v".into(),
            'г' => "g".into(),
            'д' => "d".into(),
            'е' => {
                if at_start || after_vowel || matches!(prev, Some('ъ' | 'ь')) {
                    "ye".into()
                } else {
                    "e".into()
                }
            }
            'ё' => "yo".into(),
            'ж' => "j".into(),
            'з' => "z".into(),
            'и' => "i".into(),
            'й' => "y".into(),
            'к' => "k".into(),
            'л' => "l".into(),
            'м' => "m".into(),
            'н' => "n".into(),
            'о' => "o".into(),
            'п' => "p".into(),
            'р' => "r".into(),
            // The 2026 alphabet writes the two letters side by side: Исҳоқ is `Ishoq`.
            'с' if next == Some('ҳ') && new => "s".into(),
            'с' if next == Some('ҳ') => format!("s{tutuq}"),
            'с' => "s".into(),
            'т' => "t".into(),
            'у' => "u".into(),
            'ф' => "f".into(),
            'х' => "x".into(),
            // alfavit.uz: in the 2026 alphabet ц is always `s` (sirk, milisiya).
            'ц' if new => "s".into(),
            'ц' => {
                if after_vowel {
                    "ts".into()
                } else {
                    "s".into()
                }
            }
            'ч' if new => "ç".into(),
            'ч' => "ch".into(),
            'ш' | 'щ' if new => "ş".into(),
            'ш' | 'щ' => "sh".into(),
            'ъ' if matches!(next, Some('е' | 'ё' | 'ю' | 'я')) => String::new(),
            'ъ' => tutuq.to_string(),
            'ы' => "i".into(),
            'ь' if next == Some('о') => "y".into(),
            'ь' => String::new(),
            'э' => "e".into(),
            'ю' => "yu".into(),
            'я' => "ya".into(),
            'ў' if new => "ö".into(),
            'ў' => format!("o{turned}"),
            'қ' => "q".into(),
            'ғ' if new => "ğ".into(),
            'ғ' => format!("g{turned}"),
            'ҳ' => "h".into(),
            other => other.to_string(),
        };
        push_cased(out, &latin, upper, word_is_upper);
    }
}

/// Puts right a word a model wrote half in one alphabet and half in the other, as `keча`: it becomes
/// Latin. Words in one alphabet stay as they are, so a Russian name or quote does too.
pub fn mend_mixed_words(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for (run, is_word) in split_words(text) {
        if is_word && crate::has_latin_letter(run) && run.chars().any(is_cyrillic) {
            out.push_str(&cyrillic_to_latin(&run.replace('і', "i"), ApostropheStyle::Official));
        } else {
            out.push_str(run);
        }
    }
    out
}

/// The same for a Cyrillic text, as `Аziz`. A Latin name with a Cyrillic ending, `Telegramга`, is as it should be.
pub fn mend_mixed_cyrillic(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for (run, is_word) in split_words(text) {
        if is_word && run.starts_with(is_cyrillic) && crate::has_latin_letter(run) {
            let mut rest = run;
            while let Some(first) = rest.chars().next() {
                let of_one = |ch: char| is_cyrillic(ch) == is_cyrillic(first);
                let (part, after) = rest.split_at(rest.find(|ch| !of_one(ch)).unwrap_or(rest.len()));
                out.push_str(&latin_to_cyrillic(part));
                rest = after;
            }
        } else {
            out.push_str(run);
        }
    }
    out
}

/// Uzbek a model wrote in Latin, in Cyrillic. Words that are plainly not Uzbek stay as they are: `Mac` would
/// come out as `Мас`.
pub fn answer_to_cyrillic(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for (run, is_word) in split_words(text) {
        if is_word && is_foreign(run) {
            out.push_str(run);
        } else {
            out.push_str(&latin_to_cyrillic(run));
        }
    }
    out
}

/// A `w` or a `c` without its `h`, `iOS` and `PDF`.
fn is_foreign(word: &str) -> bool {
    let letters: Vec<char> = word.chars().collect();
    let next = |at: usize| letters.get(at + 1).copied().unwrap_or(' ');
    let inside_capital = letters.windows(2).any(|pair| pair[0].is_lowercase() && pair[1].is_uppercase());
    let no_uzbek_letter =
        |(at, letter): (usize, &char)| matches!(letter, 'w' | 'W') || (matches!(letter, 'c' | 'C') && !matches!(next(at), 'h' | 'H'));
    word.is_ascii() && (inside_capital || (letters.len() > 1 && is_all_upper(&letters)) || letters.iter().enumerate().any(no_uzbek_letter))
}

/// Converts Latin Uzbek to Cyrillic by the official rules. Cyrillic text is untouched.
pub fn latin_to_cyrillic(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for (run, is_word) in split_words(text) {
        if is_word && crate::has_latin_letter(run) && !run.chars().any(is_cyrillic) {
            word_to_cyrillic(&run.replace('ș', "ş").replace('Ș', "Ş"), &mut out);
        } else {
            out.push_str(run);
        }
    }
    out
}

fn word_to_cyrillic(word: &str, out: &mut String) {
    let lower = word.to_lowercase();
    if let Some((_, cyrillic)) = LATIN_TO_CYRILLIC_EXCEPTIONS.iter().find(|(latin, _)| *latin == lower) {
        let source: Vec<char> = word.chars().collect();
        if is_all_upper(&source) {
            out.push_str(&cyrillic.to_uppercase());
        } else if source[0].is_uppercase() {
            let mut chars = cyrillic.chars();
            if let Some(first) = chars.next() {
                out.extend(first.to_uppercase());
            }
            out.push_str(chars.as_str());
        } else {
            out.push_str(cyrillic);
        }
        return;
    }

    let chars: Vec<char> = word.chars().collect();
    let lowered: Vec<char> = chars.iter().map(|c| c.to_lowercase().next().unwrap_or(*c)).collect();
    let mut index = 0;
    while index < chars.len() {
        let c = lowered[index];
        let next = lowered.get(index + 1).copied();
        let after_next = lowered.get(index + 2).copied();
        let upper = chars[index].is_uppercase();
        let prev = index.checked_sub(1).map(|i| lowered[i]);
        let at_start = prev.is_none_or(|p| !p.is_alphabetic());
        let after_vowel = prev.is_some_and(|p| LATIN_VOWELS.contains(p));

        let (cyrillic, consumed): (&str, usize) = match (c, next) {
            ('ş', _) => ("ш", 1),
            ('ç', _) => ("ч", 1),
            ('ö', _) => ("ў", 1),
            ('ğ', _) => ("ғ", 1),
            ('s', Some(n)) if is_apostrophe_like(n) && after_next == Some('h') => ("сҳ", 3),
            ('s', Some('h')) => ("ш", 2),
            ('c', Some('h')) => ("ч", 2),
            ('y', Some('o')) if !after_next.is_some_and(is_apostrophe_like) => ("ё", 2),
            ('y', Some('u')) => ("ю", 2),
            ('y', Some('a')) => ("я", 2),
            ('y', Some('e')) => ("е", 2),
            ('o', Some(n)) if is_apostrophe_like(n) => ("ў", 2),
            ('g', Some(n)) if is_apostrophe_like(n) => ("ғ", 2),
            ('t', Some('s')) if at_start || after_vowel && ts_is_one_sound(&lowered[index + 2..]) => ("ц", 2),
            ('e', _) => (if at_start || after_vowel { "э" } else { "е" }, 1),
            ('a', _) => ("а", 1),
            ('b', _) => ("б", 1),
            ('c', _) => ("с", 1),
            ('d', _) => ("д", 1),
            ('f', _) => ("ф", 1),
            ('g', _) => ("г", 1),
            ('h', _) => ("ҳ", 1),
            ('i', _) => ("и", 1),
            ('j', _) => ("ж", 1),
            ('k', _) => ("к", 1),
            ('l', _) => ("л", 1),
            ('m', _) => ("м", 1),
            ('n', _) => ("н", 1),
            ('o', _) => ("о", 1),
            ('p', _) => ("п", 1),
            ('q', _) => ("қ", 1),
            ('r', _) => ("р", 1),
            ('s', _) => ("с", 1),
            ('t', _) => ("т", 1),
            ('u', _) => ("у", 1),
            ('v', _) => ("в", 1),
            ('w', _) => ("в", 1),
            ('x', _) => ("х", 1),
            ('y', _) => ("й", 1),
            ('z', _) => ("з", 1),
            (other, _) if is_apostrophe_like(other) => {
                let inside = prev.is_some_and(char::is_alphabetic) && next.is_some_and(char::is_alphabetic);
                (if inside { "ъ" } else { "" }, 1)
            }
            (other, _) => {
                out.push(other);
                index += 1;
                continue;
            }
        };
        if upper {
            out.extend(cyrillic.chars().flat_map(char::to_uppercase));
        } else {
            out.push_str(cyrillic);
        }
        index += consumed;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOTH_WAYS: &[(&str, &str)] = &[
        ("Тошкент", "Toshkent"),
        ("Ўзбекистон", "Oʻzbekiston"),
        ("ғоя", "gʻoya"),
        ("қишлоқ", "qishloq"),
        ("ҳаёт", "hayot"),
        ("маълумот", "maʼlumot"),
        ("таълим", "taʼlim"),
        ("санъат", "sanʼat"),
        ("эълон", "eʼlon"),
        ("Исҳоқ", "Isʼhoq"),
        ("ер", "yer"),
        ("кеча", "kecha"),
        ("экран", "ekran"),
        ("шаҳар", "shahar"),
        ("чой", "choy"),
        ("ёш", "yosh"),
        ("юрак", "yurak"),
        ("яхши", "yaxshi"),
        ("дунё", "dunyo"),
        ("аёл", "ayol"),
        ("қаер", "qayer"),
        ("цирк", "sirk"),
        ("цемент", "sement"),
        ("милиция", "militsiya"),
        ("лицей", "litsey"),
        ("президент", "prezident"),
        ("кўча", "koʻcha"),
        ("тоғ", "togʻ"),
        ("боғ", "bogʻ"),
        ("ўқитувчи", "oʻqituvchi"),
        ("Фарғона", "Fargʻona"),
        ("Самарқанд", "Samarqand"),
        ("Бухоро", "Buxoro"),
        ("Хоразм", "Xorazm"),
        ("Наманган", "Namangan"),
        ("Андижон", "Andijon"),
        ("Қорақалпоғистон", "Qoraqalpogʻiston"),
        ("ТОШКЕНТ", "TOSHKENT"),
        ("ШАҲАР", "SHAHAR"),
        ("Шаҳар", "Shahar"),
        ("ЎЗБЕК", "OʻZBEK"),
        ("Чорсу", "Chorsu"),
        ("сентябрь", "sentyabr"),
        ("компьютер", "kompyuter"),
        ("объект", "obyekt"),
        ("концерт", "konsert"),
    ];

    #[test]
    fn cyrillic_converts_to_latin() {
        for (cyrillic, latin) in BOTH_WAYS {
            assert_eq!(&cyrillic_to_latin(cyrillic, ApostropheStyle::Official), latin);
        }
    }

    #[test]
    fn latin_converts_to_cyrillic() {
        for (cyrillic, latin) in BOTH_WAYS {
            assert_eq!(&latin_to_cyrillic(latin), cyrillic, "latin: {latin}");
        }
    }

    #[test]
    fn ts_is_one_letter_only_in_loanwords() {
        for (latin, cyrillic) in [
            ("ketsa", "кетса"),
            ("ketsin", "кетсин"),
            ("kutsak", "кутсак"),
            ("eshitsa", "эшитса"),
            ("eşitsa", "эшитса"),
            ("internetsiz", "интернетсиз"),
            ("sifatsizlik", "сифатсизлик"),
            ("hayotsevar", "ҳаётсевар"),
            ("adabiyotshunos", "адабиётшунос"),
            ("adabiyotşunos", "адабиётшунос"),
            ("KETSA", "КЕТСА"),
        ] {
            assert_eq!(latin_to_cyrillic(latin), cyrillic, "latin: {latin}");
        }
        for (latin, cyrillic) in [
            ("konstitutsiya", "конституция"),
            ("politsiyachi", "полициячи"),
            ("statsionar", "стационар"),
            ("ofitser", "офицер"),
            ("meditsina", "медицина"),
            ("klassitsizm", "классицизм"),
            ("genotsid", "геноцид"),
            ("mototsikl", "мотоцикл"),
            ("abzats", "абзац"),
            ("Donetsk", "Донецк"),
            ("pitsa", "пицца"),
        ] {
            assert_eq!(latin_to_cyrillic(latin), cyrillic, "latin: {latin}");
        }
    }

    #[test]
    fn plain_apostrophes_are_accepted_on_input() {
        assert_eq!(latin_to_cyrillic("O'zbekiston"), "Ўзбекистон");
        assert_eq!(latin_to_cyrillic("g‘oya"), "ғоя");
        assert_eq!(latin_to_cyrillic("ma'lumot"), "маълумот");
    }

    #[test]
    fn ascii_style_applies_to_latin_output() {
        assert_eq!(cyrillic_to_latin("Ўзбекистон", ApostropheStyle::Ascii), "O'zbekiston");
        assert_eq!(cyrillic_to_latin("маълумот", ApostropheStyle::Ascii), "ma'lumot");
    }

    #[test]
    fn e_depends_on_position() {
        assert_eq!(cyrillic_to_latin("елка эшик шоира", ApostropheStyle::Official), "yelka eshik shoira");
        assert_eq!(latin_to_cyrillic("yelka eshik"), "елка эшик");
        assert_eq!(latin_to_cyrillic("aeroport"), "аэропорт");
    }

    #[test]
    fn sentences_keep_punctuation_and_spacing() {
        assert_eq!(cyrillic_to_latin("Салом, дунё! Бугун 3 та иш бор.", ApostropheStyle::Official), "Salom, dunyo! Bugun 3 ta ish bor.");
        assert_eq!(latin_to_cyrillic("Salom, dunyo! 3 ta ish."), "Салом, дунё! 3 та иш.");
    }

    #[test]
    fn other_scripts_are_untouched() {
        assert_eq!(cyrillic_to_latin("meeting deploy", ApostropheStyle::Official), "meeting deploy");
        assert_eq!(latin_to_cyrillic("Привет"), "Привет");
    }

    #[test]
    fn an_answer_turned_into_cyrillic_keeps_the_names_that_are_not_uzbek() {
        assert_eq!(
            answer_to_cyrillic("Ilovaning iOS qismiga Mac kerak, PDF chiqdi, narx: sakkiz."),
            "Илованинг iOS қисмига Mac керак, PDF чиқди, нарх: саккиз."
        );
        assert_eq!(answer_to_cyrillic("Aziz «Хорошо» dedi, Word emas"), "Азиз «Хорошо» деди, Word эмас");
        assert_eq!(mend_mixed_words("yettі million"), "yetti million");
        assert_eq!(mend_mixed_cyrillic("Аziz Telegramга ёзди"), "Азиз Telegramга ёзди");
    }

    #[test]
    fn exceptions_keep_the_source_case() {
        assert_eq!(latin_to_cyrillic("Sirk"), "Цирк");
        assert_eq!(latin_to_cyrillic("SIRK"), "ЦИРК");
    }
}
