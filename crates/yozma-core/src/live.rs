//! Words written where the cursor is while they are still being said.
//!
//! What is heard changes as more is heard, so what was written has to follow: the last characters are
//! taken back and written again. Two rules keep that from doing harm. Words are written once two
//! hearings in a row agree on them, or once nothing new has come for a moment, so little ever has to be
//! taken back. And nothing is taken back once the person has pressed a key or clicked: the characters
//! before the cursor may be theirs by then.

use crate::ports::Touches;
use std::time::{Duration, Instant};

/// With nothing new for this long, the last word is taken to be whole.
const SETTLED_AFTER: Duration = Duration::from_millis(400);
/// A click may be on the bar's own button, which is told of a moment later.
const CLICK_PATIENCE: Duration = Duration::from_millis(200);

/// So many characters off the end of what was written, then these after it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    pub remove: usize,
    pub add: String,
}

impl Edit {
    pub fn between(written: &str, wanted: &str) -> Self {
        let mut same = written.chars().zip(wanted.chars()).take_while(|(left, right)| left == right).count();
        // A letter and the mark on it go together: Backspace takes both.
        let is_mark_at = |text: &str, at: usize| text.chars().nth(at).is_some_and(|ch| !is_plain(ch));
        while same > 0 && (is_mark_at(written, same) || is_mark_at(wanted, same)) {
            same -= 1;
        }
        Self { remove: written.chars().count() - same, add: wanted.chars().skip(same).collect() }
    }

    pub fn is_nothing(&self) -> bool {
        self.remove == 0 && self.add.is_empty()
    }
}

/// One Backspace takes back exactly this character, in every app. Not so with emoji and with marks that
/// belong to the letter before them.
fn is_plain(ch: char) -> bool {
    !matches!(u32::from(ch), 0x300..=0x36F | 0x200B..=0x200F | 0x20D0..=0x20FF | 0x2600..=0x27BF | 0xFE00..=0xFE0F | 0x1_0000..)
}

/// What may be written before the end: no line break, which would send a message in many a chat, and
/// nothing past a character that could not be taken back.
fn writable(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    line.chars().take_while(|ch| is_plain(*ch)).collect::<String>().trim_end().to_string()
}

/// The whole words both hearings begin with.
fn agreed<'a>(before: &str, now: &'a str) -> &'a str {
    let same: usize = before.chars().zip(now.chars()).take_while(|(left, right)| left == right).map(|(ch, _)| ch.len_utf8()).sum();
    let ends_word = |text: &str| text[same..].chars().next().is_none_or(char::is_whitespace);
    let whole = if ends_word(before) && ends_word(now) { same } else { now[..same].rfind(char::is_whitespace).unwrap_or(0) };
    now[..whole].trim_end()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    /// Not looked at yet: that is left until there is something to write.
    Unknown,
    Good,
    /// Not a place to write in before the end, or no longer the one it was.
    Bad,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Touched {
    No,
    /// Perhaps on the bar. Nothing is written until that is known.
    Perhaps,
    Yes,
}

/// The writing of one dictation.
#[derive(Debug)]
pub struct LiveWriting {
    place: Place,
    written: String,
    before: String,
    heard: String,
    heard_at: Instant,
    /// Something heard is not written yet.
    waiting: bool,
    not_before: Instant,
    touches: Touches,
}

impl LiveWriting {
    pub fn new(not_before: Instant) -> Self {
        Self {
            place: Place::Unknown,
            written: String::new(),
            before: String::new(),
            heard: String::new(),
            heard_at: not_before,
            waiting: false,
            not_before,
            touches: Touches::default(),
        }
    }

    /// Whether what is heard may still be written. If not, it belongs on the bar.
    pub fn is_open(&self) -> bool {
        self.place != Place::Bad
    }

    pub fn is_undecided(&self) -> bool {
        self.place == Place::Unknown
    }

    pub fn decide(&mut self, good: bool, touches: Touches) {
        self.place = if good { Place::Good } else { Place::Bad };
        self.touches = touches;
    }

    /// Nothing more is written or taken back. What there is stays, as part of the person's text.
    pub fn give_up(&mut self) {
        self.place = Place::Bad;
        self.waiting = false;
    }

    pub fn hear(&mut self, text: &str, now: Instant) {
        let text = writable(text);
        self.before = std::mem::replace(&mut self.heard, text);
        self.heard_at = now;
        self.waiting = true;
    }

    pub fn heard(&self) -> &str {
        &self.heard
    }

    pub fn has_written(&self) -> bool {
        !self.written.is_empty()
    }

    /// When to look again without anything new being heard.
    pub fn due(&self) -> Option<Instant> {
        (self.waiting && self.is_open()).then(|| self.not_before.max(self.heard_at + SETTLED_AFTER))
    }

    pub fn is_ready(&self, now: Instant) -> bool {
        self.waiting && self.is_open() && now >= self.not_before
    }

    /// What to write now, if anything.
    pub fn next(&mut self, now: Instant) -> Option<Edit> {
        if !self.is_ready(now) {
            return None;
        }
        let is_settled = now >= self.heard_at + SETTLED_AFTER;
        let wanted = if is_settled { &self.heard } else { agreed(&self.before, &self.heard) };
        self.waiting = !is_settled;
        // Until it is settled, words only one hearing has are neither written nor taken back.
        if !is_settled && self.written.starts_with(wanted) {
            return None;
        }
        Some(Edit::between(&self.written, wanted)).filter(|edit| !edit.is_nothing())
    }

    pub fn wrote(&mut self, edit: &Edit) {
        let kept = self.written.chars().count().saturating_sub(edit.remove);
        self.written = self.written.chars().take(kept).chain(edit.add.chars()).collect();
    }

    /// The next write waits until then. A slow app must not fall further behind with each one.
    pub fn rest_until(&mut self, at: Instant) {
        self.not_before = at;
    }

    pub fn touched(&mut self, now: Touches, at: Instant) -> Touched {
        if now.keys != self.touches.keys {
            Touched::Yes
        } else if now.clicks != self.touches.clicks {
            self.not_before = at + CLICK_PATIENCE;
            Touched::Perhaps
        } else {
            Touched::No
        }
    }

    /// The last click was on the bar.
    pub fn forgive_click(&mut self, now: Touches) {
        if now.clicks == self.touches.clicks + 1 {
            self.touches.clicks = now.clicks;
        }
    }

    /// To end up with this text instead of what is written.
    pub fn finish(&self, text: &str) -> Edit {
        Edit::between(&self.written, text)
    }

    /// To take all of it back, if that can be done to the character.
    pub fn take_back(&self) -> Option<Edit> {
        self.written.chars().all(is_plain).then(|| Edit { remove: self.written.chars().count(), add: String::new() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(start: Instant, ms: u64) -> Instant {
        start + Duration::from_millis(ms)
    }

    /// Feeds hearings 150 ms apart, as they come, and returns what stands in the field after each.
    fn written_after(hearings: &[&str]) -> Vec<String> {
        let start = Instant::now();
        let mut live = LiveWriting::new(start);
        live.decide(true, Touches::default());
        hearings
            .iter()
            .enumerate()
            .map(|(index, text)| {
                let now = at(start, index as u64 * 150);
                live.hear(text, now);
                if let Some(edit) = live.next(now) {
                    live.wrote(&edit);
                }
                live.written.clone()
            })
            .collect()
    }

    #[test]
    fn a_word_is_written_once_two_hearings_agree_on_it() {
        let field = written_after(&["bu", "bugun", "bugun havo", "bugun hayo juda", "bugun havo juda", "bugun havo juda yaxşi"]);
        assert_eq!(field, ["", "", "bugun", "bugun", "bugun", "bugun havo juda"]);
    }

    #[test]
    fn a_pause_settles_the_last_word() {
        let start = Instant::now();
        let mut live = LiveWriting::new(start);
        live.decide(true, Touches::default());
        live.hear("salom dunyo", start);
        assert_eq!(live.next(start), None);
        assert_eq!(live.due(), Some(at(start, 400)));
        let edit = live.next(at(start, 400)).unwrap();
        assert_eq!(edit, Edit { remove: 0, add: "salom dunyo".into() });
        live.wrote(&edit);
        assert_eq!(live.due(), None, "nothing more to wait for");
    }

    #[test]
    fn a_word_heard_differently_is_put_right_and_the_rest_left_alone() {
        assert_eq!(Edit::between("bugun hayo", "bugun havo juda"), Edit { remove: 2, add: "vo juda".into() });
        assert_eq!(Edit::between("bugun", "bugun havo"), Edit { remove: 0, add: " havo".into() });
        assert_eq!(Edit::between("bugun havo", "bugun"), Edit { remove: 5, add: String::new() });
        assert!(Edit::between("bir xil", "bir xil").is_nothing());
    }

    #[test]
    fn a_word_two_hearings_put_right_is_rewritten() {
        let field = written_after(&["yangi uy", "yangi uy oldim", "yangi oy boşlandi", "yangi oy boşlandi dedi"]);
        assert_eq!(field, ["", "yangi uy", "yangi uy", "yangi oy boşlandi"]);
    }

    #[test]
    fn no_line_break_and_nothing_backspace_cannot_count_is_written_early() {
        assert_eq!(writable("birinçi\n\nikkinçi "), "birinçi ikkinçi");
        assert_eq!(writable("rahmat 👍 katta"), "rahmat");
        assert_eq!(writable("Ҳужжат öğşç oʻ"), "Ҳужжат öğşç oʻ");
    }

    #[test]
    fn a_letter_is_never_parted_from_its_mark() {
        assert_eq!(Edit::between("o\u{301}", "o\u{300}"), Edit { remove: 2, add: "o\u{300}".into() });
    }

    #[test]
    fn a_key_ends_it_and_a_click_only_if_it_was_not_on_the_bar() {
        let start = Instant::now();
        let mut live = LiveWriting::new(start);
        live.decide(true, Touches { keys: 7, clicks: 2 });
        assert_eq!(live.touched(Touches { keys: 7, clicks: 2 }, start), Touched::No);
        assert_eq!(live.touched(Touches { keys: 8, clicks: 2 }, start), Touched::Yes);
        let clicked = Touches { keys: 7, clicks: 3 };
        assert_eq!(live.touched(clicked, start), Touched::Perhaps);
        live.forgive_click(clicked);
        assert_eq!(live.touched(clicked, start), Touched::No);
        let twice = Touches { keys: 7, clicks: 5 };
        live.forgive_click(twice);
        assert_eq!(live.touched(twice, start), Touched::Perhaps, "one of the two was somewhere else");
    }

    #[test]
    fn what_cannot_be_counted_is_not_taken_back() {
        let mut live = LiveWriting::new(Instant::now());
        live.wrote(&Edit { remove: 0, add: "rahmat ".into() });
        assert_eq!(live.take_back(), Some(Edit { remove: 7, add: String::new() }));
        live.wrote(&Edit { remove: 0, add: "👍🏽".into() });
        assert_eq!(live.take_back(), None);
    }
}
