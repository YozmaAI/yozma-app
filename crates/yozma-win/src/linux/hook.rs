//! Hears the keyboard, on a thread of its own: from the X server, or from the kernel on Wayland.
//!
//! It only listens. A key pressed for Yozma still reaches the app in front, so the dictation key is
//! one that does nothing by itself: Right Ctrl by default. Caps Lock would switch capitals each time.
//! The other shortcuts are kept from the apps on X11, by asking the server for them.

use super::devices;
use super::session::{PlatformError, X, failed, is_wayland};
use super::typing::{MouseSide, X_OFFSET};
use crate::gesture::{Gesture, GestureAction};
use evdev::{Device, EventType};
use std::collections::{HashSet, VecDeque};
use std::os::fd::{AsRawFd, RawFd};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::Event;
use x11rb::protocol::xinput::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{ConnectionExt as _, GrabMode, ModMask};

// The kernel's key codes, on X11 as well: one name for a key wherever it is heard.
const KEY_ESC: u32 = 1;
const KEY_1: u32 = 2;
const KEY_K: u32 = 37;
const KEY_LEFTCTRL: u32 = 29;
const KEY_LEFTSHIFT: u32 = 42;
const KEY_Z: u32 = 44;
const KEY_X: u32 = 45;
const KEY_RIGHTSHIFT: u32 = 54;
const KEY_LEFTALT: u32 = 56;
const KEY_SCROLLLOCK: u32 = 70;
const KEY_RIGHTCTRL: u32 = 97;
const KEY_RIGHTALT: u32 = 100;
const KEY_PAUSE: u32 = 119;
const KEY_LEFTMETA: u32 = 125;
const KEY_RIGHTMETA: u32 = 126;
const KEY_F13: u32 = 183;
const KEY_F24: u32 = 194;

/// As the settings keep it, when nobody has chosen another.
pub const DEFAULT_HOTKEY: &str = "vk:97";

const TICK: Duration = Duration::from_millis(12);
const IDLE_WAIT: Duration = Duration::from_millis(100);
/// A keyboard may be plugged in, or the permission given, at any moment.
const LOOK_FOR_KEYBOARDS: Duration = Duration::from_secs(2);
/// A key Yozma sent comes back within this, or not at all.
const ECHO: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookEvent {
    Gesture(GestureAction),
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
    /// Super+Alt and a digit that has a transform on it.
    Transform(u8),
}

/// What dictation is held on. In the settings: `vk:97`.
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

/// Keys that do nothing in the app in front, which hears them too.
fn is_usable_key(code: u32) -> bool {
    matches!(code, KEY_RIGHTCTRL | KEY_RIGHTALT | KEY_PAUSE | KEY_SCROLLLOCK | KEY_F13..=KEY_F24)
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

/// Shared with the rest of the app.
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
    stop: AtomicBool,
    capturing: AtomicBool,
    /// The code of the key pressed while capturing, or 0.
    captured: AtomicU32,
    /// Keys meant for the app in front, and clicks.
    touched: AtomicU64,
    clicked: AtomicU64,
}

impl HookControl {
    pub fn set_transform_digits(&self, digits: u32) {
        self.transform_digits.store(digits, Ordering::SeqCst);
    }

    /// Off, the combination stays with whatever app has it.
    pub fn set_meeting_key(&self, on: bool) {
        self.meeting_key.store(on, Ordering::SeqCst);
    }

    /// A key heard cannot be made to write another letter here. Linux has layouts of its own for that.
    pub fn set_new_alphabet(&self, _on: bool) {}

    pub fn new_alphabet(&self) -> bool {
        false
    }

    pub fn hotkey(&self) -> Hotkey {
        match self.hotkey.load(Ordering::SeqCst) {
            0 => Hotkey::Key(KEY_RIGHTCTRL),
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

    /// Whether `touches` can be relied on. On Wayland clicks are not told of.
    pub fn sees_touches(&self) -> bool {
        !is_wayland()
    }

    /// Keys the person has pressed in other apps so far, and clicks.
    pub fn touches(&self) -> (u64, u64) {
        (self.touched.load(Ordering::SeqCst), self.clicked.load(Ordering::SeqCst))
    }

    pub fn watch_clicks(&self, _on: bool) {}

    /// The next key pressed is only noted, for choosing the dictation key: it starts nothing.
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

/// Keys Yozma is about to send through the X server, which tells of them like of any others.
static EXPECTED: Mutex<VecDeque<(u16, bool, Instant)>> = Mutex::new(VecDeque::new());

pub(crate) fn expect(code: u16, is_press: bool) {
    EXPECTED.lock().unwrap().push_back((code, is_press, Instant::now()));
}

/// Whether this is a key Yozma sent, once for each. What never came back is forgotten.
fn is_own(code: u16, is_press: bool) -> bool {
    let mut expected = EXPECTED.lock().unwrap();
    while expected.front().is_some_and(|(_, _, at)| at.elapsed() > ECHO) {
        expected.pop_front();
    }
    let found = expected.iter().position(|(own, press, _)| (*own, *press) == (code, is_press));
    found.is_some_and(|index| expected.remove(index).is_some())
}

const CTRL: u32 = 1;
const SHIFT: u32 = 2;
const ALT: u32 = 4;
const SUPER: u32 = 8;

/// The modifier keys down now, as this thread has heard them.
static HELD: Mutex<Vec<u16>> = Mutex::new(Vec::new());

pub(crate) fn held_modifiers() -> Vec<u16> {
    HELD.lock().unwrap().clone()
}

fn modifier(code: u32) -> Option<u32> {
    match code {
        KEY_LEFTCTRL | KEY_RIGHTCTRL => Some(CTRL),
        KEY_LEFTSHIFT | KEY_RIGHTSHIFT => Some(SHIFT),
        KEY_LEFTALT | KEY_RIGHTALT => Some(ALT),
        KEY_LEFTMETA | KEY_RIGHTMETA => Some(SUPER),
        _ => None,
    }
}

type OnEvent = Box<dyn Fn(HookEvent) + Send>;

struct HookState {
    /// Called just before a shortcut is told of. On X11 it ends the server's hold on the keyboard for
    /// that shortcut: whatever Yozma types in answer would come back to Yozma until the key is let go.
    before_shortcut: Box<dyn Fn() + Send>,
    gesture: Gesture,
    started: Instant,
    on_event: OnEvent,
    control: Arc<HookControl>,
    is_down: bool,
    down: HashSet<u32>,
}

impl HookState {
    fn new(control: Arc<HookControl>, on_event: OnEvent) -> Self {
        Self {
            before_shortcut: Box::new(|| ()),
            gesture: Gesture::default(),
            started: Instant::now(),
            on_event,
            control,
            is_down: false,
            down: HashSet::new(),
        }
    }

    fn begin_event(&mut self) -> u64 {
        if self.control.reset_requested.swap(false, Ordering::SeqCst) {
            self.gesture.reset();
        }
        if self.control.latch_requested.swap(false, Ordering::SeqCst) {
            self.gesture.latch_hands_free();
        }
        self.started.elapsed().as_millis() as u64
    }

    fn deliver(&mut self, action: Option<GestureAction>) {
        // A plain tap has nothing to be sent on: the key went to the app by itself.
        if let Some(action) = action.filter(|action| *action != GestureAction::Tap) {
            (self.on_event)(HookEvent::Gesture(action));
        }
        // After the action, so a start takes the primed microphone over before it would be let go.
        if let Some(primed) = self.gesture.take_prime_change() {
            (self.on_event)(HookEvent::Prime(primed));
        }
    }

    fn on_tick(&mut self) {
        let now = self.begin_event();
        let action = self.gesture.on_tick(now);
        self.deliver(action);
    }

    fn on_hotkey(&mut self, now: u64, is_press: bool) {
        self.is_down = is_press;
        if self.control.probe.active.load(Ordering::SeqCst) {
            self.control.probe.held.store(is_press, Ordering::SeqCst);
            if is_press {
                self.control.probe.presses.fetch_add(1, Ordering::SeqCst);
            }
            return;
        }
        let action = if is_press { self.gesture.on_down(now) } else { self.gesture.on_up(now) };
        self.deliver(action);
    }

    /// Repeats are not told apart by the caller: a key already down is not pressed again.
    fn on_key(&mut self, code: u32, is_press: bool) {
        let changed = if is_press { self.down.insert(code) } else { self.down.remove(&code) };
        if !changed {
            return;
        }
        *HELD.lock().unwrap() = self.down.iter().filter(|code| modifier(**code).is_some()).map(|code| *code as u16).collect();
        let now = self.begin_event();
        if is_press {
            self.control.input_stamp.fetch_add(1, Ordering::SeqCst);
            if self.control.capture(code) {
                return;
            }
        }
        if self.control.hotkey() == Hotkey::Key(code) {
            return self.on_hotkey(now, is_press);
        }
        if !is_press || self.control.probe.active.load(Ordering::SeqCst) {
            return;
        }
        if let Some(event) = self.shortcut(code) {
            (self.before_shortcut)();
            return (self.on_event)(event);
        }
        // Shift and Ctrl change nothing in the app in front until another key comes with them.
        if modifier(code).is_none_or(|one| one & (SHIFT | CTRL) == 0) {
            self.control.touched.fetch_add(1, Ordering::SeqCst);
        }
        if self.is_down {
            // Another key with the dictation key down, like Right Ctrl+C: it was meant as a shortcut.
            let action = self.gesture.on_other_key(now);
            self.deliver(action);
        }
    }

    fn shortcut(&self, code: u32) -> Option<HookEvent> {
        let held = self.down.iter().filter_map(|code| modifier(*code)).fold(0, |held, one| held | one);
        if code == KEY_ESC && self.control.cancel_armed.load(Ordering::SeqCst) {
            return Some(HookEvent::Cancel);
        }
        if held == ALT | SUPER {
            let digit = (KEY_1..KEY_1 + 9).contains(&code).then(|| code - KEY_1 + 1)?;
            let taken = self.control.transform_digits.load(Ordering::SeqCst) & (1 << digit) != 0;
            return taken.then_some(HookEvent::Transform(digit as u8));
        }
        match code {
            _ if held != ALT | SHIFT => None,
            KEY_Z => Some(HookEvent::InsertLast),
            KEY_X => Some(HookEvent::CopyLast),
            KEY_K if self.control.meeting_key.load(Ordering::SeqCst) => Some(HookEvent::Meeting),
            _ => None,
        }
    }

    /// Keys held as a keyboard went away are never let go by it.
    fn let_go_of_all(&mut self) {
        for code in self.down.clone() {
            self.on_key(code, false);
        }
    }

    fn wait(&self) -> Duration {
        if self.gesture.needs_tick() { TICK } else { IDLE_WAIT }
    }
}

/// Until something can be read from one of these, or the time is up.
fn wait_for(readable: &[RawFd], most: Duration) {
    let mut polled: Vec<libc::pollfd> = readable.iter().map(|fd| libc::pollfd { fd: *fd, events: libc::POLLIN, revents: 0 }).collect();
    // SAFETY: the pointer and length are of the vector above, alive for the call.
    unsafe { libc::poll(polled.as_mut_ptr(), polled.len() as libc::nfds_t, most.as_millis() as i32) };
}

/// The combinations the server keeps from the apps, as key code and modifiers.
fn wanted_grabs(control: &HookControl) -> HashSet<(u32, u16)> {
    let (alt, shift, winkey) = (u16::from(ModMask::M1), u16::from(ModMask::SHIFT), u16::from(ModMask::M4));
    let mut wanted = HashSet::from([(KEY_Z, alt | shift), (KEY_X, alt | shift)]);
    if control.meeting_key.load(Ordering::SeqCst) {
        wanted.insert((KEY_K, alt | shift));
    }
    let digits = control.transform_digits.load(Ordering::SeqCst);
    wanted.extend((1..=9).filter(|digit| digits & (1 << digit) != 0).map(|digit| (KEY_1 + digit - 1, alt | winkey)));
    if control.cancel_armed.load(Ordering::SeqCst) {
        wanted.insert((KEY_ESC, 0));
    }
    wanted
}

/// Caps Lock and Num Lock are modifiers to the server, and must make no difference.
fn with_locks(modifiers: u16) -> [ModMask; 4] {
    let (caps, num) = (u16::from(ModMask::LOCK), u16::from(ModMask::M2));
    [modifiers, modifiers | caps, modifiers | num, modifiers | caps | num].map(ModMask::from)
}

fn change_grabs(x: &X, held: &mut HashSet<(u32, u16)>, wanted: HashSet<(u32, u16)>) {
    if *held == wanted {
        return;
    }
    // What another program already has stays with it, and Yozma still hears the key.
    for (code, modifiers) in held.difference(&wanted) {
        for modifiers in with_locks(*modifiers) {
            if let Ok(cookie) = x.conn.ungrab_key(*code as u8 + X_OFFSET as u8, x.root, modifiers) {
                cookie.ignore_error();
            }
        }
    }
    for (code, modifiers) in wanted.difference(held) {
        for modifiers in with_locks(*modifiers) {
            let key = *code as u8 + X_OFFSET as u8;
            if let Ok(cookie) = x.conn.grab_key(false, x.root, modifiers, key, GrabMode::ASYNC, GrabMode::ASYNC) {
                cookie.ignore_error();
            }
        }
    }
    *held = wanted;
}

/// The keyboard every key sent by a program comes from, Yozma's too. A person's do as well when they work
/// from another computer, so it alone does not tell whose a key is.
fn keyboard_of_programs(x: &X) -> Option<u16> {
    let devices = x.conn.xinput_xi_query_device(u16::from(xinput::Device::ALL)).ok()?.reply().ok()?.infos;
    let found = devices.iter().find(|device| {
        device.type_ == xinput::DeviceType::SLAVE_KEYBOARD && String::from_utf8_lossy(&device.name).contains("XTEST keyboard")
    });
    found.map(|device| device.deviceid)
}

fn listen_to_x(state: &mut HookState) -> Result<(), PlatformError> {
    let x = Arc::new(X::open()?);
    x.conn.prefetch_extension_information(xinput::X11_EXTENSION_NAME).map_err(failed)?;
    x.conn.xinput_xi_query_version(2, 2).map_err(failed)?.reply().map_err(failed)?;
    let mask = xinput::XIEventMask::RAW_KEY_PRESS | xinput::XIEventMask::RAW_KEY_RELEASE | xinput::XIEventMask::RAW_BUTTON_PRESS;
    let masks = [xinput::EventMask { deviceid: u16::from(xinput::Device::ALL_MASTER), mask: vec![mask] }];
    x.conn.xinput_xi_select_events(x.root, &masks).map_err(failed)?.check().map_err(failed)?;
    let sender = keyboard_of_programs(&x);
    let for_shortcuts = x.clone();
    state.before_shortcut = Box::new(move || {
        // Waited for: the answer to the shortcut comes from another connection.
        let _ = for_shortcuts.conn.ungrab_keyboard(x11rb::CURRENT_TIME).map(|cookie| cookie.check());
    });
    log::info!("the keyboard is heard through the X server");
    let mut grabs = HashSet::new();
    while !state.control.stop.load(Ordering::SeqCst) {
        while let Some(event) = x.conn.poll_for_event().map_err(failed)? {
            let (detail, source, is_press) = match event {
                Event::XinputRawKeyPress(event) => (event.detail, event.sourceid, true),
                Event::XinputRawKeyRelease(event) => (event.detail, event.sourceid, false),
                // The buttons past the third are the wheel.
                Event::XinputRawButtonPress(event) if event.detail <= 3 => {
                    state.control.clicked.fetch_add(1, Ordering::SeqCst);
                    continue;
                }
                _ => continue,
            };
            let Some(code) = u16::try_from(detail).ok().and_then(|detail| detail.checked_sub(X_OFFSET)) else { continue };
            // A key of the person's own is never taken for one of these, however close it comes.
            if sender.is_some_and(|sender| sender != source) || !is_own(code, is_press) {
                state.on_key(u32::from(code), is_press);
            }
        }
        state.on_tick();
        change_grabs(&x, &mut grabs, wanted_grabs(&state.control));
        x.conn.flush().map_err(failed)?;
        wait_for(&[x.conn.stream().as_raw_fd()], state.wait());
    }
    Ok(())
}

fn listen_to_devices(state: &mut HookState) {
    let mut keyboards: Vec<(PathBuf, Device)> = Vec::new();
    let mut looked: Option<Instant> = None;
    while !state.control.stop.load(Ordering::SeqCst) {
        if looked.is_none_or(|at| at.elapsed() >= LOOK_FOR_KEYBOARDS) {
            looked = Some(Instant::now());
            for (path, device) in devices::keyboards() {
                if keyboards.iter().any(|(known, _)| *known == path) || device.set_nonblocking(true).is_err() {
                    continue;
                }
                log::info!("the keyboard is heard through {}", path.display());
                keyboards.push((path, device));
                devices::prepare();
            }
        }
        let mut heard: Vec<(u32, bool)> = Vec::new();
        let before = keyboards.len();
        keyboards.retain_mut(|(_, device)| match device.fetch_events() {
            Ok(events) => {
                // 2 is a repeat.
                heard.extend(
                    events
                        .filter(|event| event.event_type() == EventType::KEY && event.value() != 2)
                        .map(|event| (u32::from(event.code()), event.value() == 1)),
                );
                true
            }
            Err(error) => error.kind() == std::io::ErrorKind::WouldBlock,
        });
        for (code, is_press) in heard {
            state.on_key(code, is_press);
        }
        if keyboards.len() < before {
            log::info!("a keyboard is gone");
            state.let_go_of_all();
        }
        state.on_tick();
        let readable: Vec<RawFd> = keyboards.iter().map(|(_, device)| device.as_raw_fd()).collect();
        wait_for(&readable, state.wait());
    }
}

/// Listening. Dropping it stops the thread.
pub struct KeyboardHook {
    control: Arc<HookControl>,
}

impl KeyboardHook {
    pub fn start(on_event: impl Fn(HookEvent) + Send + 'static) -> Result<Self, PlatformError> {
        let control = Arc::new(HookControl::default());
        let mut state = HookState::new(control.clone(), Box::new(on_event));
        std::thread::Builder::new()
            .name("yozma-hook".into())
            .spawn(move || {
                if is_wayland() {
                    listen_to_devices(&mut state);
                } else if let Err(error) = listen_to_x(&mut state) {
                    log::error!("the keyboard cannot be heard: {error}");
                }
            })
            .map_err(failed)?;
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

    /// `HELD` belongs to the one listener an app has, so these take turns.
    static TURN: Mutex<()> = Mutex::new(());

    type Heard = Arc<Mutex<Vec<HookEvent>>>;

    fn listener() -> (HookState, Arc<HookControl>, Heard) {
        let control = Arc::new(HookControl::default());
        let heard = Heard::default();
        let log = heard.clone();
        let state = HookState::new(control.clone(), Box::new(move |event| log.lock().unwrap().push(event)));
        (state, control, heard)
    }

    const KEY_C: u32 = 46;

    #[test]
    fn only_keys_that_do_nothing_by_themselves_can_be_chosen() {
        assert_eq!(Hotkey::parse(DEFAULT_HOTKEY), Some(Hotkey::Key(KEY_RIGHTCTRL)));
        assert_eq!(HookControl::default().hotkey(), Hotkey::Key(KEY_RIGHTCTRL));
        assert_eq!(Hotkey::parse("vk:183"), Some(Hotkey::Key(KEY_F13)));
        assert_eq!(Hotkey::parse("vk:58"), None, "Caps Lock would switch capitals");
        assert_eq!(Hotkey::parse("vk:28"), None, "Enter");
        assert_eq!(Hotkey::parse("mouse:x1"), None);
    }

    #[test]
    fn holding_the_key_dictates_until_it_is_let_go() {
        let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let (mut state, _control, heard) = listener();
        state.on_key(KEY_RIGHTCTRL, true);
        std::thread::sleep(Duration::from_millis(130));
        state.on_tick();
        std::thread::sleep(Duration::from_millis(140));
        state.on_tick();
        state.on_key(KEY_RIGHTCTRL, true);
        state.on_key(KEY_RIGHTCTRL, false);
        assert_eq!(
            *heard.lock().unwrap(),
            [
                HookEvent::Prime(true),
                HookEvent::Gesture(GestureAction::StartPushToTalk),
                HookEvent::Prime(false),
                HookEvent::Gesture(GestureAction::StopPushToTalk)
            ]
        );
    }

    #[test]
    fn the_key_with_another_is_a_shortcut_and_dictates_nothing() {
        let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let (mut state, _control, heard) = listener();
        state.on_key(KEY_RIGHTCTRL, true);
        state.on_key(KEY_C, true);
        state.on_key(KEY_C, false);
        state.on_key(KEY_RIGHTCTRL, false);
        assert_eq!(*heard.lock().unwrap(), [HookEvent::Gesture(GestureAction::Combo)]);
    }

    #[test]
    fn shortcuts_take_exactly_their_modifiers() {
        let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let (mut state, control, heard) = listener();
        control.set_transform_digits(1 << 3);
        for (modifiers, key) in [
            ([KEY_LEFTALT, KEY_LEFTSHIFT], KEY_Z),
            ([KEY_LEFTALT, KEY_LEFTSHIFT], KEY_K),
            ([KEY_LEFTCTRL, KEY_LEFTSHIFT], KEY_Z),
            ([KEY_LEFTMETA, KEY_LEFTALT], KEY_1 + 2),
            ([KEY_LEFTMETA, KEY_LEFTALT], KEY_1 + 3),
        ] {
            for code in [modifiers[0], modifiers[1], key] {
                state.on_key(code, true);
            }
            for code in [key, modifiers[1], modifiers[0]] {
                state.on_key(code, false);
            }
        }
        assert_eq!(*heard.lock().unwrap(), [HookEvent::InsertLast, HookEvent::Transform(3)]);
        assert!(held_modifiers().is_empty());
    }

    #[test]
    fn escape_cancels_only_while_there_is_something_to_cancel() {
        let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let (mut state, control, heard) = listener();
        state.on_key(KEY_ESC, true);
        state.on_key(KEY_ESC, false);
        assert!(heard.lock().unwrap().is_empty());
        control.set_cancel_armed(true);
        assert!(wanted_grabs(&control).contains(&(KEY_ESC, 0)), "and the app in front does not get it");
        state.on_key(KEY_ESC, true);
        assert_eq!(*heard.lock().unwrap(), [HookEvent::Cancel]);
    }

    #[test]
    fn a_key_pressed_to_be_chosen_starts_nothing() {
        let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let (mut state, control, heard) = listener();
        control.start_capture();
        state.on_key(KEY_RIGHTCTRL, true);
        state.on_key(KEY_RIGHTCTRL, false);
        assert_eq!(control.take_capture(), Some(KEY_RIGHTCTRL));
        assert_eq!(control.take_capture(), None);
        assert!(heard.lock().unwrap().is_empty());
    }

    #[test]
    fn a_keyboard_unplugged_mid_dictation_ends_it() {
        let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let (mut state, _control, heard) = listener();
        state.on_key(KEY_RIGHTCTRL, true);
        std::thread::sleep(Duration::from_millis(260));
        state.on_tick();
        state.let_go_of_all();
        assert_eq!(heard.lock().unwrap().last(), Some(&HookEvent::Gesture(GestureAction::StopPushToTalk)));
    }

    #[test]
    fn a_key_yozma_sent_is_passed_over_once() {
        const F20: u16 = 190;
        expect(F20, true);
        assert!(!is_own(F20, false));
        assert!(is_own(F20, true));
        assert!(!is_own(F20, true), "the next one is the person's");
    }
}
