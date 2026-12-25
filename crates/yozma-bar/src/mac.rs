//! The bar on a Mac: a panel that floats over everything and never takes the focus, so that the
//! dictated text lands in the app the person was already in. What it shows comes from `layout`, the
//! same as on Windows. Everything here runs on the main thread, woken by a small timer thread.

use crate::layout::{
    Area, BOTTOM_MARGIN, BUTTON_HEIGHT, CANCEL_BUTTON, CANVAS_HEIGHT, CANVAS_WIDTH, CARD_RADIUS, Content, DRAG_START, Dock, EDGE_GAP,
    FINISH_BUTTON, HANDS_FREE_WIDTH, HINT_GAP, HINT_HEIGHT, LISTENING_WIDTH, LIVE_MAX_CHARS, LevelBars, MIC_WIDTH, MessageLayout, PADDING,
    PILL_HEIGHT, PROCESSING_WIDTH, RECORDING_DOT, RECORDING_TEXT_X, Rect, TEXT_MAX_WIDTH, TOP_MARGIN, Tone, bar_x_of, capsule_left,
    capsule_x, clock, content_for, dock_for, dock_of, idle_size, lay_out_message, listening_width, live_tail,
};
use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSBackingStoreType, NSBezierPath, NSColor, NSEvent, NSFont, NSFontAttributeName, NSForegroundColorAttributeName, NSPanel, NSScreen,
    NSView, NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_foundation::{NSDictionary, NSPoint, NSRect, NSSize, NSString};
use std::cell::RefCell;
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use yozma_core::Locale;
use yozma_core::ports::{BarAction, BarSink, BarView};
use yozma_core::settings::{BAR_X_MIDDLE, BarPosition};
use yozma_core::strings::Label;

const FRAME: Duration = Duration::from_millis(33);
const REST: Duration = Duration::from_millis(150);
const SIZE_EASE: f64 = 0.35;
const FLIGHT: Duration = Duration::from_millis(220);
/// NSStatusWindowLevel: above ordinary windows and the Dock, below alerts.
const FLOATING_LEVEL: isize = 25;
const WARNING_ROOM: f64 = 6.0;

type Rgb = u32;
const BLACK: Rgb = 0x111111;
const PILL: Rgb = 0x153A2A;
const RAISED: Rgb = 0x27604A;
const RAISED_HOVER: Rgb = 0x3C6F5B;
const EDGE: Rgb = 0xFDFBF7;
const AMBER: Rgb = 0xD96B43;
const CREAM: Rgb = 0xFDFBF7;
const CREAM_HOVER: Rgb = 0xF5F2EA;
const WHITE: Rgb = 0xFDFBF7;

/// What can go wrong in starting the bar. On a Mac it is put up later, on the main thread.
#[derive(Debug, Clone)]
pub struct BarError(String);

impl fmt::Display for BarError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for BarError {}

type OnAction = Box<dyn Fn(BarAction) + Send>;
type OnMoved = Box<dyn Fn(u16) + Send>;

struct Shared {
    view: Mutex<(BarView, Locale)>,
    /// Bits of an f32. The audio side only stores; the bar reads it once per frame.
    level: AtomicU32,
    at_top: AtomicBool,
    bar_x: AtomicU16,
    busy: AtomicBool,
    stop: AtomicBool,
    callbacks: Mutex<Option<(OnAction, OnMoved)>>,
    /// The words heard so far, over the listening pill; drawn on the next frame.
    live: Mutex<String>,
    /// Since when a meeting is being written down.
    meeting: Mutex<Option<Instant>>,
}

/// Tells the bar that a meeting is being written down, from wherever that is done.
#[derive(Clone)]
pub struct MeetingSign(Arc<Shared>);

impl MeetingSign {
    /// Since when, or `None` once it is over. The bar looks for itself.
    pub fn set(&self, since: Option<Instant>) {
        *self.0.meeting.lock().unwrap() = since;
    }
}

pub struct Bar {
    shared: Arc<Shared>,
}

impl Bar {
    pub fn start(on_action: impl Fn(BarAction) + Send + 'static, on_moved: impl Fn(u16) + Send + 'static) -> Result<Self, BarError> {
        let shared = Arc::new(Shared {
            view: Mutex::new((BarView::Idle, Locale::default())),
            level: AtomicU32::new(0),
            at_top: AtomicBool::new(false),
            bar_x: AtomicU16::new(BAR_X_MIDDLE),
            busy: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            callbacks: Mutex::new(Some((Box::new(on_action), Box::new(on_moved)))),
            live: Mutex::new(String::new()),
            meeting: Mutex::new(None),
        });
        let for_thread = shared.clone();
        std::thread::Builder::new()
            .name("yozma-bar".into())
            .spawn(move || {
                while !for_thread.stop.load(Ordering::Relaxed) {
                    let for_main = for_thread.clone();
                    DispatchQueue::main().exec_async(move || frame(&for_main));
                    std::thread::sleep(if for_thread.busy.load(Ordering::Relaxed) { FRAME } else { REST });
                }
            })
            .map_err(|error| BarError(error.to_string()))?;
        Ok(Self { shared })
    }

    pub fn meeting_sign(&self) -> MeetingSign {
        MeetingSign(self.shared.clone())
    }
}

impl BarSink for Bar {
    fn show(&self, view: BarView) {
        // Whatever was heard belongs to the listening view; anything after it starts clean.
        if !matches!(view, BarView::Listening { warning: None, .. }) {
            self.shared.live.lock().unwrap().clear();
        }
        self.shared.view.lock().unwrap().0 = view;
    }

    fn live(&self, text: &str) {
        *self.shared.live.lock().unwrap() = live_tail(text, LIVE_MAX_CHARS);
    }

    fn level(&self, level: f32) {
        self.shared.level.store(level.to_bits(), Ordering::Relaxed);
    }

    fn set_locale(&self, locale: Locale) {
        self.shared.view.lock().unwrap().1 = locale;
    }

    fn set_position(&self, position: BarPosition, x: u16) {
        self.shared.at_top.store(position == BarPosition::Top, Ordering::Relaxed);
        self.shared.bar_x.store(x, Ordering::Relaxed);
    }
}

impl Drop for Bar {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HoverTarget {
    Button(usize),
    Close,
    Start,
    Cancel,
    Finish,
}

#[derive(Debug, Clone, Copy)]
struct Drag {
    start: NSPoint,
    grab: NSPoint,
    moved: bool,
}

#[derive(Debug, Clone, Copy)]
struct Flight {
    from: NSPoint,
    to: NSPoint,
    started: Instant,
}

struct State {
    panel: Retained<NSPanel>,
    canvas: Retained<BarCanvas>,
    shared: Arc<Shared>,
    on_action: OnAction,
    on_moved: OnMoved,
    shown: Option<(BarView, Locale)>,
    content: Content,
    locale: Locale,
    layout: Option<MessageLayout>,
    width: f64,
    height: f64,
    bars: LevelBars,
    view_started: Instant,
    idle_hovered: bool,
    /// The time on the meeting's clock, as last drawn.
    clock_drawn: Option<u64>,
    hovered: Option<HoverTarget>,
    drag: Option<Drag>,
    flight: Option<Flight>,
    origin: NSPoint,
    last_size: (f64, f64),
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "YozmaBarCanvas"]
    struct BarCanvas;

    impl BarCanvas {
        /// The same way up as everything in `layout`: y grows downwards.
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            with_state(|state| state.draw());
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, _event: &NSEvent) {
            with_state(State::on_press);
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, _event: &NSEvent) {
            with_state(State::on_drag);
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, _event: &NSEvent) {
            with_state(State::on_release);
        }
    }
);

fn with_state(work: impl FnOnce(&mut State)) {
    STATE.with(|cell| {
        if let Ok(mut slot) = cell.try_borrow_mut()
            && let Some(state) = slot.as_mut()
        {
            work(state);
        }
    });
}

fn frame(shared: &Arc<Shared>) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    STATE.with(|cell| {
        let Ok(mut slot) = cell.try_borrow_mut() else { return };
        if slot.is_none() {
            let Some((on_action, on_moved)) = shared.callbacks.lock().unwrap().take() else { return };
            *slot = Some(State::create(mtm, shared.clone(), on_action, on_moved));
        }
        if let Some(state) = slot.as_mut() {
            state.on_frame();
        }
    });
}

fn color(rgb: Rgb, alpha: f64) -> Retained<NSColor> {
    let part = |shift: u32| f64::from((rgb >> shift) & 0xFF) / 255.0;
    NSColor::colorWithSRGBRed_green_blue_alpha(part(16), part(8), part(0), alpha)
}

fn ns_rect(rect: Rect) -> NSRect {
    NSRect::new(
        NSPoint::new(f64::from(rect.left), f64::from(rect.top)),
        NSSize::new(f64::from(rect.right - rect.left), f64::from(rect.bottom - rect.top)),
    )
}

fn fill_round(rect: Rect, radius: f64, rgb: Rgb, alpha: f64) {
    color(rgb, alpha).setFill();
    NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(ns_rect(rect), radius, radius).fill();
}

fn stroke_round(rect: Rect, radius: f64, rgb: Rgb, alpha: f64) {
    color(rgb, alpha).setStroke();
    let path = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(ns_rect(rect), radius, radius);
    path.setLineWidth(1.0);
    path.stroke();
}

fn stroke_lines(points: &[(f64, f64)], rgb: Rgb, width: f64) {
    let Some((first, rest)) = points.split_first() else { return };
    color(rgb, 1.0).setStroke();
    let path = NSBezierPath::bezierPath();
    path.setLineWidth(width);
    path.moveToPoint(NSPoint::new(first.0, first.1));
    for point in rest {
        path.lineToPoint(NSPoint::new(point.0, point.1));
    }
    path.stroke();
}

fn attributes(size: f64, medium: bool, rgb: Rgb) -> Retained<NSDictionary<NSString, AnyObject>> {
    let font = if medium { NSFont::boldSystemFontOfSize(size) } else { NSFont::systemFontOfSize(size) };
    let ink = color(rgb, 1.0);
    let keys: [&NSString; 2] = unsafe { [NSFontAttributeName, NSForegroundColorAttributeName] };
    let values: [&AnyObject; 2] = [font.as_ref(), ink.as_ref()];
    NSDictionary::from_slices(&keys, &values)
}

fn measure(text: &str, size: f64, medium: bool) -> NSSize {
    let text = NSString::from_str(text);
    let attributes = attributes(size, medium, WHITE);
    unsafe { msg_send![&*text, sizeWithAttributes: &*attributes] }
}

/// With the width limit: 1 is NSStringDrawingUsesLineFragmentOrigin.
fn measure_wrapped(text: &str, size: f64) -> NSSize {
    let text = NSString::from_str(text);
    let attributes = attributes(size, false, WHITE);
    let limit = NSSize::new(f64::from(TEXT_MAX_WIDTH), 10_000.0);
    let bounds: NSRect = unsafe {
        msg_send![&*text, boundingRectWithSize: limit, options: 1_usize, attributes: &*attributes, context: std::ptr::null::<AnyObject>()]
    };
    NSSize::new(bounds.size.width.ceil(), bounds.size.height.ceil())
}

fn draw_text(text: &str, x: f64, y: f64, size: f64, medium: bool, rgb: Rgb) {
    let text = NSString::from_str(text);
    let attributes = attributes(size, medium, rgb);
    let _: () = unsafe { msg_send![&*text, drawAtPoint: NSPoint::new(x, y), withAttributes: &*attributes] };
}

fn draw_wrapped(text: &str, x: f64, y: f64, size: f64, rgb: Rgb) {
    let text = NSString::from_str(text);
    let attributes = attributes(size, false, rgb);
    let rect = NSRect::new(NSPoint::new(x, y), NSSize::new(f64::from(TEXT_MAX_WIDTH), 10_000.0));
    let _: () = unsafe {
        msg_send![&*text, drawWithRect: rect, options: 1_usize, attributes: &*attributes, context: std::ptr::null::<AnyObject>()]
    };
}

/// A text of this size, centred in a row of this height.
fn centred_y(top: f64, row: f64, size: f64) -> f64 {
    top + (row - size * 1.2) / 2.0
}

impl State {
    fn create(mtm: MainThreadMarker, shared: Arc<Shared>, on_action: OnAction, on_moved: OnMoved) -> Self {
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(f64::from(CANVAS_WIDTH), f64::from(CANVAS_HEIGHT)));
        let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
            mtm.alloc(),
            frame,
            NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
            NSBackingStoreType::Buffered,
            false,
        );
        let canvas: Retained<BarCanvas> = unsafe { msg_send![mtm.alloc::<BarCanvas>(), initWithFrame: frame] };
        panel.setOpaque(false);
        panel.setBackgroundColor(Some(&NSColor::clearColor()));
        panel.setHasShadow(false);
        panel.setLevel(FLOATING_LEVEL);
        panel.setHidesOnDeactivate(false);
        panel.setFloatingPanel(true);
        panel.setBecomesKeyOnlyIfNeeded(true);
        panel.setIgnoresMouseEvents(true);
        panel.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::Stationary
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::IgnoresCycle,
        );
        unsafe { panel.setReleasedWhenClosed(false) };
        panel.setContentView(Some(&canvas));
        panel.orderFrontRegardless();
        let dock = dock_of(shared.bar_x.load(Ordering::Relaxed));
        let (width, height) = idle_size(dock, None, false);
        Self {
            panel,
            canvas,
            shared,
            on_action,
            on_moved,
            shown: None,
            content: Content::Idle,
            locale: Locale::default(),
            layout: None,
            width: f64::from(width),
            height: f64::from(height),
            bars: LevelBars::default(),
            view_started: Instant::now(),
            idle_hovered: false,
            clock_drawn: None,
            hovered: None,
            drag: None,
            flight: None,
            origin: NSPoint::new(0.0, 0.0),
            last_size: (0.0, 0.0),
        }
    }

    fn dock(&self) -> Dock {
        dock_of(self.shared.bar_x.load(Ordering::Relaxed))
    }

    /// For how many seconds a meeting has been written down, if one is.
    fn recorded(&self) -> Option<u64> {
        self.shared.meeting.lock().unwrap().map(|since| since.elapsed().as_secs())
    }

    fn at_top(&self) -> bool {
        self.shared.at_top.load(Ordering::Relaxed)
    }

    fn visible(&self) -> NSRect {
        self.panel
            .screen()
            .or_else(|| NSScreen::mainScreen(MainThreadMarker::from(&*self.panel)))
            .map_or(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1440.0, 900.0)), |screen| screen.visibleFrame())
    }

    /// Where the canvas stands in its place. Screen coordinates here grow upwards from the bottom.
    fn home(&self) -> NSPoint {
        let area = self.visible();
        let (canvas_width, canvas_height) = (f64::from(CANVAS_WIDTH), f64::from(CANVAS_HEIGHT));
        let middle_y = area.origin.y + (area.size.height - canvas_height) / 2.0;
        match self.dock() {
            Dock::Bottom if self.at_top() => NSPoint::new(
                area.origin.x + (area.size.width - canvas_width) / 2.0,
                area.origin.y + area.size.height - canvas_height - f64::from(TOP_MARGIN),
            ),
            Dock::Bottom => NSPoint::new(area.origin.x + (area.size.width - canvas_width) / 2.0, area.origin.y + f64::from(BOTTOM_MARGIN)),
            Dock::Left => NSPoint::new(area.origin.x, middle_y),
            Dock::Right => NSPoint::new(area.origin.x + area.size.width - canvas_width, middle_y),
        }
    }

    fn move_to(&mut self, origin: NSPoint) {
        if (origin.x - self.origin.x).abs() > 0.1 || (origin.y - self.origin.y).abs() > 0.1 {
            self.origin = origin;
            self.panel.setFrameOrigin(origin);
        }
    }

    fn pointer_on_canvas(&self) -> (f32, f32) {
        let pointer = NSEvent::mouseLocation();
        ((pointer.x - self.origin.x) as f32, (f64::from(CANVAS_HEIGHT) - (pointer.y - self.origin.y)) as f32)
    }

    fn capsule_of(&self, width: f32, height: f32) -> Rect {
        let dock = self.dock();
        let left = capsule_x(dock, width);
        let top = match dock {
            Dock::Bottom if self.at_top() => EDGE_GAP,
            Dock::Bottom => CANVAS_HEIGHT - height - EDGE_GAP,
            Dock::Left | Dock::Right => (CANVAS_HEIGHT - height) / 2.0,
        };
        Rect { left, top, right: left + width, bottom: top + height }
    }

    fn capsule_rect(&self) -> Rect {
        self.capsule_of(self.width as f32, self.height as f32)
    }

    fn idle_reach(&self) -> Rect {
        let (width, height) = idle_size(self.dock(), self.recorded(), false);
        let (rest, mic) = (self.capsule_of(width, height), self.capsule_of(MIC_WIDTH, PILL_HEIGHT));
        Rect {
            left: rest.left.min(mic.left) - 8.0,
            top: rest.top.min(mic.top) - 8.0,
            right: rest.right.max(mic.right) + 8.0,
            bottom: rest.bottom.max(mic.bottom) + 6.0,
        }
    }

    fn target_size(&self) -> (f32, f32) {
        match &self.content {
            Content::Idle => idle_size(self.dock(), self.recorded(), self.idle_hovered),
            Content::Level { hands_free } => (listening_width(*hands_free), PILL_HEIGHT),
            Content::Dots => (PROCESSING_WIDTH, PILL_HEIGHT),
            Content::Message { .. } => {
                self.layout.as_ref().map_or((PROCESSING_WIDTH, PILL_HEIGHT), |layout| (layout.capsule_width, layout.capsule_height))
            }
        }
    }

    fn relayout(&mut self) {
        self.layout = None;
        if let Content::Message { text, buttons, .. } = &self.content {
            let size = if text.is_empty() { NSSize::new(0.0, 0.0) } else { measure_wrapped(text, 13.0) };
            let widths: Vec<f32> = buttons.iter().map(|button| measure(button.label, 12.5, true).width.ceil() as f32).collect();
            self.layout = lay_out_message(&self.content, (size.width as f32, size.height as f32), &widths);
        }
    }

    fn on_frame(&mut self) {
        let wanted = *self.shared.view.lock().unwrap();
        if self.shown != Some(wanted) {
            let was_idle = self.content == Content::Idle;
            self.shown = Some(wanted);
            self.drag = None;
            self.locale = wanted.1;
            self.content = content_for(wanted.0, wanted.1);
            self.view_started = Instant::now();
            self.idle_hovered = false;
            self.hovered = None;
            if matches!(self.content, Content::Level { .. }) {
                self.bars.reset();
                self.shared.level.store(0f32.to_bits(), Ordering::Relaxed);
            }
            if was_idle && self.flight.is_none() {
                let home = self.home();
                self.move_to(home);
            }
            self.relayout();
            self.panel.orderFrontRegardless();
        } else if self.origin.x == 0.0 && self.origin.y == 0.0 {
            let home = self.home();
            self.move_to(home);
        }

        if self.content == Content::Idle && self.drag.is_none() {
            let (x, y) = self.pointer_on_canvas();
            let hovered = self.idle_reach().contains(x, y);
            if hovered != self.idle_hovered {
                self.idle_hovered = hovered;
                self.hovered = hovered.then_some(HoverTarget::Start);
            }
        } else if self.content != Content::Idle {
            let (x, y) = self.pointer_on_canvas();
            self.hovered = self.hit_test(x, y);
        }
        self.panel.setIgnoresMouseEvents(!(self.content.is_interactive() || self.idle_hovered));

        if let Some(flight) = self.flight {
            let progress = (flight.started.elapsed().as_secs_f64() / FLIGHT.as_secs_f64()).min(1.0);
            let eased = 1.0 - (1.0 - progress).powi(3);
            self.move_to(NSPoint::new(
                flight.from.x + (flight.to.x - flight.from.x) * eased,
                flight.from.y + (flight.to.y - flight.from.y) * eased,
            ));
            if progress >= 1.0 {
                self.flight = None;
            }
        }

        let (width, height) = self.target_size();
        let (width, height) = (f64::from(width), f64::from(height));
        self.width += (width - self.width) * SIZE_EASE;
        self.height += (height - self.height) * SIZE_EASE;
        if (self.width - width).abs() <= 0.5 {
            self.width = width;
        }
        if (self.height - height).abs() <= 0.5 {
            self.height = height;
        }
        self.bars.set_level(f32::from_bits(self.shared.level.load(Ordering::Relaxed)));
        self.bars.advance();

        let moving = self.content.is_animated()
            || self.flight.is_some()
            || self.drag.is_some()
            || (self.width - width).abs() > 0.5
            || (self.height - height).abs() > 0.5;
        self.shared.busy.store(moving || self.hovered.is_some(), Ordering::Relaxed);
        let clock = self.recorded();
        if moving || self.hovered.is_some() || self.last_size != (self.width, self.height) || self.clock_drawn != clock {
            self.last_size = (self.width, self.height);
            self.clock_drawn = clock;
            self.canvas.setNeedsDisplay(true);
        }
    }

    fn hit_test(&self, x: f32, y: f32) -> Option<HoverTarget> {
        let capsule = self.capsule_rect();
        let (x, y) = (x - capsule.left, y - capsule.top);
        if self.content == Content::Idle {
            return self.idle_hovered.then_some(HoverTarget::Start);
        }
        if self.content == (Content::Level { hands_free: true }) {
            if CANCEL_BUTTON.contains(x, y) {
                return Some(HoverTarget::Cancel);
            }
            return FINISH_BUTTON.contains(x, y).then_some(HoverTarget::Finish);
        }
        let layout = self.layout.as_ref()?;
        if let Some(index) = layout.buttons.iter().position(|button| button.rect.contains(x, y)) {
            return Some(HoverTarget::Button(index));
        }
        layout.close.filter(|close| close.contains(x, y)).map(|_| HoverTarget::Close)
    }

    fn on_press(&mut self) {
        if self.content == Content::Idle && self.idle_hovered {
            let pointer = NSEvent::mouseLocation();
            self.flight = None;
            self.drag =
                Some(Drag { start: pointer, grab: NSPoint::new(pointer.x - self.origin.x, pointer.y - self.origin.y), moved: false });
        }
    }

    fn on_drag(&mut self) {
        let Some(mut drag) = self.drag else { return };
        let pointer = NSEvent::mouseLocation();
        let reach = f64::from(DRAG_START);
        drag.moved |= (pointer.x - drag.start.x).abs() >= reach || (pointer.y - drag.start.y).abs() >= reach;
        self.drag = Some(drag);
        if drag.moved {
            self.move_to(NSPoint::new(pointer.x - drag.grab.x, pointer.y - drag.grab.y));
        }
    }

    fn on_release(&mut self) {
        let drag = self.drag.take();
        if drag.is_some_and(|drag| drag.moved) {
            self.land();
            return;
        }
        let (x, y) = self.pointer_on_canvas();
        let action = match self.hit_test(x, y) {
            Some(HoverTarget::Button(index)) => self.layout.as_ref().map(|layout| layout.buttons[index].spec.action),
            Some(HoverTarget::Close) => Some(BarAction::Dismiss),
            Some(HoverTarget::Start) if self.recorded().is_some() => Some(BarAction::OpenMeeting),
            Some(HoverTarget::Start) => Some(BarAction::StartHandsFree),
            Some(HoverTarget::Cancel) => Some(BarAction::CancelDictation),
            Some(HoverTarget::Finish) => Some(BarAction::FinishDictation),
            None => None,
        };
        if let Some(action) = action {
            (self.on_action)(action);
        }
    }

    /// The nearest place takes it. It glides there from exactly where the hand left it.
    fn land(&mut self) {
        let pointer = NSEvent::mouseLocation();
        let visible = self.visible();
        let (right, bottom) = (visible.origin.x + visible.size.width, visible.origin.y + visible.size.height);
        let area = Area { left: visible.origin.x as i32, top: 0, right: right as i32, bottom: visible.size.height as i32 };
        let before = self.capsule_rect();
        let bar_x = bar_x_of(dock_for((pointer.x as i32, (bottom - pointer.y) as i32), area, self.at_top()));
        self.shared.bar_x.store(bar_x, Ordering::Relaxed);
        (self.on_moved)(bar_x);
        let after = self.capsule_rect();
        let from = NSPoint::new(self.origin.x + f64::from(before.left - after.left), self.origin.y - f64::from(before.top - after.top));
        self.move_to(from);
        self.flight = Some(Flight { from, to: self.home(), started: Instant::now() });
    }

    fn draw(&self) {
        let capsule = self.capsule_rect();
        let is_card = self.height > f64::from(PILL_HEIGHT) + 20.0;
        let radius = if is_card { f64::from(CARD_RADIUS) } else { (self.height.min(self.width) / 2.0).min(8.0) };
        if self.content == Content::Idle && !self.idle_hovered && self.height.min(self.width) < f64::from(PILL_HEIGHT) / 2.0 {
            fill_round(capsule, radius, PILL, 0.55);
            stroke_round(capsule, radius, EDGE, 0.28);
            return;
        }
        fill_round(capsule, radius, PILL, 0.98);
        stroke_round(capsule, radius, EDGE, 0.14);
        if (self.width - f64::from(self.target_size().0)).abs() >= 4.0 {
            return;
        }
        match &self.content {
            Content::Idle => match self.recorded() {
                Some(seconds) => self.draw_clock(capsule, seconds),
                None => self.draw_idle_hover(capsule),
            },
            Content::Level { hands_free } => self.draw_level(capsule, *hands_free),
            Content::Dots => self.draw_dots(capsule),
            Content::Message { text, tone, .. } => self.draw_message(capsule, text, *tone),
        }
    }

    fn draw_mic(&self, capsule: Rect) {
        let (x, y) = (f64::from(capsule.left + capsule.right) / 2.0, f64::from(capsule.top + capsule.bottom) / 2.0);
        let body = Rect { left: (x - 2.5) as f32, top: (y - 7.0) as f32, right: (x + 2.5) as f32, bottom: (y + 2.0) as f32 };
        fill_round(body, 2.5, WHITE, 1.0);
        stroke_lines(
            &[
                (x - 5.0, y - 1.0),
                (x - 5.0, y + 1.0),
                (x - 3.0, y + 4.0),
                (x, y + 5.0),
                (x + 3.0, y + 4.0),
                (x + 5.0, y + 1.0),
                (x + 5.0, y - 1.0),
            ],
            WHITE,
            1.2,
        );
        stroke_lines(&[(x, y + 5.0), (x, y + 8.0)], WHITE, 1.2);
    }

    fn draw_idle_hover(&self, capsule: Rect) {
        self.draw_mic(capsule);
        self.draw_bubble(capsule, Label::Hint.text(self.locale));
    }

    /// A meeting being written down.
    fn draw_clock(&self, capsule: Rect, seconds: u64) {
        fill_round(inside(capsule, RECORDING_DOT), f64::from(RECORDING_DOT.right - RECORDING_DOT.left) / 2.0, AMBER, 1.0);
        let top = centred_y(f64::from(capsule.top), f64::from(PILL_HEIGHT), 12.0);
        draw_text(&clock(seconds), f64::from(capsule.left + RECORDING_TEXT_X), top, 12.0, true, WHITE);
        if self.idle_hovered {
            self.draw_bubble(capsule, Label::Meeting.text(self.locale));
        }
    }

    /// One line over the pill, or under it when the bar is at the top.
    fn draw_bubble(&self, capsule: Rect, text: &str) {
        if self.drag.is_some_and(|drag| drag.moved) {
            return;
        }
        let width = measure(text, 12.5, true).width as f32 + PADDING * 2.0;
        let left = capsule_left((capsule.left + capsule.right) / 2.0, width);
        let top = if self.at_top() { capsule.bottom + HINT_GAP } else { capsule.top - HINT_GAP - HINT_HEIGHT };
        let bubble = Rect { left, top, right: left + width, bottom: top + HINT_HEIGHT };
        fill_round(bubble, f64::from(HINT_HEIGHT) / 2.0, PILL, 0.98);
        stroke_round(bubble, f64::from(HINT_HEIGHT) / 2.0, EDGE, 0.14);
        draw_text(text, f64::from(left + PADDING), centred_y(f64::from(top), f64::from(HINT_HEIGHT), 12.5), 12.5, true, WHITE);
    }

    /// The words heard so far, in a bubble over the pill (under it when the bar is at the top),
    /// where the hint goes when idle.
    fn draw_live(&self, capsule: Rect) {
        let live = self.shared.live.lock().unwrap().clone();
        if !live.is_empty() {
            self.draw_bubble(capsule, &live);
        }
    }

    fn draw_level(&self, capsule: Rect, hands_free: bool) {
        const BAR_WIDTH: f32 = 2.0;
        const BAR_GAP: f32 = 1.6;
        const MIN_HEIGHT: f32 = 2.0;
        const MAX_HEIGHT: f32 = 14.0;
        let total = LevelBars::COUNT as f32 * (BAR_WIDTH + BAR_GAP) - BAR_GAP;
        let room = if hands_free { HANDS_FREE_WIDTH } else { LISTENING_WIDTH };
        let start = capsule.left + (room - total) / 2.0;
        let middle = (capsule.top + capsule.bottom) / 2.0;
        for (index, level) in self.bars.heights().iter().enumerate() {
            let height = MIN_HEIGHT + level * (MAX_HEIGHT - MIN_HEIGHT);
            let x = start + index as f32 * (BAR_WIDTH + BAR_GAP);
            fill_round(
                Rect { left: x, top: middle - height / 2.0, right: x + BAR_WIDTH, bottom: middle + height / 2.0 },
                f64::from(BAR_WIDTH) / 2.0,
                CREAM,
                1.0,
            );
        }
        self.draw_live(capsule);
        if hands_free {
            let cancel = inside(capsule, CANCEL_BUTTON);
            let hovered = self.hovered == Some(HoverTarget::Cancel);
            fill_round(cancel, f64::from(cancel.bottom - cancel.top) / 2.0, if hovered { RAISED_HOVER } else { RAISED }, 1.0);
            draw_cross(cancel, WHITE);
            let finish = inside(capsule, FINISH_BUTTON);
            let hovered = self.hovered == Some(HoverTarget::Finish);
            fill_round(finish, f64::from(finish.bottom - finish.top) / 2.0, if hovered { CREAM_HOVER } else { CREAM }, 1.0);
            let (x, y) = (f64::from(finish.left + finish.right) / 2.0, f64::from(finish.top + finish.bottom) / 2.0);
            stroke_lines(&[(x - 3.5, y), (x - 1.0, y + 2.5), (x + 3.5, y - 3.0)], BLACK, 1.5);
        }
    }

    fn draw_dots(&self, capsule: Rect) {
        const RADIUS: f32 = 2.0;
        const SPACING: f32 = 8.0;
        let time = self.view_started.elapsed().as_secs_f32();
        let center_x = (capsule.left + capsule.right) / 2.0;
        let center_y = (capsule.top + capsule.bottom) / 2.0;
        for index in 0..3 {
            let pulse = 0.5 + 0.5 * (time * 5.0 - index as f32 * 0.7).sin();
            let x = center_x + (index as f32 - 1.0) * SPACING;
            fill_round(
                Rect { left: x - RADIUS, top: center_y - RADIUS, right: x + RADIUS, bottom: center_y + RADIUS },
                f64::from(RADIUS),
                WHITE,
                f64::from(0.3 + 0.7 * pulse),
            );
        }
    }

    fn draw_message(&self, capsule: Rect, text: &str, tone: Tone) {
        let Some(layout) = &self.layout else { return };
        if !text.is_empty() {
            if tone == Tone::Error {
                let (x, y) = (f64::from(capsule.left + PADDING) + WARNING_ROOM, f64::from(capsule.top + layout.text_y) + 9.0);
                stroke_lines(&[(x - 6.0, y + 5.0), (x, y - 6.0), (x + 6.0, y + 5.0), (x - 6.0, y + 5.0)], AMBER, 1.3);
                stroke_lines(&[(x, y - 2.0), (x, y + 2.0)], AMBER, 1.3);
            }
            draw_wrapped(text, f64::from(capsule.left + layout.text_x), f64::from(capsule.top + layout.text_y), 13.0, WHITE);
        }
        for (index, button) in layout.buttons.iter().enumerate() {
            let hovered = self.hovered == Some(HoverTarget::Button(index));
            let (fill, ink) = match (button.spec.primary, hovered) {
                (true, false) => (CREAM, BLACK),
                (true, true) => (CREAM_HOVER, BLACK),
                (false, false) => (RAISED, WHITE),
                (false, true) => (RAISED_HOVER, WHITE),
            };
            let rect = inside(capsule, button.rect);
            fill_round(rect, f64::from(BUTTON_HEIGHT) / 2.0, fill, 1.0);
            draw_text(
                button.spec.label,
                f64::from(capsule.left + button.text_x),
                centred_y(f64::from(rect.top), f64::from(BUTTON_HEIGHT), 12.5),
                12.5,
                true,
                ink,
            );
        }
        if let Some(close) = layout.close {
            let rect = inside(capsule, close);
            if self.hovered == Some(HoverTarget::Close) {
                fill_round(rect, f64::from(rect.bottom - rect.top) / 2.0, RAISED_HOVER, 1.0);
            }
            draw_cross(rect, WHITE);
        }
    }
}

fn inside(capsule: Rect, part: Rect) -> Rect {
    Rect {
        left: capsule.left + part.left,
        top: capsule.top + part.top,
        right: capsule.left + part.right,
        bottom: capsule.top + part.bottom,
    }
}

fn draw_cross(rect: Rect, rgb: Rgb) {
    let (x, y) = (f64::from(rect.left + rect.right) / 2.0, f64::from(rect.top + rect.bottom) / 2.0);
    stroke_lines(&[(x - 3.5, y - 3.5), (x + 3.5, y + 3.5)], rgb, 1.4);
    stroke_lines(&[(x + 3.5, y - 3.5), (x - 3.5, y + 3.5)], rgb, 1.4);
}
