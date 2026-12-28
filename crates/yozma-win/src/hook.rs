//! Low-level keyboard hook running on its own thread, and a mouse hook only for whoever dictates
//! with a side button, or while words are written as they are said: every mouse move in Windows would
//! otherwise pass through us for nothing.
//!
//! The hook callback must return fast or Windows removes the hook, so it only updates the
//! gesture and hands the result to a callback; all real work happens elsewhere.

use crate::gesture::{Gesture, GestureAction};
use crate::typing::{INJECTED_MARKER, MouseSide, Stroke, press_keys, tap_key, tap_mouse, type_char};
use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::time::Instant;
use windows::Win32::Foundation::{HINSTANCE, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, GetKeyboardLayout, MAPVK_VK_TO_CHAR, MapVirtualKeyExW, VK_CAPITAL, VK_CONTROL, VK_ESCAPE, VK_K,
    VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MENU, VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT, VK_X, VK_Z,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, HC_ACTION, HHOOK, KBDLLHOOKSTRUCT,
    KillTimer, MSG, MSLLHOOKSTRUCT, PostThreadMessageW, SetTimer, SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx, WH_KEYBOARD_LL,
    WH_MOUSE_LL, WM_APP, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_QUIT, WM_RBUTTONDOWN, WM_SYSKEYDOWN, WM_SYSKEYUP,
    WM_TIMER, WM_XBUTTONDOWN, WM_XBUTTONUP,
};

const REINSTALL_MESSAGE: u32 = WM_APP + 1;
/// `HookControl::watch_clicks` was turned on or off.
const MOUSE_MESSAGE: u32 = WM_APP + 2;
const TICK_MS: u32 = 15;
const WATCHDOG_MS: u32 = 30_000;
/// Windows can remove a hook without notice, after a stall or across sleep. Silence this long
/// costs nothing to answer by installing the hook again.
const QUIET_BEFORE_REINSTALL_MS: u64 = 60_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookEvent {
    Gesture(GestureAction),
    /// The same on the other key, `set_assistant_key`: what is said goes to a coding assistant.
    Assistant(GestureAction),
    /// The dictation key has been held long enough that it may become push-to-talk (`true`), or
    /// that is over (`false`). See `Gesture::take_prime_change`.
    Prime(bool),
    /// Esc, only while a dictation is running.
    Cancel,
    /// Alt+Shift+Z.
    InsertLast,
    /// Alt+Shift+X.
    CopyLast,
    /// Alt+Shift+K, once `set_meeting_key` has it on.
    Meeting,
    /// Win+Alt and a digit that has a transform on it.
    Transform(u8),
}

/// Unassigned, so nothing reacts to it. With the digit swallowed, a window would see Alt pressed
/// and let go with nothing between, which opens its menu, and Windows the same with its Start menu.
const MASK_KEY: u32 = 0xE8;

/// What dictation is held on. In the settings: `vk:20`, `mouse:x1`, `mouse:x2`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hotkey {
    Key(u32),
    Mouse(MouseSide),
}

/// As the settings keep it, when nobody has chosen another.
pub const DEFAULT_HOTKEY: &str = "vk:20";

const CAPS_LOCK: u32 = VK_CAPITAL.0 as u32;
const MOUSE_X1: u32 = 0x1_0001;
const MOUSE_X2: u32 = 0x1_0002;

impl Hotkey {
    /// Refuses keys that are needed for typing or belong to Windows. Losing Enter to a mistaken
    /// setting would leave someone with no way to type their way back.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "mouse:x1" => Some(Self::Mouse(MouseSide::X1)),
            "mouse:x2" => Some(Self::Mouse(MouseSide::X2)),
            _ => {
                let code: u32 = value.strip_prefix("vk:")?.parse().ok()?;
                is_usable_key(code).then_some(Self::Key(code))
            }
        }
    }

    fn encoded(self) -> u32 {
        match self {
            Self::Key(code) => code,
            Self::Mouse(MouseSide::X1) => MOUSE_X1,
            Self::Mouse(MouseSide::X2) => MOUSE_X2,
        }
    }

    fn decoded(code: u32) -> Self {
        match code {
            MOUSE_X1 => Self::Mouse(MouseSide::X1),
            MOUSE_X2 => Self::Mouse(MouseSide::X2),
            0 => Self::Key(CAPS_LOCK),
            key => Self::Key(key),
        }
    }
}

/// Caps Lock, Pause, Scroll Lock, the function keys, right Ctrl, right Alt and the menu key.
fn is_usable_key(code: u32) -> bool {
    matches!(code, 20 | 19 | 145 | 112..=135 | 163 | 165 | 93)
}

/// First-run "try the key": while on, the key only moves a light on the screen. It is told at the
/// press itself, because the gesture would make a short press wait and then say nothing at all.
#[derive(Debug, Default)]
pub struct KeyProbe {
    active: AtomicBool,
    held: AtomicBool,
    presses: AtomicU32,
}

impl KeyProbe {
    fn begin(&self) {
        self.held.store(false, Ordering::SeqCst);
        self.presses.store(0, Ordering::SeqCst);
        self.active.store(true, Ordering::SeqCst);
    }

    fn end(&self) {
        self.active.store(false, Ordering::SeqCst);
        self.held.store(false, Ordering::SeqCst);
    }

    fn is_active(&self) -> bool {
        self.active.load(Ordering::SeqCst)
    }

    fn press(&self) {
        self.held.store(true, Ordering::SeqCst);
        self.presses.fetch_add(1, Ordering::SeqCst);
    }

    fn release(&self) {
        self.held.store(false, Ordering::SeqCst);
    }

    pub fn is_held(&self) -> bool {
        self.held.load(Ordering::SeqCst)
    }

    pub fn presses(&self) -> u32 {
        self.presses.load(Ordering::SeqCst)
    }
}

/// Shared with the rest of the app. Plain atomics, because the hook callback may not wait.
#[derive(Default)]
pub struct HookControl {
    cancel_armed: AtomicBool,
    reset_requested: AtomicBool,
    latch_requested: AtomicBool,
    input_stamp: AtomicU64,
    thread_id: AtomicU32,
    probe: KeyProbe,
    /// `Hotkey::encoded`, or 0 for the default.
    hotkey: AtomicU32,
    /// `Hotkey::encoded` of the key for talking to an assistant, or 0 for none.
    assistant_key: AtomicU32,
    /// One bit per digit that has a transform on it.
    transform_digits: AtomicU32,
    meeting_key: AtomicBool,
    /// The keys after P and L write ö ğ ş ç, the key left of 1 writes ʼ (`alphabet`).
    new_alphabet: AtomicBool,
    capturing: AtomicBool,
    /// `Hotkey::encoded` of the key or side button pressed while capturing, or 0.
    captured: AtomicU32,
    /// Keys that went to the app in front, and clicks while `watching_clicks`.
    touched: AtomicU64,
    clicked: AtomicU64,
    watching_clicks: AtomicBool,
}

impl HookControl {
    /// Any other Win+Alt+digit stays with Windows.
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
        Hotkey::decoded(self.hotkey.load(Ordering::SeqCst))
    }

    /// Takes effect at once, also for a key already being tried out.
    pub fn set_hotkey(&self, hotkey: Hotkey) {
        self.hotkey.store(hotkey.encoded(), Ordering::SeqCst);
        self.reset_gesture();
        self.go_first();
    }

    /// `None` leaves the key to whatever window has it. The dictation key stays the dictation key.
    pub fn set_assistant_key(&self, key: Option<Hotkey>) {
        self.assistant_key.store(key.map_or(0, Hotkey::encoded), Ordering::SeqCst);
        self.reset_gesture();
        self.go_first();
    }

    fn key(&self, job: Job) -> Option<Hotkey> {
        match job {
            Job::Dictate => Some(self.hotkey()),
            Job::Assistant => match self.assistant_key.load(Ordering::SeqCst) {
                0 => None,
                code => Some(Hotkey::decoded(code)).filter(|key| *key != self.hotkey()),
            },
        }
    }

    /// What a press of this is for, if it is one of ours.
    fn job_of(&self, pressed: Hotkey) -> Option<Job> {
        Job::ALL.into_iter().find(|job| self.key(*job) == Some(pressed))
    }

    /// From here on the key belongs to the test: nothing dictates and a tap toggles nothing.
    pub fn start_key_test(&self) {
        self.probe.begin();
        // Whatever the gesture was in the middle of has nothing to do with what comes next.
        self.reset_gesture();
        self.go_first();
    }

    pub fn stop_key_test(&self) {
        self.probe.end();
    }

    pub fn key_test(&self) -> &KeyProbe {
        &self.probe
    }

    /// Hooks installed later hear a key first, so anything that started after us can keep it from us.
    pub fn go_first(&self) {
        let thread = self.thread_id.load(Ordering::SeqCst);
        if thread != 0 {
            let _ = unsafe { PostThreadMessageW(thread, REINSTALL_MESSAGE, WPARAM(0), LPARAM(0)) };
        }
    }

    /// While armed, Esc belongs to us rather than to the focused app.
    pub fn set_cancel_armed(&self, armed: bool) {
        self.cancel_armed.store(armed, Ordering::SeqCst);
    }

    /// The session ended without the key being involved, so the gesture must start over.
    pub fn reset_gesture(&self) {
        self.reset_requested.store(true, Ordering::SeqCst);
    }

    /// A session began with a click on the bar, so the next press of the key has to end it.
    pub fn latch_gesture(&self) {
        self.latch_requested.store(true, Ordering::SeqCst);
    }

    /// Changes whenever the user presses a key anywhere.
    pub fn input_stamp(&self) -> u64 {
        self.input_stamp.load(Ordering::SeqCst)
    }

    /// Whether `touches` can be relied on. Here they always can.
    pub fn sees_touches(&self) -> bool {
        true
    }

    /// Keys the person has pressed in other apps so far, and clicks while they are watched.
    pub fn touches(&self) -> (u64, u64) {
        (self.touched.load(Ordering::SeqCst), self.clicked.load(Ordering::SeqCst))
    }

    pub fn watch_clicks(&self, on: bool) {
        let thread = self.thread_id.load(Ordering::SeqCst);
        if self.watching_clicks.swap(on, Ordering::SeqCst) != on && thread != 0 {
            let _ = unsafe { PostThreadMessageW(thread, MOUSE_MESSAGE, WPARAM(0), LPARAM(0)) };
        }
    }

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

/// What a key is held for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Job {
    Dictate,
    Assistant,
}

impl Job {
    const ALL: [Job; 2] = [Job::Dictate, Job::Assistant];
}

/// One of the keys that are held to speak.
struct Held {
    gesture: Gesture,
    is_down: bool,
    /// Pressed while something was being said with the other key: this press starts nothing.
    aside: bool,
    /// How its latest press came in, to send it on if it turns out to be a shortcut.
    stroke: Stroke,
}

impl Held {
    fn new(gesture: Gesture) -> Self {
        Self { gesture, is_down: false, aside: false, stroke: Stroke::default() }
    }

    /// In the order of `Job::ALL`.
    fn both() -> [Self; 2] {
        [Self::new(Gesture::default()), Self::new(Gesture::only_held())]
    }
}

struct HookState {
    keys: [Held; 2],
    started: Instant,
    on_event: OnEvent,
    control: Arc<HookControl>,
    timer: usize,
    watchdog_timer: usize,
    hook: HHOOK,
    mouse_hook: Option<HHOOK>,
    last_event_ms: u64,
    /// A key whose press we swallowed: its release must go the same way.
    swallowed_key: Option<u32>,
    /// Presses held back while deciding, to be sent on once the hook has let go of its state.
    pending_presses: Option<[Stroke; 2]>,
    /// A letter of the new alphabet to type once the hook has let go of its state.
    pending_letter: Option<char>,
    /// One bit per key the new alphabet took the press of (`alphabet_slot`): its release goes too.
    alphabet_down: u8,
}

impl HookState {
    fn held(&mut self, job: Job) -> &mut Held {
        &mut self.keys[job as usize]
    }

    /// Whether something is being said with another key than this one.
    fn is_speaking_elsewhere(&mut self, job: Job) -> bool {
        Job::ALL.into_iter().any(|other| other != job && self.held(other).gesture.is_in_use())
    }
}

thread_local! {
    static STATE: RefCell<Option<HookState>> = const { RefCell::new(None) };
}

/// Returns true if the plain tap must be replayed. That happens after the state is released,
/// because `SendInput` from this thread can re-enter the callback.
fn deliver(state: &mut HookState, job: Job, action: Option<GestureAction>) -> bool {
    let replay = match action {
        Some(GestureAction::Tap) => true,
        Some(action) => {
            (state.on_event)(match job {
                Job::Dictate => HookEvent::Gesture(action),
                Job::Assistant => HookEvent::Assistant(action),
            });
            false
        }
        None => false,
    };
    // After the action, so a start takes the primed microphone over before it would be let go.
    if let Some(primed) = state.held(job).gesture.take_prime_change() {
        (state.on_event)(HookEvent::Prime(primed));
    }
    update_timer(state);
    replay
}

fn update_timer(state: &mut HookState) {
    let needed = state.keys.iter().any(|held| held.gesture.needs_tick());
    if needed && state.timer == 0 {
        state.timer = unsafe { SetTimer(None, 0, TICK_MS, None) };
    } else if !needed && state.timer != 0 {
        let _ = unsafe { KillTimer(None, state.timer) };
        state.timer = 0;
    }
}

fn is_held(key: windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(i32::from(key.0)) < 0 }
}

/// A press or release of a key that is held to speak, from whichever device it is on.
fn on_hotkey(state: &mut HookState, job: Job, now: u64, is_press: bool, is_release: bool) -> (bool, Option<Hotkey>) {
    if state.control.probe.is_active() {
        if job != Job::Dictate {
            return (false, None);
        }
        if is_press && !state.held(job).is_down {
            state.held(job).is_down = true;
            state.control.probe.press();
        } else if is_release {
            state.held(job).is_down = false;
            state.control.probe.release();
        }
        return (true, None);
    }
    // One thing is said at a time. Heard as a start of its own, this press would have both keys start over,
    // and letting the first one go would no longer end what is being said with it.
    if is_press && !state.held(job).is_down && state.is_speaking_elsewhere(job) {
        state.held(job).is_down = true;
        state.held(job).aside = true;
    }
    if state.held(job).aside {
        if is_release {
            state.held(job).is_down = false;
            state.held(job).aside = false;
        }
        // Ctrl does nothing by itself and may be meant for a shortcut. Any other key would do its own job.
        let is_modifier = matches!(state.control.key(job), Some(Hotkey::Key(code)) if is_silent(code));
        return (!is_modifier, None);
    }
    if state.held(job).gesture.is_combo() {
        // Part of a shortcut: the press went on to Windows, so its repeats and release go too.
        if is_release {
            state.held(job).is_down = false;
            let _ = state.held(job).gesture.on_up(now);
            update_timer(state);
        }
        return (false, None);
    }
    let mut replay = false;
    if is_press {
        // Windows repeats key-down while a key is held.
        if !state.held(job).is_down {
            state.held(job).is_down = true;
            let action = state.held(job).gesture.on_down(now);
            replay = deliver(state, job, action);
        }
    } else if is_release {
        state.held(job).is_down = false;
        let action = state.held(job).gesture.on_up(now);
        replay = deliver(state, job, action);
    }
    // Swallowed: the key's own job only happens if the gesture decides it was a tap.
    (true, state.control.key(job).filter(|_| replay))
}

/// The digit of a number-row key, if it has a transform on it.
fn transform_digit(vk: u32, digits: u32) -> Option<u8> {
    let digit = vk.checked_sub(0x30).filter(|digit| (1..=9).contains(digit))?;
    (digits & (1 << digit) != 0).then_some(digit as u8)
}

/// What to do with one event: swallow it, and which tap to replay afterwards.
fn begin_event(state: &mut HookState) -> u64 {
    let now = state.started.elapsed().as_millis() as u64;
    state.last_event_ms = now;
    if state.control.reset_requested.swap(false, Ordering::SeqCst) {
        state.keys.iter_mut().for_each(|held| held.gesture.reset());
        // A key still physically down must not count as a new press when it repeats.
        update_timer(state);
    }
    if state.control.latch_requested.swap(false, Ordering::SeqCst) {
        state.held(Job::Dictate).gesture.latch_hands_free();
    }
    now
}

fn on_key(state: &mut HookState, stroke: Stroke, is_press: bool, is_release: bool) -> (bool, Option<Hotkey>) {
    let vk = stroke.vk;
    let now = begin_event(state);
    if is_press {
        state.control.input_stamp.fetch_add(1, Ordering::SeqCst);
    }

    if is_release && state.swallowed_key == Some(vk) {
        state.swallowed_key = None;
        return (true, None);
    }
    if is_press && state.control.capture(vk) {
        state.swallowed_key = Some(vk);
        return (true, None);
    }

    if let Some(job) = state.control.job_of(Hotkey::Key(vk)) {
        if is_press && !state.held(job).is_down {
            state.held(job).stroke = stroke;
        }
        return on_hotkey(state, job, now, is_press, is_release);
    }
    // While the key is being tried out, nothing here is meant for a dictation.
    if is_press && !state.control.probe.is_active() {
        if let Some(digit) = transform_digit(vk, state.control.transform_digits.load(Ordering::SeqCst))
            && is_held(VK_MENU)
            && (is_held(VK_LWIN) || is_held(VK_RWIN))
        {
            (state.on_event)(HookEvent::Transform(digit));
            state.swallowed_key = Some(vk);
            return (true, Some(Hotkey::Key(MASK_KEY)));
        }
        let event = if vk == u32::from(VK_ESCAPE.0) && state.control.cancel_armed.load(Ordering::SeqCst) {
            Some(HookEvent::Cancel)
        } else if is_held(VK_MENU) && is_held(VK_SHIFT) && vk == u32::from(VK_Z.0) {
            Some(HookEvent::InsertLast)
        } else if is_held(VK_MENU) && is_held(VK_SHIFT) && vk == u32::from(VK_X.0) {
            Some(HookEvent::CopyLast)
        } else if is_held(VK_MENU) && is_held(VK_SHIFT) && vk == u32::from(VK_K.0) && state.control.meeting_key.load(Ordering::SeqCst) {
            Some(HookEvent::Meeting)
        } else {
            None
        };
        if let Some(event) = event {
            // Held down it repeats, and would end the meeting it has just begun.
            if event == HookEvent::Meeting && state.swallowed_key == Some(vk) {
                return (true, None);
            }
            (state.on_event)(event);
            state.swallowed_key = Some(vk);
            return (true, None);
        }
        // Another key with one of ours down, like Right Ctrl+C: it was meant as a shortcut.
        // Both presses are held back here and sent on in their order, so the shortcut still works.
        for job in Job::ALL {
            if state.held(job).is_down
                && matches!(state.control.key(job), Some(Hotkey::Key(_)))
                && let Some(action) = state.held(job).gesture.on_other_key(now)
            {
                deliver(state, job, Some(action));
                state.pending_presses = Some([state.held(job).stroke, stroke]);
                return (true, None);
            }
        }
    }
    if let Some(decided) = on_alphabet_key(state, vk, is_press, is_release) {
        return decided;
    }
    (false, None)
}

/// The keys the new alphabet takes over, by their US virtual-key codes: `[ ] ; ' \``.
fn alphabet_slot(vk: u32) -> Option<u8> {
    match vk {
        0xDB => Some(0),
        0xDD => Some(1),
        0xBA => Some(2),
        0xDE => Some(3),
        0xC0 => Some(4),
        _ => None,
    }
}

/// What the key writes with the new alphabet on, or `None` to leave it to the app. Shortcuts with
/// Ctrl, Left Alt or Win stay shortcuts; Right Alt gives the old symbol back.
fn alphabet_letter(vk: u32) -> Option<char> {
    if is_held(VK_LWIN) || is_held(VK_RWIN) || is_held(VK_LMENU) {
        return None;
    }
    let right_alt = is_held(VK_RMENU);
    if is_held(VK_CONTROL) && !right_alt {
        return None;
    }
    // What the focused window's own layout writes on this key: on a Russian one it is a letter.
    let base = unsafe {
        let thread = GetWindowThreadProcessId(GetForegroundWindow(), None);
        let layout = GetKeyboardLayout(thread);
        char::from_u32(MapVirtualKeyExW(vk, MAPVK_VK_TO_CHAR, Some(layout)) & 0xFFFF)?
    };
    let shift = is_held(VK_SHIFT);
    if right_alt {
        return crate::alphabet::original(base, shift);
    }
    let caps = unsafe { GetKeyState(i32::from(VK_CAPITAL.0)) } & 1 != 0;
    crate::alphabet::original(base, false)?;
    crate::alphabet::new_letter(base, shift != caps)
}

fn on_alphabet_key(state: &mut HookState, vk: u32, is_press: bool, is_release: bool) -> Option<(bool, Option<Hotkey>)> {
    let bit = 1u8 << alphabet_slot(vk)?;
    if is_release && state.alphabet_down & bit != 0 {
        state.alphabet_down &= !bit;
        return Some((true, None));
    }
    if !is_press || !state.control.new_alphabet() || state.control.probe.is_active() {
        return None;
    }
    let letter = alphabet_letter(vk)?;
    state.alphabet_down |= bit;
    state.pending_letter = Some(letter);
    Some((true, None))
}

fn on_mouse_button(state: &mut HookState, side: MouseSide, is_press: bool) -> (bool, Option<Hotkey>) {
    // Only heard while a side button is held to speak, which is when the page cannot see it itself.
    let code = Hotkey::Mouse(side).encoded();
    if !is_press && state.swallowed_key == Some(code) {
        state.swallowed_key = None;
        return (true, None);
    }
    if is_press && state.control.capture(code) {
        state.swallowed_key = Some(code);
        return (true, None);
    }
    let Some(job) = state.control.job_of(Hotkey::Mouse(side)) else { return (false, None) };
    let now = begin_event(state);
    if is_press {
        state.control.input_stamp.fetch_add(1, Ordering::SeqCst);
    }
    on_hotkey(state, job, now, is_press, !is_press)
}

fn replay_tap(hotkey: Hotkey) {
    let _ = match hotkey {
        Hotkey::Key(code) => tap_key(code),
        Hotkey::Mouse(side) => tap_mouse(side),
    };
}

unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: for HC_ACTION, Windows guarantees lparam points to a KBDLLHOOKSTRUCT.
        let info = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        if info.dwExtraInfo != INJECTED_MARKER {
            let message = wparam.0 as u32;
            let is_press = message == WM_KEYDOWN || message == WM_SYSKEYDOWN;
            let is_release = message == WM_KEYUP || message == WM_SYSKEYUP;
            // try_borrow: a key event can arrive inside our own SendInput. Dropping one gesture
            // beats panicking across this FFI boundary, which would take the whole app down.
            // Bit 0 of the flags: an extended key, like Right Ctrl or the arrows.
            let stroke = Stroke { vk: info.vkCode, scan: info.scanCode, extended: info.flags.0 & 1 != 0 };
            let decided = STATE.with(|cell| {
                cell.try_borrow_mut().ok().and_then(|mut slot| {
                    slot.as_mut().map(|state| {
                        let (swallow, replay) = on_key(state, stroke, is_press, is_release);
                        (swallow, replay, state.pending_presses.take(), state.pending_letter.take())
                    })
                })
            });
            if let Some((swallow, replay, presses, letter)) = decided {
                if is_press && !is_silent(info.vkCode) && (!swallow || presses.is_some() || letter.is_some()) {
                    note(|control| &control.touched);
                }
                if let Some(letter) = letter {
                    let _ = type_char(letter);
                }
                if let Some(hotkey) = replay {
                    replay_tap(hotkey);
                }
                if let Some(presses) = presses {
                    let _ = press_keys(&presses);
                }
                if swallow {
                    return LRESULT(1);
                }
            }
        }
    }
    // SAFETY: forwarding the unmodified arguments we were given.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// Changes nothing in the app in front until another key comes with it.
fn is_silent(vk: u32) -> bool {
    [VK_SHIFT, VK_LSHIFT, VK_RSHIFT, VK_CONTROL, VK_LCONTROL, VK_RCONTROL].iter().any(|key| u32::from(key.0) == vk)
}

fn note(counter: impl Fn(&HookControl) -> &AtomicU64) {
    STATE.with(|cell| {
        if let Ok(slot) = cell.try_borrow()
            && let Some(state) = slot.as_ref()
        {
            counter(&state.control).fetch_add(1, Ordering::SeqCst);
        }
    });
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let message = wparam.0 as u32;
    if code == HC_ACTION as i32 && matches!(message, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN) {
        note(|control| &control.clicked);
    }
    if code == HC_ACTION as i32 && (message == WM_XBUTTONDOWN || message == WM_XBUTTONUP) {
        // SAFETY: for HC_ACTION, Windows guarantees lparam points to an MSLLHOOKSTRUCT.
        let info = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
        // The high word says which side button it was.
        let side = match info.mouseData >> 16 {
            1 => Some(MouseSide::X1),
            2 => Some(MouseSide::X2),
            _ => None,
        };
        if let Some(side) = side
            && info.dwExtraInfo != INJECTED_MARKER
        {
            let decided = STATE.with(|cell| {
                cell.try_borrow_mut()
                    .ok()
                    .and_then(|mut slot| slot.as_mut().map(|state| on_mouse_button(state, side, message == WM_XBUTTONDOWN)))
            });
            if let Some((swallow, replay)) = decided {
                if let Some(hotkey) = replay {
                    replay_tap(hotkey);
                }
                if swallow {
                    return LRESULT(1);
                }
            }
        }
    }
    // SAFETY: forwarding the unmodified arguments we were given.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// Running hook. Dropping it stops the thread and removes the hook.
pub struct KeyboardHook {
    thread_id: u32,
    thread: Option<std::thread::JoinHandle<()>>,
    control: Arc<HookControl>,
}

impl KeyboardHook {
    pub fn start(on_event: impl Fn(HookEvent) + Send + 'static) -> windows::core::Result<Self> {
        let control = Arc::new(HookControl::default());
        let shared = control.clone();
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let on_event: OnEvent = Box::new(on_event);
        let thread = std::thread::Builder::new()
            .name("yozma-hook".into())
            .spawn(move || run_hook_thread(on_event, shared, ready_tx))
            .expect("spawning the hook thread");
        let thread_id = ready_rx.recv().unwrap_or_else(|_| Err(windows::core::Error::from_thread()))?;
        Ok(Self { thread_id, thread: Some(thread), control })
    }

    pub fn control(&self) -> Arc<HookControl> {
        self.control.clone()
    }
}

fn install() -> windows::core::Result<HHOOK> {
    let module = unsafe { GetModuleHandleW(None)? };
    unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), Some(HINSTANCE(module.0)), 0) }
}

fn install_mouse() -> windows::core::Result<HHOOK> {
    let module = unsafe { GetModuleHandleW(None)? };
    unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), Some(HINSTANCE(module.0)), 0) }
}

fn run_hook_thread(on_event: OnEvent, control: Arc<HookControl>, ready: std::sync::mpsc::Sender<windows::core::Result<u32>>) {
    let hook = match install() {
        Ok(hook) => hook,
        Err(error) => {
            let _ = ready.send(Err(error));
            return;
        }
    };

    let watchdog_timer = unsafe { SetTimer(None, 0, WATCHDOG_MS, None) };
    control.thread_id.store(unsafe { GetCurrentThreadId() }, Ordering::SeqCst);
    STATE.with_borrow_mut(|slot| {
        *slot = Some(HookState {
            keys: Held::both(),
            started: Instant::now(),
            on_event,
            control,
            timer: 0,
            watchdog_timer,
            hook,
            mouse_hook: None,
            last_event_ms: 0,
            swallowed_key: None,
            pending_presses: None,
            pending_letter: None,
            alphabet_down: 0,
        });
    });
    let _ = ready.send(Ok(unsafe { GetCurrentThreadId() }));

    let mut message = MSG::default();
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.as_bool() {
        if message.message == WM_TIMER {
            on_timer(message.wParam.0);
        } else if message.message == REINSTALL_MESSAGE {
            STATE.with_borrow_mut(|slot| {
                if let Some(state) = slot {
                    reinstall(state);
                }
            });
        } else if message.message == MOUSE_MESSAGE {
            STATE.with_borrow_mut(|slot| {
                if let Some(state) = slot {
                    reinstall_mouse(state);
                }
            });
        }
        unsafe {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }

    STATE.with_borrow_mut(|slot| {
        if let Some(state) = slot.take() {
            let _ = unsafe { UnhookWindowsHookEx(state.hook) };
            if let Some(mouse) = state.mouse_hook {
                let _ = unsafe { UnhookWindowsHookEx(mouse) };
            }
        }
    });
}

fn reinstall(state: &mut HookState) {
    if let Ok(fresh) = install() {
        let _ = unsafe { UnhookWindowsHookEx(state.hook) };
        state.hook = fresh;
    }
    reinstall_mouse(state);
}

fn reinstall_mouse(state: &mut HookState) {
    if let Some(mouse) = state.mouse_hook.take() {
        let _ = unsafe { UnhookWindowsHookEx(mouse) };
    }
    let on_mouse = Job::ALL.into_iter().any(|job| matches!(state.control.key(job), Some(Hotkey::Mouse(_))));
    if on_mouse || state.control.watching_clicks.load(Ordering::SeqCst) {
        state.mouse_hook = install_mouse().ok();
    }
}

fn on_timer(timer: usize) {
    let replays = STATE.with_borrow_mut(|slot| {
        let Some(state) = slot else { return [None; 2] };
        let now = state.started.elapsed().as_millis() as u64;
        if timer == state.watchdog_timer {
            if now.saturating_sub(state.last_event_ms) >= QUIET_BEFORE_REINSTALL_MS {
                reinstall(state);
                state.last_event_ms = now;
            }
            return [None; 2];
        }
        Job::ALL.map(|job| {
            let action = state.held(job).gesture.on_tick(now);
            deliver(state, job, action).then(|| state.control.key(job)).flatten()
        })
    });
    replays.into_iter().flatten().for_each(replay_tap);
}

impl Drop for KeyboardHook {
    fn drop(&mut self) {
        let _ = unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0)) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    const CAPS: u32 = CAPS_LOCK;

    type Heard = Arc<Mutex<Vec<HookEvent>>>;

    fn hook_state() -> (HookState, Arc<HookControl>, Heard) {
        let control = Arc::new(HookControl::default());
        let heard: Heard = Arc::default();
        let listener = heard.clone();
        let state = HookState {
            keys: Held::both(),
            started: Instant::now(),
            on_event: Box::new(move |event| listener.lock().unwrap().push(event)),
            control: control.clone(),
            timer: 0,
            watchdog_timer: 0,
            hook: HHOOK::default(),
            mouse_hook: None,
            last_event_ms: 0,
            swallowed_key: None,
            pending_presses: None,
            pending_letter: None,
            alphabet_down: 0,
        };
        (state, control, heard)
    }

    fn down(state: &mut HookState, vk: u32) -> (bool, Option<Hotkey>) {
        on_key(state, Stroke { vk, scan: vk + 1000, extended: false }, true, false)
    }

    fn up(state: &mut HookState, vk: u32) -> (bool, Option<Hotkey>) {
        on_key(state, Stroke { vk, scan: vk + 1000, extended: false }, false, true)
    }

    fn dictation(state: &mut HookState) -> &mut Gesture {
        &mut state.held(Job::Dictate).gesture
    }

    const RIGHT_CTRL: u32 = 163;
    const KEY_C: u32 = 0x43;

    /// Held for a moment longer than a tap.
    fn hold(state: &mut HookState, job: Job, vk: u32) {
        down(state, vk);
        let later = state.started.elapsed().as_millis() as u64 + 300;
        let started = state.held(job).gesture.on_tick(later);
        deliver(state, job, started);
    }

    #[test]
    fn the_other_key_talks_to_an_assistant_beside_the_dictation_key() {
        let (mut state, control, heard) = hook_state();
        assert_eq!(down(&mut state, RIGHT_CTRL), (false, None), "off until it is turned on");
        up(&mut state, RIGHT_CTRL);

        control.set_assistant_key(Some(Hotkey::Key(RIGHT_CTRL)));
        hold(&mut state, Job::Assistant, RIGHT_CTRL);
        assert_eq!(up(&mut state, RIGHT_CTRL), (true, None));
        hold(&mut state, Job::Dictate, CAPS);
        up(&mut state, CAPS);
        let gestures: Vec<_> = heard.lock().unwrap().iter().copied().filter(|event| !matches!(event, HookEvent::Prime(_))).collect();
        assert_eq!(
            gestures,
            [
                HookEvent::Assistant(GestureAction::StartPushToTalk),
                HookEvent::Assistant(GestureAction::StopPushToTalk),
                HookEvent::Gesture(GestureAction::StartPushToTalk),
                HookEvent::Gesture(GestureAction::StopPushToTalk),
            ]
        );

        control.set_assistant_key(None);
        assert_eq!(down(&mut state, RIGHT_CTRL), (false, None), "and off again");
    }

    #[test]
    fn the_other_key_is_still_good_for_shortcuts_and_a_tap() {
        let (mut state, control, heard) = hook_state();
        control.set_assistant_key(Some(Hotkey::Key(RIGHT_CTRL)));
        down(&mut state, RIGHT_CTRL);
        assert_eq!(down(&mut state, KEY_C), (true, None));
        assert_eq!(state.pending_presses.take().map(|presses| presses.map(|stroke| stroke.vk)), Some([RIGHT_CTRL, KEY_C]));
        assert_eq!(up(&mut state, KEY_C), (false, None));
        assert_eq!(up(&mut state, RIGHT_CTRL), (false, None));
        assert_eq!(*heard.lock().unwrap(), [HookEvent::Assistant(GestureAction::Combo)]);

        down(&mut state, RIGHT_CTRL);
        assert_eq!(up(&mut state, RIGHT_CTRL), (true, Some(Hotkey::Key(RIGHT_CTRL))), "given back at once");
    }

    /// Whether a press or release was kept from the window in front, and which tap to replay.
    type Kept = (bool, Option<Hotkey>);

    /// Both held at once, with the engine answering a second start as it does: busy, and both start over.
    fn hold_both(first: (Job, u32), second: (Job, u32)) -> (Vec<HookEvent>, Kept, Kept) {
        let (mut state, control, heard) = hook_state();
        control.set_assistant_key(Some(Hotkey::Key(RIGHT_CTRL)));
        hold(&mut state, first.0, first.1);
        let pressed = down(&mut state, second.1);
        let later = state.started.elapsed().as_millis() as u64 + 300;
        let started = state.held(second.0).gesture.on_tick(later);
        deliver(&mut state, second.0, started);
        if started.is_some() {
            control.reset_gesture();
        }
        let released = up(&mut state, second.1);
        up(&mut state, first.1);
        let events = heard.lock().unwrap().iter().copied().filter(|event| !matches!(event, HookEvent::Prime(_))).collect();
        (events, pressed, released)
    }

    #[test]
    fn the_dictation_key_pressed_while_an_assistant_listens_changes_nothing() {
        let (events, pressed, released) = hold_both((Job::Assistant, RIGHT_CTRL), (Job::Dictate, CAPS));
        let whole = [HookEvent::Assistant(GestureAction::StartPushToTalk), HookEvent::Assistant(GestureAction::StopPushToTalk)];
        assert_eq!(events, whole, "letting the first one go still ends it");
        assert_eq!((pressed, released), ((true, None), (true, None)), "and no capitals either");
    }

    #[test]
    fn the_assistants_key_pressed_during_a_dictation_changes_nothing() {
        let (events, pressed, released) = hold_both((Job::Dictate, CAPS), (Job::Assistant, RIGHT_CTRL));
        let whole = [HookEvent::Gesture(GestureAction::StartPushToTalk), HookEvent::Gesture(GestureAction::StopPushToTalk)];
        assert_eq!(events, whole);
        assert_eq!((pressed, released), ((false, None), (false, None)), "Ctrl stays Ctrl for the window in front");
    }

    #[test]
    fn hands_free_goes_on_when_the_other_key_is_pressed() {
        let (mut state, control, heard) = hook_state();
        control.set_assistant_key(Some(Hotkey::Key(RIGHT_CTRL)));
        control.latch_gesture();
        assert_eq!(down(&mut state, RIGHT_CTRL), (false, None));
        assert_eq!(down(&mut state, KEY_C), (false, None), "Right Ctrl+C copies as ever");
        up(&mut state, KEY_C);
        up(&mut state, RIGHT_CTRL);
        assert!(heard.lock().unwrap().is_empty());
        down(&mut state, CAPS);
        assert_eq!(*heard.lock().unwrap(), [HookEvent::Gesture(GestureAction::StopHandsFree)]);
        up(&mut state, CAPS);
        assert_eq!(down(&mut state, RIGHT_CTRL), (true, None), "free again, it is the assistant's key");
    }

    #[test]
    fn the_same_key_for_both_dictates() {
        let (mut state, control, _heard) = hook_state();
        control.set_hotkey(Hotkey::Key(RIGHT_CTRL));
        control.set_assistant_key(Some(Hotkey::Key(RIGHT_CTRL)));
        down(&mut state, RIGHT_CTRL);
        assert!(dictation(&mut state).needs_tick());
        assert!(!state.held(Job::Assistant).gesture.needs_tick());
    }

    #[test]
    fn right_ctrl_with_another_key_is_still_a_shortcut() {
        let (mut state, control, heard) = hook_state();
        control.set_hotkey(Hotkey::Key(RIGHT_CTRL));
        assert_eq!(down(&mut state, RIGHT_CTRL), (true, None), "held back until it is clear what it is");
        assert_eq!(down(&mut state, KEY_C), (true, None));
        let presses = state.pending_presses.take().expect("both presses go on to Windows");
        assert_eq!(presses.map(|stroke| stroke.vk), [RIGHT_CTRL, KEY_C], "in the order they came");
        assert_eq!(presses[0].scan, RIGHT_CTRL + 1000, "exactly as the keyboard sent them");
        assert_eq!(down(&mut state, RIGHT_CTRL), (false, None), "its repeats now go through");
        assert_eq!(up(&mut state, KEY_C), (false, None));
        assert_eq!(up(&mut state, RIGHT_CTRL), (false, None), "and so does its release");
        assert_eq!(*heard.lock().unwrap(), [HookEvent::Gesture(GestureAction::Combo)], "no dictation began");
        assert!(state.pending_presses.is_none());
    }

    #[test]
    fn a_shortcut_just_after_push_to_talk_began_drops_that_dictation() {
        let (mut state, control, heard) = hook_state();
        control.set_hotkey(Hotkey::Key(RIGHT_CTRL));
        down(&mut state, RIGHT_CTRL);
        let started = dictation(&mut state).on_tick(300);
        deliver(&mut state, Job::Dictate, started);
        down(&mut state, KEY_C);
        assert!(state.pending_presses.take().is_some());
        assert_eq!(
            *heard.lock().unwrap(),
            [HookEvent::Gesture(GestureAction::StartPushToTalk), HookEvent::Gesture(GestureAction::AbandonPushToTalk)]
        );
        assert_eq!(up(&mut state, RIGHT_CTRL), (false, None));
    }

    #[test]
    fn keys_pressed_after_the_dictation_key_was_let_go_are_plain_typing() {
        let (mut state, control, heard) = hook_state();
        control.set_hotkey(Hotkey::Key(RIGHT_CTRL));
        down(&mut state, RIGHT_CTRL);
        up(&mut state, RIGHT_CTRL);
        assert_eq!(down(&mut state, KEY_C), (false, None));
        assert!(state.pending_presses.is_none());
        assert!(heard.lock().unwrap().is_empty());
    }

    #[test]
    fn choosing_a_key_takes_one_press_and_lets_nothing_through() {
        let (mut state, control, heard) = hook_state();
        control.start_capture();
        assert_eq!(control.take_capture(), None);
        assert_eq!(down(&mut state, CAPS), (true, None), "even the current key only gets noted");
        assert_eq!(up(&mut state, CAPS), (true, None));
        assert_eq!(control.take_capture(), Some(CAPS));
        assert_eq!(control.take_capture(), None, "once");
        assert!(heard.lock().unwrap().is_empty(), "no dictation, no tap");
        assert_eq!(down(&mut state, KEY_C), (false, None), "after that, keys are keys again");
    }

    #[test]
    fn a_side_button_can_be_chosen_while_one_dictates() {
        let (mut state, control, _heard) = hook_state();
        control.set_hotkey(Hotkey::Mouse(MouseSide::X1));
        control.start_capture();
        assert_eq!(on_mouse_button(&mut state, MouseSide::X2, true), (true, None));
        assert_eq!(on_mouse_button(&mut state, MouseSide::X2, false), (true, None));
        assert_eq!(control.take_capture(), Some(MOUSE_X2));
    }

    #[test]
    fn while_the_key_is_tried_out_other_keys_make_no_shortcut() {
        let (mut state, control, _heard) = hook_state();
        control.set_hotkey(Hotkey::Key(RIGHT_CTRL));
        control.start_key_test();
        down(&mut state, RIGHT_CTRL);
        assert_eq!(down(&mut state, KEY_C), (false, None));
        assert!(state.pending_presses.is_none());
    }

    #[test]
    fn a_digit_is_ours_only_when_a_transform_is_on_it() {
        assert_eq!(transform_digit(0x31, 0b10), Some(1));
        assert_eq!(transform_digit(0x39, 1 << 9), Some(9));
        assert_eq!(transform_digit(0x32, 0b10), None, "stays with Windows");
        assert_eq!(transform_digit(0x30, u32::MAX), None, "nothing is on zero");
        assert_eq!(transform_digit(0x41, u32::MAX), None, "a letter is not a digit");
        assert_eq!(transform_digit(0x10, u32::MAX), None);
    }

    #[test]
    fn a_short_press_answers_at_once_and_goes_no_further() {
        let (mut state, control, heard) = hook_state();
        control.start_key_test();

        assert_eq!(down(&mut state, CAPS), (true, None), "swallowed, and nothing to replay");
        assert!(control.key_test().is_held());
        assert_eq!(control.key_test().presses(), 1, "counted at the press, not after 250 ms");

        assert_eq!(up(&mut state, CAPS), (true, None), "no capitals from trying the key out");
        assert!(!control.key_test().is_held());
        assert_eq!(control.key_test().presses(), 1);
        assert!(heard.lock().unwrap().is_empty(), "nothing reaches the engine");
        assert!(!dictation(&mut state).needs_tick(), "and no gesture is left waiting");
    }

    #[test]
    fn a_held_key_repeating_is_one_press() {
        let (mut state, control, _) = hook_state();
        control.start_key_test();
        down(&mut state, CAPS);
        down(&mut state, CAPS);
        down(&mut state, CAPS);
        assert_eq!(control.key_test().presses(), 1);
    }

    #[test]
    fn switched_off_the_key_goes_to_the_gesture_as_usual() {
        let (mut state, control, _) = hook_state();
        assert_eq!(down(&mut state, CAPS), (true, None));
        assert!(dictation(&mut state).needs_tick(), "waiting to tell a hold from a tap");
        assert_eq!(control.key_test().presses(), 0);
    }

    #[test]
    fn starting_again_counts_afresh_and_stopping_leaves_no_light_on() {
        let (mut state, control, _) = hook_state();
        control.start_key_test();
        down(&mut state, CAPS);
        control.stop_key_test();
        assert!(!control.key_test().is_held(), "a key still down when the test ends is not left lit");

        up(&mut state, CAPS);
        control.start_key_test();
        assert_eq!(control.key_test().presses(), 0);
    }

    #[test]
    fn after_the_test_the_key_dictates_from_a_clean_start() {
        let (mut state, control, _) = hook_state();
        // Down just as the test starts: the gesture must not stay in the middle of that press.
        down(&mut state, CAPS);
        control.start_key_test();
        up(&mut state, CAPS);
        control.stop_key_test();

        down(&mut state, CAPS);
        assert!(dictation(&mut state).needs_tick(), "a new press, seen as new");
    }

    #[test]
    fn other_keys_pass_through_the_test_untouched() {
        let (mut state, control, heard) = hook_state();
        control.start_key_test();
        control.set_cancel_armed(true);
        assert_eq!(down(&mut state, u32::from(VK_ESCAPE.0)), (false, None));
        assert!(heard.lock().unwrap().is_empty());
    }

    #[test]
    fn caps_lock_is_the_key_until_someone_chooses_another() {
        let (mut state, control, _) = hook_state();
        const F8: u32 = 119;
        assert_eq!(control.hotkey(), Hotkey::Key(CAPS));
        assert_eq!(down(&mut state, F8), (false, None), "F8 still belongs to whatever window has it");

        control.set_hotkey(Hotkey::Key(F8));
        up(&mut state, CAPS);
        assert_eq!(down(&mut state, CAPS), (false, None), "and Caps Lock goes back to being Caps Lock");
        assert_eq!(up(&mut state, CAPS), (false, None));
        assert_eq!(down(&mut state, F8), (true, None));
        assert!(dictation(&mut state).needs_tick());
    }

    #[test]
    fn a_tap_on_any_key_gives_that_key_back() {
        let (mut state, control, _) = hook_state();
        const F8: u32 = 119;
        control.set_hotkey(Hotkey::Key(F8));
        down(&mut state, F8);
        up(&mut state, F8);
        // The tap's window passes with no tick along the way, then the next press settles it.
        let later = state.started.elapsed().as_millis() as u64 + 2_000;
        let action = dictation(&mut state).on_down(later);
        assert!(deliver(&mut state, Job::Dictate, action), "the tap is replayed");
        assert_eq!(state.control.key(Job::Dictate), Some(Hotkey::Key(F8)));
    }

    #[test]
    fn a_side_button_works_through_the_same_gesture_and_only_when_chosen() {
        let (mut state, control, _) = hook_state();
        assert_eq!(on_mouse_button(&mut state, MouseSide::X1, true), (false, None), "not chosen: the browser's Back button stays");

        control.set_hotkey(Hotkey::Mouse(MouseSide::X1));
        assert_eq!(on_mouse_button(&mut state, MouseSide::X2, true), (false, None), "the other side button is not ours");
        assert_eq!(on_mouse_button(&mut state, MouseSide::X1, true), (true, None));
        assert!(dictation(&mut state).needs_tick());
        assert_eq!(down(&mut state, CAPS), (false, None), "and Caps Lock is free again");
    }

    #[test]
    fn a_side_button_can_be_tried_out_too() {
        let (mut state, control, _) = hook_state();
        control.set_hotkey(Hotkey::Mouse(MouseSide::X2));
        control.start_key_test();
        on_mouse_button(&mut state, MouseSide::X2, true);
        assert!(control.key_test().is_held());
        on_mouse_button(&mut state, MouseSide::X2, false);
        assert_eq!(control.key_test().presses(), 1);
    }

    #[test]
    fn after_a_click_on_the_bar_the_next_press_stops_the_dictation() {
        let (mut state, control, heard) = hook_state();
        control.latch_gesture();
        down(&mut state, CAPS);
        assert_eq!(*heard.lock().unwrap(), [HookEvent::Gesture(GestureAction::StopHandsFree)]);
    }

    #[test]
    fn keys_needed_for_typing_cannot_be_taken() {
        assert_eq!(Hotkey::parse("vk:20"), Some(Hotkey::Key(20)));
        assert_eq!(Hotkey::parse("vk:119"), Some(Hotkey::Key(119)));
        assert_eq!(Hotkey::parse("mouse:x1"), Some(Hotkey::Mouse(MouseSide::X1)));
        for refused in ["vk:13", "vk:27", "vk:65", "vk:32", "vk:91", "vk:0", "vk:abc", "mouse:left", ""] {
            assert_eq!(Hotkey::parse(refused), None, "{refused}");
        }
    }

    #[test]
    fn the_setting_survives_its_round_trip() {
        for hotkey in [Hotkey::Key(20), Hotkey::Key(165), Hotkey::Mouse(MouseSide::X1), Hotkey::Mouse(MouseSide::X2)] {
            assert_eq!(Hotkey::decoded(hotkey.encoded()), hotkey);
        }
    }
}
