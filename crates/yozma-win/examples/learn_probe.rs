//! Prototype: does Yozma see a word corrected in the field, and what would it learn?
//!
//!     learn_probe "the inserted text"
//!
//! Put the cursor in a field that already holds the text (Notepad, Telegram, a browser). After
//! 5 seconds the field is read once, as it would be right after a dictation. Fix a word in that
//! text within the next 15 seconds; the field is read again and the words that would be learned
//! are printed. Nothing is saved. A password box is never read.

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    use std::time::Duration;
    use yozma_win::target::read_focused_field;

    let inserted = std::env::args().nth(1).unwrap_or_else(|| "Ertaga klarion bilan uchrashamiz".to_string());
    println!("Matn: {inserted}");
    println!("5 soniyada maydon o'qiladi. Kursorni o'sha matn turgan maydonga qo'ying.");
    std::thread::sleep(Duration::from_secs(5));
    let Some(before) = read_focused_field() else {
        println!("Maydonni o'qib bo'lmadi (parol maydoni yoki dastur ruxsat bermaydi).");
        return;
    };
    if !before.text.contains(inserted.trim()) {
        println!("Bu maydonda shu matn topilmadi ({} belgi o'qildi).", before.text.chars().count());
        return;
    }
    println!("O'qildi. Endi 15 soniya ichida matndagi bitta so'zni tuzating.");
    std::thread::sleep(Duration::from_secs(15));
    let Some(after) = read_focused_field() else {
        println!("Ikkinchi marta o'qib bo'lmadi.");
        return;
    };
    if after.identity != before.identity {
        println!("Fokus boshqa maydonga o'tgan: hech narsa o'rganilmaydi.");
        return;
    }
    let learned = yozma_text::corrections(&inserted, &before.text, &after.text);
    if learned.is_empty() {
        println!("O'rganiladigan tuzatish topilmadi.");
    }
    for (heard, written) in learned {
        println!("O'rganiladi: {heard} -> {written}");
    }
}
