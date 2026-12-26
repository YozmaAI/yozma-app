//! Hears the keyboard, on a thread of its own, in two ways.
//!
//! Whether Fn or a right-hand modifier is down, macOS tells anyone who asks: that needs no permission,
//! so the dictation key works from the first minute. Everything else (Esc, shortcuts, the new alphabet)
//! needs an event tap, which macOS allows with its Accessibility permission. The tap takes over once an
//! event has come through it, and not before: a permission macOS says is there may still be a dead one.
//!
//! The dictation key is Fn (Globe) by default: Caps Lock cannot be held on a Mac. What macOS itself
//! does on Fn is a system setting that nothing here changes; the app shows where to turn it off.

use crate::access::{KeySight, Typing};
use crate::gesture::{Gesture, GestureAction};
use crate::mac_ffi::{
    CFMachPortCreateRunLoopSource, CFMachPortInvalidate, CFMachPortRef, CFRelease, CFRunLoopAddSource, CFRunLoopGetCurrent,
    CFRunLoopRemoveSource, CFRunLoopRunInMode, CFRunLoopSourceRef, CGEventGetFlags, CGEventGetIntegerValueField,
    CGEventKeyboardGetUnicodeString, CGEventKeyboardSetUnicodeString, CGEventRef, CGEventSourceCounterForEventType, CGEventSourceKeyState,
    CGEventTapCreate, CGEventTapEnable, CGEventTapIsEnabled, FLAG_CAPS_LOCK, FLAG_COMMAND, FLAG_CONTROL, FLAG_OPTION, FLAG_RIGHT_OPTION,
    FLAG_SHIFT, K_CG_EVENT_FLAGS_CHANGED, K_CG_EVENT_KEY_DOWN, K_CG_EVENT_KEY_UP, K_CG_EVENT_LEFT_MOUSE_DOWN, K_CG_EVENT_OTHER_MOUSE_DOWN,
    K_CG_EVENT_RIGHT_MOUSE_DOWN, K_CG_EVENT_SOURCE_STATE_HID, K_CG_EVENT_SOURCE_USER_DATA, K_CG_EVENT_TAP_DISABLED_BY_TIMEOUT,
    K_CG_EVENT_TAP_DISABLED_BY_USER_INPUT, K_CG_EVENT_TAP_OPTION_DEFAULT, K_CG_HEAD_INSERT_EVENT_TAP, K_CG_KEYBOARD_EVENT_KEYCODE,
    K_CG_SESSION_EVENT_TAP, PlatformError, kCFAllocatorDefault, kCFRunLoopDefaultMode,
};
use crate::system::{gives_typing_app_by_app, typing};
use crate::typing::{INJECTED_MARKER, MouseSide, tap_key};
use block2::RcBlock;
use objc2_app_kit::{NSEvent, NSEventMask};
use std::cell::RefCell;
use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, AtomicU64, Ordering};
use std::time::{Duration, Instant};

const RIGHT_OPTION: u32 = 61;
const RIGHT_COMMAND: u32 = 54;
const RIGHT_CONTROL: u32 = 62;
const FN_KEY: u32 = 63;
const KEY_ESCAPE: u32 = 53;
const KEY_Z: u32 = 6;
const KEY_X: u32 = 7;
const KEY_K: u32 = 40;

/// As the settings keep it, when nobody has chosen another.
pub const DEFAULT_HOTKEY: &str = "vk:63";

const TICK: Duration = Duration::from_millis(15);
const IDLE_WAIT: Duration = Duration::from_millis(250);
const PERMISSION_LOOK: Duration = Duration::from_millis(500);
const LATE: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookEvent {
    Gesture(GestureAction),
    /// The dictation key has been held long enough that it may become push-to-talk (`true`), or
    /// that is over (`false`). See `Gesture::take_prime_change`.
    Prime(bool),
    /// Esc, only while a dictation is running.
    Cancel,
    /// Option+Shift+Z.
    InsertLast,
    /// Option+Shift+X.
    CopyLast,
    /// Option+Shift+K, once `set_meeting_key` has it on.
    Meeting,
    /// Command+Option and a digit that has a transform on it.
    Transform(u8),
}

/// What dictation is held on. In the settings: `vk:61`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hotkey {
    Key(u32),
    Mouse(MouseSide),
}

impl Hotkey {
    pub fn parse(value: &str) -> Option<Self> {
        let code: u32 = value.strip_prefix("vk:")?.parse().ok()?;
        is_usable_key(code).then_some(Self::Key(code))
    }
}

/// The right-hand modifiers and the function keys nothing else uses.
fn is_usable_key(code: u32) -> bool {
    matches!(code, RIGHT_OPTION | RIGHT_COMMAND | RIGHT_CONTROL | FN_KEY | 105 | 107 | 113 | 106 | 64 | 79 | 80 | 90)
}

/// The bit that says this modifier is down, apart from its twin on the left.
fn modifier_bit(code: u32) -> Option<u64> {
    match code {
        RIGHT_OPTION => Some(0x40),
        RIGHT_COMMAND => Some(0x10),
        RIGHT_CONTROL => Some(0x2000),
        FN_KEY => Some(0x80_0000),
        _ => None,
    }
}

/// The digit of a number-row key. They are not in order on this keyboard layout's codes.
fn digit_of(code: u32) -> Option<u32> {
    match code {
        18 => Some(1),
        19 => Some(2),
        20 => Some(3),
        21 => Some(4),
        23 => Some(5),
        22 => Some(6),
        26 => Some(7),
        28 => Some(8),
        25 => Some(9),
        _ => None,
    }
}

/// First-run "try the key": while on, the key only moves a light on the screen.
#[derive(Debug, Default)]
pub struct KeyProbe {
    active: AtomicBool,
    held: AtomicBool,
    presses: AtomicU32,
}

impl KeyProbe {
    pub fn is_held(&self) -> bool {
        self.held.load(Ordering::SeqCst)
    }

    pub fn presses(&self) -> u32 {
        self.presses.load(Ordering::SeqCst)
    }
}

/// Shared with the rest of the app. Plain atomics, because the tap callback may not wait.
#[derive(Default)]
pub struct HookControl {
    cancel_armed: AtomicBool,
    reset_requested: AtomicBool,
    latch_requested: AtomicBool,
    input_stamp: AtomicU64,
    probe: KeyProbe,
    /// The key's code, or 0 for the default.
    hotkey: AtomicU32,
    transform_digits: AtomicU32,
    meeting_key: AtomicBool,
    /// The keys after P and L write ö ğ ş ç, the key left of 1 writes ʼ (`alphabet`).
    new_alphabet: AtomicBool,
    stop: AtomicBool,
    capturing: AtomicBool,
    /// The code of the key pressed while capturing, or 0.
    captured: AtomicU32,
    /// Keys that went to the app in front.
    touched: AtomicU64,
}

impl HookControl {
    pub fn set_transform_digits(&self, digits: u32) {
        self.transform_digits.store(digits, Ordering::SeqCst);
    }

    /// Off, the combination stays with whatever app has it.
    pub fn set_meeting_key(&self, on: bool) {
        self.meeting_key.store(on, Ordering::SeqCst);
    }

    /// The 2026 alphabet on this keyboard, in every app, while Yozma runs.
    pub fn set_new_alphabet(&self, on: bool) {
        self.new_alphabet.store(on, Ordering::SeqCst);
    }

    pub fn new_alphabet(&self) -> bool {
        self.new_alphabet.load(Ordering::SeqCst)
    }

    pub fn hotkey(&self) -> Hotkey {
        match self.hotkey.load(Ordering::SeqCst) {
            0 => Hotkey::Key(FN_KEY),
            code => Hotkey::Key(code),
        }
    }

    pub fn set_hotkey(&self, hotkey: Hotkey) {
        if let Hotkey::Key(code) = hotkey {
            self.hotkey.store(code, Ordering::SeqCst);
        }
        self.reset_gesture();
    }

    pub fn start_key_test(&self) {
        self.probe.held.store(false, Ordering::SeqCst);
        self.probe.presses.store(0, Ordering::SeqCst);
        self.probe.active.store(true, Ordering::SeqCst);
        self.reset_gesture();
    }

    pub fn stop_key_test(&self) {
        self.probe.active.store(false, Ordering::SeqCst);
        self.probe.held.store(false, Ordering::SeqCst);
    }

    pub fn key_test(&self) -> &KeyProbe {
        &self.probe
    }

    /// Only Windows has an order among its hooks.
    pub fn go_first(&self) {}

    pub fn set_cancel_armed(&self, armed: bool) {
        self.cancel_armed.store(armed, Ordering::SeqCst);
    }

    pub fn reset_gesture(&self) {
        self.reset_requested.store(true, Ordering::SeqCst);
    }

    pub fn latch_gesture(&self) {
        self.latch_requested.store(true, Ordering::SeqCst);
    }

    pub fn input_stamp(&self) -> u64 {
        self.input_stamp.load(Ordering::SeqCst)
    }

    /// Whether `touches` can be relied on: other keys are heard only through the tap.
    pub fn sees_touches(&self) -> bool {
        !TAP.load(Ordering::SeqCst).is_null() && HEARD.load(Ordering::SeqCst)
    }

    /// Keys the person has pressed in other apps so far, and clicks. macOS counts those itself.
    pub fn touches(&self) -> (u64, u64) {
        let clicks = [K_CG_EVENT_LEFT_MOUSE_DOWN, K_CG_EVENT_RIGHT_MOUSE_DOWN, K_CG_EVENT_OTHER_MOUSE_DOWN]
            .iter()
            .map(|kind| u64::from(unsafe { CGEventSourceCounterForEventType(K_CG_EVENT_SOURCE_STATE_HID, *kind) }))
            .sum();
        (self.touched.load(Ordering::SeqCst), clicks)
    }

    pub fn watch_clicks(&self, _on: bool) {}

    /// The next key pressed is only noted, for choosing the dictation key: it reaches no app and
    /// starts nothing. Keys a web page never sees, like Fn, come through this way too.
    pub fn start_capture(&self) {
        self.captured.store(0, Ordering::SeqCst);
        self.capturing.store(true, Ordering::SeqCst);
        self.reset_gesture();
    }

    pub fn stop_capture(&self) {
        self.capturing.store(false, Ordering::SeqCst);
    }

    /// The key pressed since `start_capture`, once. Capturing stops with it.
    pub fn take_capture(&self) -> Option<u32> {
        match self.captured.swap(0, Ordering::SeqCst) {
            0 => None,
            code => Some(code),
        }
    }

    /// Notes a press, if one is wanted. True when the press was taken.
    fn capture(&self, code: u32) -> bool {
        if self.capturing.swap(false, Ordering::SeqCst) {
            self.captured.store(code, Ordering::SeqCst);
            true
        } else {
            false
        }
    }
}

type OnEvent = Box<dyn Fn(HookEvent) + Send>;

struct HookState {
    gesture: Gesture,
    started: Instant,
    on_event: OnEvent,
    control: Arc<HookControl>,
    is_down: bool,
    /// A key whose press we swallowed: its release must go the same way.
    swallowed_key: Option<u32>,
    sight: KeySight,
}

thread_local! {
    static STATE: RefCell<Option<HookState>> = const { RefCell::new(None) };
}

static TAP: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());

/// An event has come through the tap, so it is a live one.
static HEARD: AtomicBool = AtomicBool::new(false);

/// The keys that can be looked at without a tap, the default first.
const MODIFIERS: [u32; 4] = [FN_KEY, RIGHT_OPTION, RIGHT_COMMAND, RIGHT_CONTROL];

/// What macOS reports of one of `MODIFIERS`, beside what it answers when asked.
struct Reported {
    is_down: AtomicBool,
    presses: AtomicU32,
}

static REPORTED: [Reported; 4] = [const { Reported { is_down: AtomicBool::new(false), presses: AtomicU32::new(0) } }; 4];

fn reported(code: u32) -> Option<&'static Reported> {
    MODIFIERS.iter().position(|modifier| *modifier == code).map(|index| &REPORTED[index])
}

fn note_report(event: &NSEvent) {
    let code = u32::from(event.keyCode());
    let (Some(reported), Some(bit)) = (reported(code), modifier_bit(code)) else { return };
    let is_down = event.modifierFlags().bits() as u64 & bit != 0;
    if !reported.is_down.swap(is_down, Ordering::SeqCst) && is_down {
        reported.presses.fetch_add(1, Ordering::SeqCst);
    }
}

/// Has macOS report the modifier keys too, in other apps and in Yozma's own windows. It needs no
/// permission. Once, on the main thread, where the reports arrive.
pub fn watch_modifiers() {
    let elsewhere = RcBlock::new(|event: NonNull<NSEvent>| note_report(unsafe { event.as_ref() }));
    let here = RcBlock::new(|event: NonNull<NSEvent>| -> *mut NSEvent {
        note_report(unsafe { event.as_ref() });
        event.as_ptr()
    });
    let watching = [NSEvent::addGlobalMonitorForEventsMatchingMask_handler(NSEventMask::FlagsChanged, &elsewhere), unsafe {
        NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::FlagsChanged, &here)
    }];
    log::info!("modifier keys reported elsewhere: {}, here: {}", watching[0].is_some(), watching[1].is_some());
    // For as long as the app runs.
    std::mem::forget(watching);
}

fn begin_event(state: &mut HookState) -> u64 {
    if state.control.reset_requested.swap(false, Ordering::SeqCst) {
        state.gesture.reset();
    }
    if state.control.latch_requested.swap(false, Ordering::SeqCst) {
        state.gesture.latch_hands_free();
    }
    state.started.elapsed().as_millis() as u64
}

/// Whether the plain tap has to be sent on, because the gesture decided that is all it was.
fn deliver(state: &mut HookState, action: Option<GestureAction>) -> bool {
    let replay = match action {
        Some(GestureAction::Tap) => true,
        Some(action) => {
            (state.on_event)(HookEvent::Gesture(action));
            false
        }
        None => false,
    };
    // After the action, so a start takes the primed microphone over before it would be let go.
    if let Some(primed) = state.gesture.take_prime_change() {
        (state.on_event)(HookEvent::Prime(primed));
    }
    replay
}

fn on_hotkey(state: &mut HookState, now: u64, is_press: bool) -> bool {
    if state.control.probe.active.load(Ordering::SeqCst) {
        if is_press && !state.is_down {
            state.is_down = true;
            state.control.probe.held.store(true, Ordering::SeqCst);
            state.control.probe.presses.fetch_add(1, Ordering::SeqCst);
        } else if !is_press {
            state.is_down = false;
            state.control.probe.held.store(false, Ordering::SeqCst);
        }
        return false;
    }
    if is_press {
        if state.is_down {
            return false;
        }
        state.is_down = true;
        let action = state.gesture.on_down(now);
        deliver(state, action)
    } else {
        state.is_down = false;
        let action = state.gesture.on_up(now);
        deliver(state, action)
    }
}

/// `true` when the event stops here. The second value is a tap to send on afterwards.
fn on_key(state: &mut HookState, code: u32, flags: u64, is_press: bool) -> (bool, Option<u32>) {
    let now = begin_event(state);
    if is_press {
        state.control.input_stamp.fetch_add(1, Ordering::SeqCst);
    }
    if !is_press && state.swallowed_key == Some(code) {
        state.swallowed_key = None;
        return (true, None);
    }
    if is_press && state.control.capture(code) {
        state.swallowed_key = Some(code);
        return (true, None);
    }
    if state.control.hotkey() == Hotkey::Key(code) {
        if state.gesture.is_combo() {
            // Part of a shortcut: its repeats and release belong to whatever it was pressed with.
            if !is_press {
                state.is_down = false;
                let _ = state.gesture.on_up(now);
            }
            return (false, None);
        }
        let replay = on_hotkey(state, now, is_press);
        return (true, replay.then_some(code));
    }
    if !is_press && state.swallowed_key == Some(code) {
        state.swallowed_key = None;
        return (true, None);
    }
    if is_press && !state.control.probe.active.load(Ordering::SeqCst) {
        let digits = state.control.transform_digits.load(Ordering::SeqCst);
        if flags & FLAG_COMMAND != 0
            && flags & FLAG_OPTION != 0
            && let Some(digit) = digit_of(code).filter(|digit| digits & (1 << digit) != 0)
        {
            (state.on_event)(HookEvent::Transform(digit as u8));
            state.swallowed_key = Some(code);
            return (true, None);
        }
        let event = if code == KEY_ESCAPE && state.control.cancel_armed.load(Ordering::SeqCst) {
            Some(HookEvent::Cancel)
        } else if flags & FLAG_OPTION != 0 && flags & FLAG_SHIFT != 0 && code == KEY_Z {
            Some(HookEvent::InsertLast)
        } else if flags & FLAG_OPTION != 0 && flags & FLAG_SHIFT != 0 && code == KEY_X {
            Some(HookEvent::CopyLast)
        } else if flags & FLAG_OPTION != 0 && flags & FLAG_SHIFT != 0 && code == KEY_K && state.control.meeting_key.load(Ordering::SeqCst) {
            Some(HookEvent::Meeting)
        } else {
            None
        };
        if let Some(event) = event {
            // Held down it repeats, and would end the meeting it has just begun.
            if event == HookEvent::Meeting && state.swallowed_key == Some(code) {
                return (true, None);
            }
            (state.on_event)(event);
            state.swallowed_key = Some(code);
            return (true, None);
        }
        // Another key with the dictation key down, like Fn+F or Right ⌘+C: it was meant as a
        // shortcut. The key goes on as usual; dictation keeps out of it, or drops what just began.
        if state.is_down
            && let Some(action) = state.gesture.on_other_key(now)
        {
            deliver(state, Some(action));
        }
    }
    (false, None)
}

/// A modifier says nothing but "flags changed", and only its own bit tells which way it went. It
/// always goes on to the app: a swallowed modifier leaves macOS thinking it is still held.
fn on_modifier(state: &mut HookState, code: u32, flags: u64) {
    let Some(bit) = modifier_bit(code) else { return };
    let is_press = flags & bit != 0;
    // Noted, not swallowed: a modifier swallowed halfway would stay held as far as macOS knows.
    if is_press && state.control.capture(code) {
        return;
    }
    if state.control.hotkey() != Hotkey::Key(code) {
        return;
    }
    let now = begin_event(state);
    if is_press {
        state.control.input_stamp.fetch_add(1, Ordering::SeqCst);
    }
    on_hotkey(state, now, is_press);
}

unsafe extern "C" fn tap_callback(_proxy: *mut c_void, kind: u32, event: CGEventRef, _refcon: *mut c_void) -> CGEventRef {
    if kind == K_CG_EVENT_TAP_DISABLED_BY_TIMEOUT || kind == K_CG_EVENT_TAP_DISABLED_BY_USER_INPUT {
        let tap = TAP.load(Ordering::SeqCst);
        if !tap.is_null() {
            unsafe { CGEventTapEnable(tap, true) };
        }
        return event;
    }
    HEARD.store(true, Ordering::SeqCst);
    if unsafe { CGEventGetIntegerValueField(event, K_CG_EVENT_SOURCE_USER_DATA) } == INJECTED_MARKER {
        return event;
    }
    let code = unsafe { CGEventGetIntegerValueField(event, K_CG_KEYBOARD_EVENT_KEYCODE) } as u32;
    let flags = unsafe { CGEventGetFlags(event) };
    if kind == K_CG_EVENT_KEY_DOWN || kind == K_CG_EVENT_KEY_UP {
        let on = STATE
            .with(|cell| cell.try_borrow().ok().and_then(|slot| slot.as_ref().map(|state| state.control.new_alphabet())).unwrap_or(false));
        if on {
            // SAFETY: a key event handed to this tap, which stays ours until it is returned.
            unsafe { write_new_alphabet(event, code, flags) };
        }
    }
    // try_borrow: dropping one key beats a panic across this boundary, which would end the app.
    let decided = STATE.with(|cell| {
        cell.try_borrow_mut().ok().and_then(|mut slot| {
            slot.as_mut().map(|state| match kind {
                K_CG_EVENT_FLAGS_CHANGED => {
                    on_modifier(state, code, flags);
                    (false, None)
                }
                K_CG_EVENT_KEY_DOWN => {
                    let decided = on_key(state, code, flags, true);
                    if !decided.0 {
                        state.control.touched.fetch_add(1, Ordering::SeqCst);
                    }
                    decided
                }
                K_CG_EVENT_KEY_UP => on_key(state, code, flags, false),
                _ => (false, None),
            })
        })
    });
    match decided {
        Some((swallow, replay)) => {
            if let Some(code) = replay {
                let _ = tap_key(code);
            }
            if swallow { std::ptr::null_mut() } else { event }
        }
        None => event,
    }
}

/// The keys the new alphabet takes over, by their position: `[ ] ; ' \``.
fn alphabet_base(code: u32) -> Option<char> {
    match code {
        33 => Some('['),
        30 => Some(']'),
        41 => Some(';'),
        39 => Some('\''),
        50 => Some('`'),
        _ => None,
    }
}

/// Rewrites the letter a key event carries, in place, so the app gets ö where the layout said [.
/// Command and Control stay shortcuts; Right Option gives the old symbol back. What the layout
/// itself wrote decides, so a Russian layout's х is left alone.
unsafe fn write_new_alphabet(event: CGEventRef, code: u32, flags: u64) {
    let Some(position) = alphabet_base(code) else { return };
    if flags & (FLAG_COMMAND | FLAG_CONTROL) != 0 {
        return;
    }
    let letter = if flags & FLAG_OPTION != 0 {
        if flags & FLAG_RIGHT_OPTION == 0 {
            return;
        }
        crate::alphabet::original(position, flags & FLAG_SHIFT != 0)
    } else {
        let mut units = [0u16; 4];
        let mut length: usize = 0;
        unsafe { CGEventKeyboardGetUnicodeString(event, units.len(), &mut length, units.as_mut_ptr()) };
        if length != 1 {
            return;
        }
        let written = char::from_u32(u32::from(units[0]));
        written.and_then(|written| crate::alphabet::new_letter(written, flags & FLAG_CAPS_LOCK != 0))
    };
    if let Some(letter) = letter {
        let mut units = [0u16; 2];
        let encoded = letter.encode_utf16(&mut units);
        unsafe { CGEventKeyboardSetUnicodeString(event, encoded.len(), encoded.as_ptr()) };
    }
}

fn run(control: Arc<HookControl>, on_event: OnEvent) {
    STATE.with(|cell| {
        *cell.borrow_mut() = Some(HookState {
            gesture: Gesture::default(),
            started: Instant::now(),
            on_event,
            control: control.clone(),
            is_down: false,
            swallowed_key: None,
            sight: KeySight::default(),
        });
    });
    let asker = Arc::new(Asker::default());
    let for_thread = (control.clone(), asker.clone());
    let started = std::thread::Builder::new().name("yozma-permission".into()).spawn(move || keep_asking(&for_thread.0, &for_thread.1));
    if let Err(error) = started {
        log::error!("no thread to ask for the keyboard: {error}");
    }
    let mut tap: Option<Tap> = None;
    let mut last = Instant::now();
    while !control.stop.load(Ordering::SeqCst) {
        if tap.as_ref().is_some_and(|tap| asker.lost.load(Ordering::SeqCst) || !tap.is_alive()) {
            log::warn!("the keyboard tap is let go");
            tap = None;
            release();
            asker.wanted.store(true, Ordering::SeqCst);
        }
        if tap.is_none() {
            let port = asker.port.swap(std::ptr::null_mut(), Ordering::SeqCst);
            if !port.is_null() {
                tap = Some(Tap::listen(port));
                log::info!("keyboard tap installed");
            }
        }
        let heard = tap.is_some() && HEARD.load(Ordering::SeqCst);
        if tap.is_none() {
            std::thread::sleep(TICK);
        } else {
            let wait = if !heard || needs_tick() { TICK } else { IDLE_WAIT };
            unsafe { CFRunLoopRunInMode(kCFRunLoopDefaultMode, wait.as_secs_f64(), false) };
        }
        STATE.with(|cell| {
            if let Ok(mut slot) = cell.try_borrow_mut()
                && let Some(state) = slot.as_mut()
            {
                if !heard {
                    look_at_modifiers(state);
                }
                let now = begin_event(state);
                let action = state.gesture.on_tick(now);
                deliver(state, action);
            }
        });
        // A key let go meanwhile was noticed late.
        if last.elapsed() > LATE {
            log::warn!("the keyboard was not looked at for {} ms", last.elapsed().as_millis());
        }
        last = Instant::now();
    }
}

/// Asks macOS for a tap, on a thread of its own: while a question about another permission is on the
/// screen macOS answers nothing, and whoever asks waits. The key must be looked at all the while.
struct Asker {
    /// The next tap to come is for the hook's thread to take.
    wanted: AtomicBool,
    port: AtomicPtr<c_void>,
    lost: AtomicBool,
}

impl Default for Asker {
    fn default() -> Self {
        Self { wanted: AtomicBool::new(true), port: AtomicPtr::default(), lost: AtomicBool::new(false) }
    }
}

/// Where macOS allows some apps and not others, a tap that hears only those would leave the key dead in
/// the rest: there the tap is for whoever allowed every app.
fn keep_asking(control: &HookControl, asker: &Asker) {
    let mut allowed = false;
    while !control.stop.load(Ordering::SeqCst) {
        let now = typing() == Typing::All;
        if asker.wanted.load(Ordering::SeqCst) {
            if !now && gives_typing_app_by_app() {
                std::thread::sleep(PERMISSION_LOOK);
                continue;
            }
            let port = Tap::create();
            if !port.is_null() {
                asker.lost.store(false, Ordering::SeqCst);
                asker.wanted.store(false, Ordering::SeqCst);
                asker.port.store(port, Ordering::SeqCst);
            }
        } else if allowed && !now {
            // Only a yes that turned into a no: a late answer is not a refusal.
            log::warn!("typing into every app is no longer allowed");
            asker.lost.store(true, Ordering::SeqCst);
        }
        allowed = now;
        std::thread::sleep(PERMISSION_LOOK);
    }
}

fn needs_tick() -> bool {
    STATE.with(|cell| cell.try_borrow().ok().and_then(|slot| slot.as_ref().map(|state| state.gesture.needs_tick())).unwrap_or(false))
}

/// Without a tap: is the dictation key down now? For choosing another, any that could be one.
fn look_at_modifiers(state: &mut HookState) {
    let is_down = |code: u32| unsafe { CGEventSourceKeyState(K_CG_EVENT_SOURCE_STATE_HID, code as u16) };
    let report =
        |code: u32| reported(code).map_or((false, 0), |key| (key.is_down.load(Ordering::SeqCst), key.presses.load(Ordering::SeqCst)));
    if state.control.capturing.load(Ordering::SeqCst) {
        if let Some(code) = MODIFIERS.into_iter().find(|code| is_down(*code) || report(*code).0) {
            state.control.capture(code);
        }
        return;
    }
    let Hotkey::Key(code) = state.control.hotkey() else { return };
    if modifier_bit(code).is_some() {
        let (reported, presses) = report(code);
        let now = state.started.elapsed().as_millis() as u64;
        let down = state.sight.is_down(now, is_down(code), reported, presses);
        on_look(state, down);
    }
}

/// The same as an event would do, once for each change.
fn on_look(state: &mut HookState, is_down: bool) {
    if is_down != state.is_down {
        let now = begin_event(state);
        on_hotkey(state, now, is_down);
    }
}

/// The release of a key held as the tap went will never be heard.
fn release() {
    STATE.with(|cell| {
        if let Ok(mut slot) = cell.try_borrow_mut()
            && let Some(state) = slot.as_mut()
        {
            state.swallowed_key = None;
            on_look(state, false);
        }
    });
}

struct Tap {
    port: CFMachPortRef,
    source: CFRunLoopSourceRef,
}

impl Tap {
    /// Tried whatever macOS says of the permission: its answer can lag behind what was just allowed.
    fn create() -> CFMachPortRef {
        let mask = (1_u64 << K_CG_EVENT_KEY_DOWN) | (1_u64 << K_CG_EVENT_KEY_UP) | (1_u64 << K_CG_EVENT_FLAGS_CHANGED);
        unsafe {
            CGEventTapCreate(
                K_CG_SESSION_EVENT_TAP,
                K_CG_HEAD_INSERT_EVENT_TAP,
                K_CG_EVENT_TAP_OPTION_DEFAULT,
                mask,
                tap_callback,
                std::ptr::null_mut(),
            )
        }
    }

    /// Its events come to this thread from now on.
    fn listen(port: CFMachPortRef) -> Self {
        HEARD.store(false, Ordering::SeqCst);
        TAP.store(port, Ordering::SeqCst);
        let source = unsafe { CFMachPortCreateRunLoopSource(kCFAllocatorDefault, port, 0) };
        unsafe {
            CFRunLoopAddSource(CFRunLoopGetCurrent(), source, kCFRunLoopDefaultMode);
            CGEventTapEnable(port, true);
        }
        Self { port, source }
    }

    /// macOS turns a tap off now and then, after sleep for one. Turned on again if it will have it.
    fn is_alive(&self) -> bool {
        unsafe {
            if !CGEventTapIsEnabled(self.port) {
                CGEventTapEnable(self.port, true);
            }
            CGEventTapIsEnabled(self.port)
        }
    }
}

impl Drop for Tap {
    /// One left behind without the permission holds up every key on the Mac.
    fn drop(&mut self) {
        TAP.store(std::ptr::null_mut(), Ordering::SeqCst);
        HEARD.store(false, Ordering::SeqCst);
        unsafe {
            CGEventTapEnable(self.port, false);
            CFRunLoopRemoveSource(CFRunLoopGetCurrent(), self.source, kCFRunLoopDefaultMode);
            CFMachPortInvalidate(self.port);
            CFRelease(self.source);
            CFRelease(self.port);
        }
    }
}

/// Running tap. Dropping it stops the thread.
pub struct KeyboardHook {
    control: Arc<HookControl>,
}

impl KeyboardHook {
    pub fn start(on_event: impl Fn(HookEvent) + Send + 'static) -> Result<Self, PlatformError> {
        let control = Arc::new(HookControl::default());
        let for_thread = control.clone();
        std::thread::Builder::new()
            .name("yozma-hook".into())
            .spawn(move || run(for_thread, Box::new(on_event)))
            .map_err(|error| PlatformError(error.to_string()))?;
        Ok(Self { control })
    }

    pub fn control(&self) -> Arc<HookControl> {
        self.control.clone()
    }
}

impl Drop for KeyboardHook {
    fn drop(&mut self) {
        self.control.stop.store(true, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_keys_nobody_needs_for_typing_can_be_chosen() {
        assert_eq!(Hotkey::parse(DEFAULT_HOTKEY), Some(Hotkey::Key(FN_KEY)));
        assert_eq!(Hotkey::parse("vk:61"), Some(Hotkey::Key(RIGHT_OPTION)));
        assert_eq!(Hotkey::parse("vk:36"), None, "Return");
        assert_eq!(Hotkey::parse("mouse:x1"), None);
    }

    fn mac_state() -> (HookState, Arc<HookControl>, Arc<std::sync::Mutex<Vec<HookEvent>>>) {
        let control = Arc::new(HookControl::default());
        let heard: Arc<std::sync::Mutex<Vec<HookEvent>>> = Arc::default();
        let listener = heard.clone();
        let state = HookState {
            gesture: Gesture::default(),
            started: Instant::now(),
            on_event: Box::new(move |event| listener.lock().unwrap().push(event)),
            control: control.clone(),
            is_down: false,
            swallowed_key: None,
            sight: KeySight::default(),
        };
        (state, control, heard)
    }

    const KEY_F: u32 = 3;

    #[test]
    fn fn_is_the_key_until_someone_chooses_another() {
        assert_eq!(HookControl::default().hotkey(), Hotkey::Key(FN_KEY));
    }

    #[test]
    fn fn_with_another_key_is_a_shortcut_and_dictates_nothing() {
        let (mut state, _control, heard) = mac_state();
        on_modifier(&mut state, FN_KEY, 0x80_0000);
        assert_eq!(on_key(&mut state, KEY_F, 0x80_0000, true), (false, None), "Fn+F still reaches macOS");
        assert_eq!(on_key(&mut state, KEY_F, 0x80_0000, false), (false, None));
        on_modifier(&mut state, FN_KEY, 0);
        assert_eq!(*heard.lock().unwrap(), [HookEvent::Gesture(GestureAction::Combo)]);
        assert!(!state.gesture.needs_tick(), "nothing is left waiting to start");
    }

    #[test]
    fn a_key_typed_after_fn_was_let_go_is_plain_typing() {
        let (mut state, _control, heard) = mac_state();
        on_modifier(&mut state, FN_KEY, 0x80_0000);
        on_modifier(&mut state, FN_KEY, 0);
        assert_eq!(on_key(&mut state, KEY_F, 0, true), (false, None));
        assert!(heard.lock().unwrap().is_empty());
    }

    #[test]
    fn choosing_the_key_hears_fn_which_no_web_page_can() {
        let (mut state, control, heard) = mac_state();
        control.start_capture();
        on_modifier(&mut state, FN_KEY, 0x80_0000);
        on_modifier(&mut state, FN_KEY, 0);
        assert_eq!(control.take_capture(), Some(FN_KEY));
        assert!(heard.lock().unwrap().is_empty(), "nothing dictated");
    }

    #[test]
    fn a_key_pressed_to_be_chosen_reaches_no_app() {
        let (mut state, control, _heard) = mac_state();
        control.start_capture();
        assert_eq!(on_key(&mut state, 105, 0, true), (true, None));
        assert_eq!(on_key(&mut state, 105, 0, false), (true, None));
        assert_eq!(control.take_capture(), Some(105));
        assert_eq!(on_key(&mut state, KEY_F, 0, true), (false, None));
    }

    #[test]
    fn the_number_row_is_read_by_digit() {
        assert_eq!(digit_of(18), Some(1));
        assert_eq!(digit_of(25), Some(9));
        assert_eq!(digit_of(29), None, "zero is not a transform");
    }
}
