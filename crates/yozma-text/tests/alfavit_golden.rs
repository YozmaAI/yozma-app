//! Examples published by alfavit.uz (the reform page, the alphabet table and the "tricky cases"
//! guide) as the reference for the 2026 alphabet. Only the public examples are used; no code.

use yozma_text::{ApostropheStyle, cyrillic_to_latin, legacy_to_new_latin, new_to_legacy_latin};

const NEW: ApostropheStyle = ApostropheStyle::New;

#[test]
fn cyrillic_examples() {
    let cases = [
        ("Салом дунё", "Salom dunyo"),
        ("Ўзбекча матн", "Özbekça matn"),
        ("шаҳар, чой", "şahar, çoy"),
        ("Тошкент", "Toşkent"),
        ("маъно", "maʼno"),
        ("санъат", "sanʼat"),
        ("ЁШЛАР", "YOŞLAR"),
        ("ер", "yer"),
        ("телефон", "telefon"),
        ("ҳеч", "heç"),
        ("Европа", "Yevropa"),
        ("поезд", "poyezd"),
        ("цирк", "sirk"),
        ("милиция", "milisiya"),
        ("Исҳоқ", "Ishoq"),
        ("ming", "ming"),
    ];
    for (cyrillic, expected) in cases {
        assert_eq!(cyrillic_to_latin(cyrillic, NEW), expected, "input: {cyrillic}");
    }
}

#[test]
fn old_latin_examples() {
    let cases = [
        ("oʻzbek", "özbek"),
        ("gʻalaba", "ğalaba"),
        ("shahar", "şahar"),
        ("choy", "çoy"),
        ("o'zbek", "özbek"),
        ("o’zbek", "özbek"),
        ("o‘zbek", "özbek"),
        ("o`zbek", "özbek"),
        ("g'oya", "ğoya"),
        ("ma'no", "maʼno"),
        ("ming", "ming"),
        ("tong", "tong"),
        ("dengiz", "dengiz"),
        ("SHAHAR", "ŞAHAR"),
        ("Shahar", "Şahar"),
        ("O‘ZBEKISTON", "ÖZBEKISTON"),
        ("CHOY", "ÇOY"),
        ("Ishoq", "Ishoq"),
        ("Is'hoq", "Ishoq"),
        ("Mushafni", "Mushafni"),
        ("www.shahar.uz", "www.shahar.uz"),
        ("@shahar_news", "@shahar_news"),
        ("Washington", "Washington"),
        ("Facebook’da", "Facebookʼda"),
        ("koʻl", "köl"),
        ("bogʻ", "boğ"),
        ("ishlash", "işlaş"),
        ("kecha", "keça"),
        ("Oʻzbekiston, Toshkent, choʻl, togʻ", "Özbekiston, Toşkent, çöl, toğ"),
    ];
    for (old, expected) in cases {
        assert_eq!(legacy_to_new_latin(old), expected, "input: {old}");
    }
}

#[test]
fn the_new_alphabet_round_trips_through_the_1995_spelling() {
    for word in ["şahar", "çoy", "ğalaba", "köl", "Toşkent", "ÖZBEKISTON", "Özbek", "keça"] {
        let old = new_to_legacy_latin(word, ApostropheStyle::Official);
        assert_eq!(legacy_to_new_latin(&old), word, "word: {word}");
    }
}
