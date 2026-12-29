//! What the bar draws for each view, as plain data. All sizes are device-independent pixels,
//! which keeps this testable without a window or a graphics device.

use std::borrow::Cow;
use yozma_core::ports::{BarAction, BarView, Notice};
use yozma_core::settings::{BAR_X_MAX, BAR_X_MIDDLE, BarPosition};
use yozma_core::strings::{Label, notice_text};
use yozma_core::{ErrorCode, Locale, Recovery};

/// The transparent canvas everything is drawn on. Only what is drawn is opaque, and transparent
/// pixels of a layered window do not receive clicks.
pub const CANVAS_WIDTH: f32 = 560.0;
pub const CANVAS_HEIGHT: f32 = 170.0;
/// Between the canvas's edge and what is drawn on it.
pub const EDGE_GAP: f32 = 6.0;

/// Low, just above the taskbar. If that covers a chat's input box, the bar can be carried aside.
pub const BOTTOM_MARGIN: f32 = 6.0;
pub const TOP_MARGIN: f32 = 8.0;
/// A hand is never perfectly still: moving less than this during a press is still a click.
pub const DRAG_START: f32 = 4.0;

/// Where the canvas goes on a monitor's work area, in physical pixels.
pub fn canvas_top(work_top: i32, work_bottom: i32, canvas_height: i32, scale: f32, position: BarPosition) -> i32 {
    match position {
        BarPosition::Bottom => work_bottom - canvas_height - (BOTTOM_MARGIN * scale) as i32,
        BarPosition::Top => work_top + (TOP_MARGIN * scale) as i32,
    }
}

/// Where the bar lives: along the bottom of the screen, or on either side of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dock {
    Bottom,
    Left,
    Right,
}

/// A monitor's work area, in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Area {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// Earlier versions let the bar sit anywhere along the bottom. Those places go to the nearest side.
pub fn dock_of(bar_x: u16) -> Dock {
    if bar_x < BAR_X_MAX / 4 {
        Dock::Left
    } else if bar_x > BAR_X_MAX - BAR_X_MAX / 4 {
        Dock::Right
    } else {
        Dock::Bottom
    }
}

pub fn bar_x_of(dock: Dock) -> u16 {
    match dock {
        Dock::Bottom => BAR_X_MIDDLE,
        Dock::Left => 0,
        Dock::Right => BAR_X_MAX,
    }
}

/// Where a bar let go at this spot lands: whichever of its three places is nearest.
pub fn dock_for(pointer: (i32, i32), area: Area, at_top: bool) -> Dock {
    let middle_x = (area.left + area.right) / 2;
    let middle_y = (area.top + area.bottom) / 2;
    let edge_y = if at_top { area.top } else { area.bottom };
    let away = |x: i32, y: i32| (i64::from(pointer.0 - x)).pow(2) + (i64::from(pointer.1 - y)).pow(2);
    [(Dock::Bottom, away(middle_x, edge_y)), (Dock::Left, away(area.left, middle_y)), (Dock::Right, away(area.right, middle_y))]
        .into_iter()
        .min_by_key(|(_, distance)| *distance)
        .map_or(Dock::Bottom, |(dock, _)| dock)
}

/// Where the canvas goes for a place, in physical pixels. On a side it stands halfway up the screen.
pub fn canvas_origin(dock: Dock, area: Area, canvas: (i32, i32), scale: f32, position: BarPosition) -> (i32, i32) {
    let middle_y = (area.top + area.bottom - canvas.1) / 2;
    match dock {
        Dock::Bottom => ((area.left + area.right - canvas.0) / 2, canvas_top(area.top, area.bottom, canvas.1, scale, position)),
        Dock::Left => (area.left, middle_y),
        Dock::Right => (area.right - canvas.0, middle_y),
    }
}

/// Where something of this width starts on the canvas. On a side it grows away from the edge.
pub fn capsule_x(dock: Dock, width: f32) -> f32 {
    match dock {
        Dock::Bottom => (CANVAS_WIDTH - width) / 2.0,
        Dock::Left => EDGE_GAP,
        Dock::Right => CANVAS_WIDTH - width - EDGE_GAP,
    }
}

/// The bar with nothing to say, which lies along the edge it is on: the mic under the pointer, and a
/// clock for as long as a meeting is written down, so that nobody forgets that it is.
pub fn idle_size(dock: Dock, recorded: Option<u64>, hovered: bool) -> (f32, f32) {
    match (recorded, dock) {
        (Some(seconds), _) => (if seconds < 3_600 { RECORDING_WIDTH } else { RECORDING_LONG_WIDTH }, PILL_HEIGHT),
        (None, _) if hovered => (MIC_WIDTH, PILL_HEIGHT),
        (None, Dock::Bottom) => (IDLE_WIDTH, IDLE_HEIGHT),
        (None, Dock::Left | Dock::Right) => (IDLE_HEIGHT, IDLE_WIDTH),
    }
}

/// How long a meeting has been going on: 0:07, 12:34, 1:02:03.
pub fn clock(seconds: u64) -> String {
    let (hours, minutes, seconds) = (seconds / 3_600, seconds / 60 % 60, seconds % 60);
    if hours == 0 { format!("{minutes}:{seconds:02}") } else { format!("{hours}:{minutes:02}:{seconds:02}") }
}

/// Where something drawn around `center` starts on the canvas, pushed inward if it would not fit.
pub fn capsule_left(center: f32, width: f32) -> f32 {
    (center - width / 2.0).clamp(EDGE_GAP, (CANVAS_WIDTH - width - EDGE_GAP).max(EDGE_GAP))
}

pub const IDLE_WIDTH: f32 = 40.0;
pub const IDLE_HEIGHT: f32 = 7.0;
/// The small round-ended pill: listening, thinking, or the mic under the pointer.
pub const PILL_HEIGHT: f32 = 22.0;
pub const LISTENING_WIDTH: f32 = 50.0;
pub const HANDS_FREE_WIDTH: f32 = 79.0;
pub const PROCESSING_WIDTH: f32 = 44.0;
pub const MIC_WIDTH: f32 = 37.0;
/// The clock of a meeting: a dot, and the time beside it. The longer one is from the first full hour.
pub const RECORDING_WIDTH: f32 = 62.0;
pub const RECORDING_LONG_WIDTH: f32 = 76.0;
pub const RECORDING_DOT: Rect = Rect { left: 10.0, top: 8.0, right: 16.0, bottom: 14.0 };
pub const RECORDING_TEXT_X: f32 = 23.0;
/// The line over the mic pill when the pointer is on it.
pub const HINT_HEIGHT: f32 = 30.0;
pub const HINT_GAP: f32 = 6.0;

/// The two round buttons of a hands-free dictation, relative to the pill.
pub const CANCEL_BUTTON: Rect = Rect { left: 3.0, top: 2.0, right: 21.0, bottom: 20.0 };
pub const FINISH_BUTTON: Rect = Rect { left: HANDS_FREE_WIDTH - 19.0, top: 3.0, right: HANDS_FREE_WIDTH - 3.0, bottom: 19.0 };

pub const PADDING: f32 = 14.0;
pub const GAP: f32 = 8.0;
pub const BUTTON_PADDING: f32 = 11.0;
pub const BUTTON_HEIGHT: f32 = 26.0;
pub const CLOSE_SIZE: f32 = 20.0;
/// Longer text wraps. The card must stay small: it covers someone's work.
pub const TEXT_MAX_WIDTH: f32 = 300.0;
pub const CARD_MIN_WIDTH: f32 = 220.0;
pub const CARD_RADIUS: f32 = 16.0;
const WARNING_WIDTH: f32 = 22.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Normal,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ButtonSpec {
    pub action: BarAction,
    pub label: &'static str,
    pub primary: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Content {
    Idle,
    /// Bars driven by the real microphone level.
    Level {
        hands_free: bool,
    },
    Dots,
    Message {
        text: Cow<'static, str>,
        tone: Tone,
        buttons: Vec<ButtonSpec>,
        closable: bool,
    },
}

impl Content {
    pub fn is_animated(&self) -> bool {
        matches!(self, Content::Level { .. } | Content::Dots)
    }

    /// Only a view with something to click may catch the mouse; anything else lets clicks
    /// fall through to the window underneath.
    pub fn is_interactive(&self) -> bool {
        match self {
            Content::Message { buttons, closable, .. } => !buttons.is_empty() || *closable,
            Content::Level { hands_free } => *hands_free,
            Content::Idle | Content::Dots => false,
        }
    }
}

/// How much of what is being heard fits over the listening pill: one line, small enough to leave
/// the work under it in view.
pub const LIVE_MAX_CHARS: usize = 56;

/// The end of what has been heard so far, which is what the person is saying now. Cut at a word
/// where it can be, with an ellipsis for what went before. Empty when nothing is heard yet.
pub fn live_tail(text: &str, max_chars: usize) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let count = text.chars().count();
    if count <= max_chars {
        return text;
    }
    let room = max_chars.saturating_sub(1);
    let tail: String = text.chars().skip(count - room).collect();
    // A word cut in half reads as a mistake; start at the next whole word if one is near.
    let tail = match tail.find(' ') {
        Some(space) if space < room / 3 => &tail[space + 1..],
        _ => tail.as_str(),
    };
    format!("…{tail}")
}

/// The listening pill.
pub fn listening_width(hands_free: bool) -> f32 {
    if hands_free { HANDS_FREE_WIDTH } else { LISTENING_WIDTH }
}

fn recovery_button(code: ErrorCode, can_retry: bool, locale: Locale) -> Option<ButtonSpec> {
    let action = match code.recovery() {
        Recovery::None => return None,
        Recovery::Retry if can_retry => BarAction::Retry,
        Recovery::Retry => return None,
        Recovery::Copy => BarAction::Copy,
        Recovery::OpenMicPrivacySettings | Recovery::OpenSoundSettings | Recovery::SignIn | Recovery::ShowPlans => BarAction::OpenSettings,
    };
    Some(ButtonSpec { action, label: code.message(locale).action, primary: true })
}

pub fn content_for(view: BarView, locale: Locale) -> Content {
    match view {
        BarView::Idle => Content::Idle,
        BarView::Listening { warning: Some(code), .. } => {
            Content::Message { text: code.message(locale).text.into(), tone: Tone::Error, buttons: Vec::new(), closable: false }
        }
        BarView::Listening { hands_free, warning: None } => Content::Level { hands_free },
        BarView::Processing => Content::Dots,
        BarView::Telling { to, text, asks } => {
            let keep = ButtonSpec { action: BarAction::CancelDictation, label: Label::Keep.text(locale), primary: false };
            let send = ButtonSpec { action: BarAction::Tell, label: Label::Send.text(locale), primary: true };
            Content::Message {
                text: format!("{}: {}", to.name(), text.as_str()).into(),
                tone: Tone::Normal,
                buttons: if asks { vec![keep, send] } else { vec![keep] },
                closable: false,
            }
        }
        BarView::Inserted { can_restore_original } => {
            let mut buttons = vec![ButtonSpec { action: BarAction::UndoInsert, label: Label::Undo.text(locale), primary: true }];
            if can_restore_original {
                buttons.push(ButtonSpec { action: BarAction::RestoreOriginal, label: Label::Original.text(locale), primary: false });
            }
            Content::Message { text: "".into(), tone: Tone::Normal, buttons, closable: false }
        }
        BarView::Cancelled => Content::Message {
            text: Label::Cancelled.text(locale).into(),
            tone: Tone::Normal,
            buttons: vec![ButtonSpec { action: BarAction::UndoCancel, label: Label::Restore.text(locale), primary: true }],
            closable: true,
        },
        BarView::TextReady { code } => Content::Message {
            text: code.message(locale).text.into(),
            tone: Tone::Normal,
            buttons: recovery_button(code, false, locale).into_iter().collect(),
            closable: true,
        },
        BarView::Failed { code, can_retry } => Content::Message {
            text: code.message(locale).text.into(),
            tone: Tone::Error,
            buttons: recovery_button(code, can_retry, locale).into_iter().collect(),
            closable: true,
        },
        // Whoever it is for is at something else: one press takes them there.
        BarView::Notice(notice @ Notice::Turned(..)) => Content::Message {
            text: notice_text(notice, locale),
            tone: Tone::Normal,
            buttons: vec![ButtonSpec { action: BarAction::OpenAssistant, label: Label::Open.text(locale), primary: true }],
            closable: true,
        },
        BarView::Notice(notice) => {
            Content::Message { text: notice_text(notice, locale), tone: Tone::Normal, buttons: Vec::new(), closable: false }
        }
    }
}

/// Mouse targets inside the capsule, left to right, given measured text widths.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Rect {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlacedButton {
    pub spec: ButtonSpec,
    pub rect: Rect,
    pub text_x: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MessageLayout {
    pub capsule_width: f32,
    pub capsule_height: f32,
    pub text_x: f32,
    pub text_y: f32,
    pub buttons: Vec<PlacedButton>,
    pub close: Option<Rect>,
}

/// Three shapes, as the reference has them: a slim pill that only says something, a slim pill of
/// buttons right after inserting, and a card when there is something to say and to do about it.
/// The sizes come from DirectWrite, with the text already wrapped to `TEXT_MAX_WIDTH`.
pub fn lay_out_message(content: &Content, text_size: (f32, f32), button_widths: &[f32]) -> Option<MessageLayout> {
    let Content::Message { text, tone, buttons, closable } = content else { return None };
    let (text_width, text_height) = text_size;
    let warning = if *tone == Tone::Error { WARNING_WIDTH } else { 0.0 };
    let full_buttons: Vec<f32> = button_widths.iter().map(|width| width + BUTTON_PADDING * 2.0).collect();
    let buttons_width = full_buttons.iter().sum::<f32>() + GAP * full_buttons.len().saturating_sub(1) as f32;

    if text.is_empty() {
        let width = buttons_width + PADDING;
        let height = BUTTON_HEIGHT + 8.0;
        let mut x = PADDING / 2.0;
        let placed = place_buttons(buttons, &full_buttons, &mut x, 4.0);
        return Some(MessageLayout {
            capsule_width: width,
            capsule_height: height,
            text_x: 0.0,
            text_y: 0.0,
            buttons: placed,
            close: None,
        });
    }
    if buttons.is_empty() && !*closable {
        let height = (text_height + 14.0).max(PILL_HEIGHT + 8.0);
        return Some(MessageLayout {
            capsule_width: text_width + warning + PADDING * 2.0,
            capsule_height: height,
            text_x: PADDING + warning,
            text_y: (height - text_height) / 2.0,
            buttons: Vec::new(),
            close: None,
        });
    }

    let close_room = if *closable { CLOSE_SIZE + GAP } else { 0.0 };
    let width = (warning + text_width + close_room + PADDING * 2.0).max(buttons_width + PADDING * 2.0).clamp(CARD_MIN_WIDTH, CANVAS_WIDTH);
    let row = text_height.max(if *closable { CLOSE_SIZE } else { 0.0 });
    let close = closable.then_some(Rect {
        left: width - PADDING - CLOSE_SIZE + 4.0,
        top: 10.0,
        right: width - PADDING + 4.0,
        bottom: 10.0 + CLOSE_SIZE,
    });
    let mut height = 12.0 + row + 12.0;
    let mut placed = Vec::new();
    if !buttons.is_empty() {
        let mut x = width - PADDING - buttons_width;
        placed = place_buttons(buttons, &full_buttons, &mut x, height);
        height += BUTTON_HEIGHT + 12.0;
    }
    Some(MessageLayout {
        capsule_width: width,
        capsule_height: height,
        text_x: PADDING + warning,
        text_y: 12.0 + (row - text_height) / 2.0,
        buttons: placed,
        close,
    })
}

fn place_buttons(buttons: &[ButtonSpec], widths: &[f32], x: &mut f32, top: f32) -> Vec<PlacedButton> {
    buttons
        .iter()
        .zip(widths)
        .map(|(spec, width)| {
            let placed = PlacedButton {
                spec: *spec,
                rect: Rect { left: *x, top, right: *x + width, bottom: top + BUTTON_HEIGHT },
                text_x: *x + BUTTON_PADDING,
            };
            *x += width + GAP;
            placed
        })
        .collect()
}

/// Holds the recent microphone levels the bars are drawn from, newest in the middle, so the
/// wave spreads outward from the centre like a voice.
#[derive(Debug, Clone)]
pub struct LevelBars {
    heights: [f32; Self::COUNT],
    target: f32,
}

impl Default for LevelBars {
    fn default() -> Self {
        Self { heights: [0.0; Self::COUNT], target: 0.0 }
    }
}

impl LevelBars {
    pub const COUNT: usize = 9;

    pub fn set_level(&mut self, level: f32) {
        self.target = level.clamp(0.0, 1.0);
    }

    /// One animation frame. The centre eases toward the level; the rest follow from it.
    pub fn advance(&mut self) {
        let middle = Self::COUNT / 2;
        for index in 0..middle {
            let outer = (self.heights[index] + (self.heights[index + 1] - self.heights[index]) * 0.5) * 0.97;
            self.heights[index] = outer;
            let mirror = Self::COUNT - 1 - index;
            self.heights[mirror] = outer;
        }
        self.heights[middle] += (self.target - self.heights[middle]) * 0.45;
    }

    pub fn heights(&self) -> &[f32; Self::COUNT] {
        &self.heights
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use yozma_core::ports::Notice;

    fn message(content: &Content) -> (&str, Tone, &[ButtonSpec], bool) {
        match content {
            Content::Message { text, tone, buttons, closable } => (&**text, *tone, buttons, *closable),
            other => panic!("expected a message, got {other:?}"),
        }
    }

    #[test]
    fn what_an_assistant_is_about_to_get_can_be_kept_from_it() {
        use yozma_core::Assistant;
        use yozma_core::ports::ShortText;
        let view = |asks| BarView::Telling { to: Assistant::Claude, text: ShortText::new("testlarni yurit"), asks };
        let shown = content_for(view(false), Locale::UzLatin);
        let (text, tone, buttons, closable) = message(&shown);
        assert_eq!((text, tone, closable), ("Claude Code: testlarni yurit", Tone::Normal, false));
        assert_eq!(buttons.iter().map(|button| button.action).collect::<Vec<_>>(), [BarAction::CancelDictation]);
        let asked = content_for(view(true), Locale::UzLatin);
        assert_eq!(message(&asked).2.iter().map(|button| button.action).collect::<Vec<_>>(), [BarAction::CancelDictation, BarAction::Tell]);
        let long = content_for(
            BarView::Telling { to: Assistant::Claude, text: ShortText::new(&"testlarni yurit ".repeat(20)), asks: true },
            Locale::UzLatin,
        );
        let laid = lay_out_message(&long, (TEXT_MAX_WIDTH, 90.0), &[80.0, 60.0]).unwrap();
        assert!(laid.capsule_height <= CANVAS_HEIGHT, "five lines still fit");
    }

    #[test]
    fn a_meeting_shows_its_clock_wherever_the_bar_is() {
        assert_eq!([0, 7, 754, 3_599, 3_723].map(clock), ["0:00", "0:07", "12:34", "59:59", "1:02:03"]);
        for dock in [Dock::Bottom, Dock::Left, Dock::Right] {
            assert_eq!(idle_size(dock, Some(5), false), (RECORDING_WIDTH, PILL_HEIGHT));
            assert_eq!(idle_size(dock, Some(5), true), idle_size(dock, Some(5), false), "the pointer changes nothing");
            assert_eq!(idle_size(dock, Some(3_600), false), (RECORDING_LONG_WIDTH, PILL_HEIGHT));
            assert_eq!(idle_size(dock, None, true), (MIC_WIDTH, PILL_HEIGHT));
        }
    }

    #[test]
    fn idle_listening_and_processing_never_catch_the_mouse() {
        for view in [BarView::Idle, BarView::Listening { hands_free: false, warning: None }, BarView::Processing] {
            assert!(!content_for(view, Locale::UzLatin).is_interactive(), "{view:?}");
        }
        assert!(!content_for(BarView::Notice(Notice::Busy), Locale::UzLatin).is_interactive());
    }

    #[test]
    fn an_assistant_that_is_done_or_waits_can_be_opened() {
        use yozma_core::{Assistant, Turn};
        for turn in [Turn::Finished, Turn::Asks, Turn::Failed] {
            let content = content_for(BarView::Notice(Notice::Turned(Assistant::Claude, turn)), Locale::UzLatin);
            let (text, _, buttons, closable) = message(&content);
            assert!(text.starts_with("Claude Code ") && closable, "{text}");
            assert_eq!(buttons.iter().map(|button| button.action).collect::<Vec<_>>(), [BarAction::OpenAssistant]);
        }
    }

    #[test]
    fn hands_free_has_its_two_buttons_to_click() {
        assert!(content_for(BarView::Listening { hands_free: true, warning: None }, Locale::UzLatin).is_interactive());
        const { assert!(CANCEL_BUTTON.right < FINISH_BUTTON.left, "they must not touch") };
        const { assert!(FINISH_BUTTON.right <= HANDS_FREE_WIDTH) };
        const { assert!(FINISH_BUTTON.bottom <= PILL_HEIGHT) };
    }

    #[test]
    fn only_moving_views_keep_the_animation_timer_running() {
        assert!(content_for(BarView::Processing, Locale::English).is_animated());
        assert!(content_for(BarView::Listening { hands_free: true, warning: None }, Locale::English).is_animated());
        assert!(!content_for(BarView::Idle, Locale::English).is_animated());
        assert!(!content_for(BarView::Inserted { can_restore_original: true }, Locale::English).is_animated());
    }

    #[test]
    fn undo_is_on_offer_after_inserting_and_original_only_when_it_differs() {
        let plain = content_for(BarView::Inserted { can_restore_original: false }, Locale::UzLatin);
        let (_, _, buttons, _) = message(&plain);
        assert_eq!(buttons.len(), 1);
        assert_eq!(buttons[0].action, BarAction::UndoInsert);
        assert_eq!(buttons[0].label, "Bekor qiliş");

        let with_original = content_for(BarView::Inserted { can_restore_original: true }, Locale::UzLatin);
        let (_, _, buttons, _) = message(&with_original);
        assert_eq!(buttons[1].action, BarAction::RestoreOriginal);
    }

    #[test]
    fn a_refused_insert_offers_a_copy_in_the_users_language() {
        let content = content_for(BarView::TextReady { code: ErrorCode::TargetPassword }, Locale::Russian);
        let (text, tone, buttons, closable) = message(&content);
        assert!(text.contains("пароля"));
        assert_eq!(tone, Tone::Normal, "a safety check doing its job is not an error");
        assert_eq!(buttons[0].action, BarAction::Copy);
        assert_eq!(buttons[0].label, "Копировать");
        assert!(closable);
    }

    #[test]
    fn retry_appears_only_when_the_audio_still_exists() {
        let waiting = content_for(BarView::Failed { code: ErrorCode::NetOffline, can_retry: true }, Locale::English);
        assert_eq!(message(&waiting).2[0].action, BarAction::Retry);
        let gone = content_for(BarView::Failed { code: ErrorCode::SttFailed, can_retry: false }, Locale::English);
        assert!(message(&gone).2.is_empty());
    }

    #[test]
    fn at_the_bottom_the_bar_sits_just_above_the_taskbar_on_any_scale() {
        for scale in [1.0_f32, 1.25, 1.5, 2.0] {
            let height = (CANVAS_HEIGHT * scale).ceil() as i32;
            let bottom = 1040;
            let top = canvas_top(0, bottom, height, scale, BarPosition::Bottom);
            let gap = bottom - (top + height);
            assert!(gap > 0, "scale {scale}: not under the taskbar");
            assert!(gap <= (8.0 * scale) as i32, "scale {scale}: {gap} above it");
            assert!(top >= 0, "and the taller canvas still fits on the screen");
        }
    }

    const SCREEN: Area = Area { left: 0, top: 0, right: 1920, bottom: 1040 };

    #[test]
    fn nobody_who_never_carried_the_bar_sees_it_anywhere_but_the_middle() {
        assert_eq!(dock_of(BAR_X_MIDDLE), Dock::Bottom);
        let canvas = (CANVAS_WIDTH.ceil() as i32, CANVAS_HEIGHT.ceil() as i32);
        let (x, _) = canvas_origin(Dock::Bottom, SCREEN, canvas, 1.0, BarPosition::Bottom);
        assert_eq!(x, (1920 - canvas.0) / 2);
        assert_eq!(capsule_x(Dock::Bottom, IDLE_WIDTH), (CANVAS_WIDTH - IDLE_WIDTH) / 2.0);
    }

    #[test]
    fn a_place_saved_by_an_earlier_version_goes_to_the_nearest_of_the_three() {
        assert_eq!(dock_of(0), Dock::Left);
        assert_eq!(dock_of(120), Dock::Left);
        assert_eq!(dock_of(400), Dock::Bottom);
        assert_eq!(dock_of(700), Dock::Bottom);
        assert_eq!(dock_of(900), Dock::Right);
        assert_eq!(dock_of(BAR_X_MAX), Dock::Right);
        for dock in [Dock::Bottom, Dock::Left, Dock::Right] {
            assert_eq!(dock_of(bar_x_of(dock)), dock);
        }
    }

    #[test]
    fn a_bar_let_go_lands_on_whichever_place_is_nearest() {
        assert_eq!(dock_for((40, 500), SCREEN, false), Dock::Left);
        assert_eq!(dock_for((1880, 300), SCREEN, false), Dock::Right);
        assert_eq!(dock_for((960, 1000), SCREEN, false), Dock::Bottom);
        assert_eq!(dock_for((1000, 900), SCREEN, false), Dock::Bottom);
        assert_eq!(dock_for((200, 980), SCREEN, false), Dock::Left);
        assert_eq!(dock_for((960, 30), SCREEN, true), Dock::Bottom, "the bar set to the top stays along the top");
    }

    #[test]
    fn every_place_stays_on_any_monitor() {
        for scale in [1.0_f32, 1.25, 1.5, 2.0] {
            let canvas = ((CANVAS_WIDTH * scale).ceil() as i32, (CANVAS_HEIGHT * scale).ceil() as i32);
            for (left, right) in [(0, 1366), (0, 1920), (-1920, 0), (1920, 4480)] {
                let area = Area { left, top: 0, right, bottom: 1040 };
                for dock in [Dock::Bottom, Dock::Left, Dock::Right] {
                    let (x, y) = canvas_origin(dock, area, canvas, scale, BarPosition::Bottom);
                    assert!(x >= left && x + canvas.0 <= right, "{dock:?} at {x} on {left}..{right}");
                    assert!(y >= 0 && y + canvas.1 <= 1040, "{dock:?} at {y}");
                    for width in [IDLE_HEIGHT, MIC_WIDTH, 300.0, CANVAS_WIDTH - EDGE_GAP * 2.0] {
                        let capsule = capsule_x(dock, width);
                        assert!(
                            capsule >= EDGE_GAP - 0.01 && capsule + width <= CANVAS_WIDTH - EDGE_GAP + 0.01,
                            "{dock:?} width {width} at {capsule}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn on_a_side_the_resting_bar_stands_up_and_grows_away_from_the_edge() {
        assert_eq!(idle_size(Dock::Left, None, false), (IDLE_HEIGHT, IDLE_WIDTH));
        assert_eq!(idle_size(Dock::Bottom, None, false), (IDLE_WIDTH, IDLE_HEIGHT));
        assert_eq!(capsule_x(Dock::Left, 300.0), EDGE_GAP);
        assert_eq!(capsule_x(Dock::Right, 300.0) + 300.0, CANVAS_WIDTH - EDGE_GAP);
    }

    #[test]
    fn at_the_top_the_bar_stays_inside_the_work_area() {
        // A taskbar or a second monitor can put the work area's top anywhere.
        assert_eq!(canvas_top(0, 1040, 170, 1.0, BarPosition::Top), 8);
        assert_eq!(canvas_top(-1080, 0, 96, 1.5, BarPosition::Top), -1068);
    }

    #[test]
    fn a_missing_login_offers_to_sign_in_rather_than_only_saying_so() {
        for locale in Locale::ALL {
            let content = content_for(BarView::Failed { code: ErrorCode::AuthExpired, can_retry: false }, locale);
            let (_, tone, buttons, _) = message(&content);
            assert_eq!(tone, Tone::Error);
            assert_eq!(buttons[0].action, BarAction::OpenSettings, "{locale:?}");
            assert!(!buttons[0].label.is_empty(), "{locale:?}");
        }
    }

    #[test]
    fn mic_errors_open_settings() {
        let content = content_for(BarView::Failed { code: ErrorCode::MicDeniedDesktop, can_retry: false }, Locale::UzLatin);
        let (_, tone, buttons, _) = message(&content);
        assert_eq!(tone, Tone::Error);
        assert_eq!(buttons[0].action, BarAction::OpenSettings);
    }

    #[test]
    fn something_to_say_and_to_do_makes_a_card_with_the_buttons_below() {
        let content = content_for(BarView::TextReady { code: ErrorCode::TargetElevated }, Locale::UzLatin);
        let layout = lay_out_message(&content, (200.0, 18.0), &[60.0]).unwrap();
        assert_eq!(layout.text_x, PADDING);
        let button = &layout.buttons[0];
        assert!(button.rect.top >= layout.text_y + 18.0, "under the text");
        let close = layout.close.unwrap();
        assert!(close.left >= layout.text_x + 200.0, "the cross beside the text");
        assert!(close.right <= layout.capsule_width);
        assert!(button.rect.right <= layout.capsule_width - PADDING + 0.01);
        assert!(button.rect.bottom <= layout.capsule_height);
        assert!(button.rect.contains(button.rect.left + 1.0, button.rect.top + 1.0));
        assert!(!button.rect.contains(button.rect.right + 1.0, button.rect.top + 1.0));
    }

    #[test]
    fn a_failure_shows_its_warning_sign_and_keeps_the_text_clear_of_it() {
        let content = content_for(BarView::Failed { code: ErrorCode::NetOffline, can_retry: true }, Locale::UzLatin);
        let layout = lay_out_message(&content, (200.0, 18.0), &[60.0]).unwrap();
        assert!(layout.text_x > PADDING);
    }

    #[test]
    fn only_saying_something_stays_a_slim_pill() {
        let content = content_for(BarView::Notice(Notice::Busy), Locale::UzLatin);
        let layout = lay_out_message(&content, (120.0, 18.0), &[]).unwrap();
        assert!(layout.capsule_height <= 32.0);
        assert!(layout.close.is_none());
        assert_eq!(layout.capsule_width, 120.0 + PADDING * 2.0);
    }

    #[test]
    fn undo_after_inserting_is_a_slim_pill_of_buttons() {
        let content = content_for(BarView::Inserted { can_restore_original: true }, Locale::UzLatin);
        let layout = lay_out_message(&content, (0.0, 0.0), &[70.0, 60.0]).unwrap();
        assert!(layout.capsule_height <= 34.0);
        assert!(layout.buttons[0].rect.right < layout.buttons[1].rect.left);
        assert!(layout.buttons[1].rect.right <= layout.capsule_width);
    }

    #[test]
    fn the_longest_messages_fit_the_canvas() {
        // Wrapped at the most a line may take, on as many lines as the widest wording needs.
        for code in ErrorCode::ALL {
            for locale in Locale::ALL {
                let message = code.message(locale);
                let content = content_for(BarView::Failed { code, can_retry: true }, locale);
                let lines = (message.text.chars().count() as f32 * 7.5 / TEXT_MAX_WIDTH).ceil();
                let label_widths = [message.action.chars().count() as f32 * 7.5];
                let layout = lay_out_message(&content, (TEXT_MAX_WIDTH, lines * 18.0), &label_widths).unwrap();
                assert!(layout.capsule_width <= CANVAS_WIDTH, "{code:?} {locale:?} is {} wide", layout.capsule_width);
                assert!(layout.capsule_height + EDGE_GAP <= CANVAS_HEIGHT, "{code:?} {locale:?} is {} tall", layout.capsule_height);
            }
        }
    }

    #[test]
    fn bars_rise_with_the_voice_and_fall_back_in_silence() {
        let mut bars = LevelBars::default();
        bars.set_level(1.0);
        for _ in 0..30 {
            bars.advance();
        }
        let middle = LevelBars::COUNT / 2;
        assert!(bars.heights()[middle] > 0.9);
        assert!(bars.heights()[0] > 0.2, "the wave reaches the edge");
        assert_eq!(bars.heights()[0], bars.heights()[LevelBars::COUNT - 1], "symmetrical");

        bars.set_level(0.0);
        for _ in 0..60 {
            bars.advance();
        }
        assert!(bars.heights().iter().all(|&height| height < 0.1));
    }

    #[test]
    fn out_of_range_levels_are_clamped() {
        let mut bars = LevelBars::default();
        bars.set_level(7.0);
        for _ in 0..50 {
            bars.advance();
        }
        assert!(bars.heights().iter().all(|&height| height <= 1.0));
    }

    #[test]
    fn what_is_heard_shows_its_end_from_a_whole_word() {
        assert_eq!(live_tail("  salom   dunyo ", 56), "salom dunyo");
        assert_eq!(live_tail("", 56), "");
        let long = "bugun ertalab shaharga borib bozordan non va sut olib keldim";
        let shown = live_tail(long, 30);
        assert!(shown.starts_with('…'), "{shown}");
        assert!(shown.chars().count() <= 30, "{shown}");
        assert!(shown.ends_with("olib keldim"), "{shown}");
        assert!(!shown.starts_with("…r"), "starts at a whole word: {shown}");
    }
}
