//! The bar on Linux: a see-through window of the X server that no window manager touches, so it stays
//! where it is put, over everything, and never takes the focus. On Wayland it goes through XWayland,
//! which every desktop has. What it shows comes from `layout`, the same as on the other systems.
//! Everything here runs on a thread of its own.

use crate::layout::{
    Area, BUTTON_HEIGHT, CANCEL_BUTTON, CANVAS_HEIGHT, CANVAS_WIDTH, CARD_RADIUS, Content, DRAG_START, Dock, EDGE_GAP, FINISH_BUTTON,
    HANDS_FREE_WIDTH, HINT_GAP, HINT_HEIGHT, LISTENING_WIDTH, LIVE_MAX_CHARS, LevelBars, MIC_WIDTH, MessageLayout, PADDING, PILL_HEIGHT,
    PROCESSING_WIDTH, RECORDING_DOT, RECORDING_TEXT_X, Rect, TEXT_MAX_WIDTH, Tone, bar_x_of, canvas_origin, capsule_left, capsule_x, clock,
    content_for, dock_for, dock_of, idle_size, lay_out_message, listening_width, live_tail,
};
use pangocairo::cairo::{Context, Format, ImageSurface, Operator};
use pangocairo::pango;
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::Event;
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::shape::{ConnectionExt as _, SK, SO};
use x11rb::protocol::xproto::{
    AtomEnum, ClipOrdering, ColormapAlloc, ConfigureWindowAux, ConnectionExt as _, CreateGCAux, CreateWindowAux, EventMask, ImageFormat,
    PropMode, Rectangle, StackMode, VisualClass, WindowClass,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;
use yozma_core::Locale;
use yozma_core::ports::{BarAction, BarSink, BarView};
use yozma_core::settings::{BAR_X_MIDDLE, BarPosition};
use yozma_core::strings::Label;

const FRAME: Duration = Duration::from_millis(33);
const REST: Duration = Duration::from_millis(150);
const SIZE_EASE: f64 = 0.35;
const FLIGHT: Duration = Duration::from_millis(220);
const WARNING_ROOM: f64 = 6.0;
/// The screens and their size are looked at again this often: they change with a cable or a setting.
const LOOK_AT_SCREEN: Duration = Duration::from_secs(3);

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

#[derive(Debug, Clone)]
pub struct BarError(String);

impl fmt::Display for BarError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for BarError {}

fn failed(error: impl fmt::Display) -> BarError {
    BarError(error.to_string())
}

type OnAction = Box<dyn Fn(BarAction) + Send>;
type OnMoved = Box<dyn Fn(u16) + Send>;

struct Shared {
    view: Mutex<(BarView, Locale)>,
    /// Bits of an f32. The audio side only stores; the bar reads it once per frame.
    level: AtomicU32,
    at_top: AtomicBool,
    bar_x: AtomicU16,
    stop: AtomicBool,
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
            stop: AtomicBool::new(false),
            live: Mutex::new(String::new()),
            meeting: Mutex::new(None),
        });
        let window = Window::open()?;
        let for_thread = shared.clone();
        std::thread::Builder::new()
            .name("yozma-bar".into())
            .spawn(move || {
                let mut state = match State::new(window, for_thread, Box::new(on_action), Box::new(on_moved)) {
                    Ok(state) => state,
                    Err(error) => return log::error!("the bar cannot be drawn: {error}"),
                };
                if let Err(error) = state.run() {
                    log::error!("the bar is gone: {error}");
                }
            })
            .map_err(failed)?;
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

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        _NET_WORKAREA,
        _NET_WM_NAME,
        _NET_WM_PID,
        _NET_WM_WINDOW_TYPE,
        _NET_WM_WINDOW_TYPE_NOTIFICATION,
        UTF8_STRING,
    }
}

/// The window on the X server, and what is known of the screen it is on.
struct Window {
    conn: RustConnection,
    root: u32,
    id: u32,
    gc: u32,
    atoms: Atoms,
    /// Nobody blends see-through windows with what is under them: the window is cut to its shape instead.
    is_blended: bool,
    scale: f64,
}

impl Window {
    fn open() -> Result<Self, BarError> {
        let (conn, screen) = x11rb::connect(None).map_err(failed)?;
        let atoms = Atoms::new(&conn).map_err(failed)?.reply().map_err(failed)?;
        let (root, visual) = {
            let screen = &conn.setup().roots[screen];
            let deep = screen.allowed_depths.iter().find(|depth| depth.depth == 32);
            let visual = deep.and_then(|depth| depth.visuals.iter().find(|visual| visual.class == VisualClass::TRUE_COLOR));
            (screen.root, visual.ok_or_else(|| BarError("this X server has no see-through windows".into()))?.visual_id)
        };
        let manager = conn.intern_atom(false, format!("_NET_WM_CM_S{screen}").as_bytes()).map_err(failed)?.reply().map_err(failed)?.atom;
        let is_blended = conn.get_selection_owner(manager).map_err(failed)?.reply().map_err(failed)?.owner != x11rb::NONE;
        let scale = scale_of(&conn, root);

        let colors = conn.generate_id().map_err(failed)?;
        conn.create_colormap(ColormapAlloc::NONE, colors, root, visual).map_err(failed)?;
        let id = conn.generate_id().map_err(failed)?;
        let (width, height) = ((f64::from(CANVAS_WIDTH) * scale) as u16, (f64::from(CANVAS_HEIGHT) * scale) as u16);
        let looks = CreateWindowAux::new()
            .background_pixel(0)
            .border_pixel(0)
            .colormap(colors)
            // Placed by nobody but the bar, and never given the focus.
            .override_redirect(1)
            .event_mask(
                EventMask::EXPOSURE
                    | EventMask::ENTER_WINDOW
                    | EventMask::LEAVE_WINDOW
                    | EventMask::POINTER_MOTION
                    | EventMask::BUTTON_PRESS
                    | EventMask::BUTTON_RELEASE,
            );
        conn.create_window(32, id, root, 0, 0, width, height, 0, WindowClass::INPUT_OUTPUT, visual, &looks)
            .map_err(failed)?
            .check()
            .map_err(failed)?;
        let kind = [atoms._NET_WM_WINDOW_TYPE_NOTIFICATION];
        conn.change_property32(PropMode::REPLACE, id, atoms._NET_WM_WINDOW_TYPE, AtomEnum::ATOM, &kind).map_err(failed)?;
        conn.change_property32(PropMode::REPLACE, id, atoms._NET_WM_PID, AtomEnum::CARDINAL, &[std::process::id()]).map_err(failed)?;
        conn.change_property8(PropMode::REPLACE, id, atoms._NET_WM_NAME, atoms.UTF8_STRING, b"Yozma Bar").map_err(failed)?;
        conn.change_property8(PropMode::REPLACE, id, AtomEnum::WM_NAME, AtomEnum::STRING, b"Yozma Bar").map_err(failed)?;
        conn.change_property8(PropMode::REPLACE, id, AtomEnum::WM_CLASS, AtomEnum::STRING, b"yozma-bar\0Yozma\0").map_err(failed)?;
        let gc = conn.generate_id().map_err(failed)?;
        conn.create_gc(gc, id, &CreateGCAux::new()).map_err(failed)?;
        Ok(Self { conn, root, id, gc, atoms, is_blended, scale })
    }

    /// The screen the pointer is on, without the panels along its edges.
    fn area(&self) -> Area {
        let whole = self.conn.get_geometry(self.root).ok().and_then(|cookie| cookie.reply().ok());
        let whole = whole.map_or(Area { left: 0, top: 0, right: 1920, bottom: 1080 }, |root| Area {
            left: 0,
            top: 0,
            right: i32::from(root.width),
            bottom: i32::from(root.height),
        });
        let pointer = self.conn.query_pointer(self.root).ok().and_then(|cookie| cookie.reply().ok());
        let pointer = pointer.map_or((0, 0), |at| (i32::from(at.root_x), i32::from(at.root_y)));
        let monitors = self.conn.randr_get_monitors(self.root, true).ok().and_then(|cookie| cookie.reply().ok());
        let monitors: Vec<(bool, Area)> = monitors.map_or_else(Vec::new, |reply| {
            reply
                .monitors
                .iter()
                .map(|one| {
                    let (left, top) = (i32::from(one.x), i32::from(one.y));
                    (one.primary, Area { left, top, right: left + i32::from(one.width), bottom: top + i32::from(one.height) })
                })
                .collect()
        });
        let monitor = choose_monitor(&monitors, pointer).unwrap_or(whole);
        let work = self.conn.get_property(false, self.root, self.atoms._NET_WORKAREA, AtomEnum::CARDINAL, 0, 4).ok();
        let work: Option<Vec<u32>> = work.and_then(|cookie| cookie.reply().ok()).and_then(|reply| Some(reply.value32()?.collect()));
        match work.as_deref() {
            Some([left, top, width, height, ..]) => {
                let (left, top) = (*left as i32, *top as i32);
                within(monitor, Area { left, top, right: left + *width as i32, bottom: top + *height as i32 })
            }
            _ => monitor,
        }
    }

    fn set_region(&self, kind: SK, regions: &[Rectangle]) -> Result<(), BarError> {
        self.conn.shape_rectangles(SO::SET, kind, ClipOrdering::UNSORTED, self.id, 0, 0, regions).map_err(failed)?;
        Ok(())
    }
}

/// How many pixels make one of ours, from the size the desktop has set for text.
fn scale_of(conn: &RustConnection, root: u32) -> f64 {
    let resources = conn.get_property(false, root, AtomEnum::RESOURCE_MANAGER, AtomEnum::STRING, 0, 64 * 1024).ok();
    let resources = resources.and_then(|cookie| cookie.reply().ok()).map(|reply| String::from_utf8_lossy(&reply.value).into_owned());
    scale_from(resources.as_deref().unwrap_or_default())
}

fn scale_from(resources: &str) -> f64 {
    let dpi = resources.lines().find_map(|line| line.strip_prefix("Xft.dpi:")?.trim().parse::<f64>().ok());
    // In quarters, as desktops offer it: in between, thin lines blur.
    (dpi.unwrap_or(96.0) / 96.0 * 4.0).round().clamp(4.0, 16.0) / 4.0
}

fn choose_monitor(monitors: &[(bool, Area)], pointer: (i32, i32)) -> Option<Area> {
    let holds = |area: &Area| (area.left..area.right).contains(&pointer.0) && (area.top..area.bottom).contains(&pointer.1);
    let under_pointer = monitors.iter().find(|(_, area)| holds(area));
    under_pointer.or_else(|| monitors.iter().find(|(primary, _)| *primary)).or(monitors.first()).map(|(_, area)| *area)
}

/// The part of a screen that is free. The desktop tells it for all the screens together, so a screen
/// it does not reach is taken whole.
fn within(monitor: Area, work: Area) -> Area {
    let free = Area {
        left: monitor.left.max(work.left),
        top: monitor.top.max(work.top),
        right: monitor.right.min(work.right),
        bottom: monitor.bottom.min(work.bottom),
    };
    if free.right - free.left < 200 || free.bottom - free.top < 200 { monitor } else { free }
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
    start: (i32, i32),
    grab: (i32, i32),
    moved: bool,
}

#[derive(Debug, Clone, Copy)]
struct Flight {
    from: (i32, i32),
    to: (i32, i32),
    started: Instant,
}

struct State {
    window: Window,
    shared: Arc<Shared>,
    on_action: OnAction,
    on_moved: OnMoved,
    /// What is drawn on, in the X server's own order of bytes.
    surface: ImageSurface,
    /// For measuring, away from the surface: that one cannot be lent out while it is drawn on.
    text: pango::Context,
    shown: Option<(BarView, Locale)>,
    content: Content,
    locale: Locale,
    layout: Option<MessageLayout>,
    width: f64,
    height: f64,
    bars: LevelBars,
    view_started: Instant,
    /// Where the pointer is on the canvas, while it is on the bar.
    pointer: Option<(f32, f32)>,
    idle_hovered: bool,
    clock_drawn: Option<u64>,
    hovered: Option<HoverTarget>,
    drag: Option<Drag>,
    flight: Option<Flight>,
    origin: (i32, i32),
    area: Area,
    area_looked: Instant,
    last_size: (f64, f64),
    /// What the pointer finds of the window, as last told to the server.
    reach: Option<Rectangle>,
    exposed: bool,
}

impl State {
    fn new(window: Window, shared: Arc<Shared>, on_action: OnAction, on_moved: OnMoved) -> Result<Self, BarError> {
        let size = |points: f32| (f64::from(points) * window.scale) as i32;
        let surface = ImageSurface::create(Format::ARgb32, size(CANVAS_WIDTH), size(CANVAS_HEIGHT)).map_err(failed)?;
        let measuring = Context::new(&surface).map_err(failed)?;
        let text = pangocairo::functions::create_context(&measuring);
        drop(measuring);
        let (width, height) = idle_size(dock_of(shared.bar_x.load(Ordering::Relaxed)), None, false);
        let area = window.area();
        Ok(Self {
            window,
            shared,
            on_action,
            on_moved,
            surface,
            text,
            shown: None,
            content: Content::Idle,
            locale: Locale::default(),
            layout: None,
            width: f64::from(width),
            height: f64::from(height),
            bars: LevelBars::default(),
            view_started: Instant::now(),
            pointer: None,
            idle_hovered: false,
            clock_drawn: None,
            hovered: None,
            drag: None,
            flight: None,
            origin: (i32::MIN, i32::MIN),
            area,
            area_looked: Instant::now(),
            last_size: (0.0, 0.0),
            reach: None,
            exposed: true,
        })
    }

    fn run(&mut self) -> Result<(), BarError> {
        let home = self.home();
        self.move_to(home)?;
        self.window.set_region(SK::INPUT, &[])?;
        self.window.conn.map_window(self.window.id).map_err(failed)?;
        while !self.shared.stop.load(Ordering::Relaxed) {
            while let Some(event) = self.window.conn.poll_for_event().map_err(failed)? {
                self.on_event(&event)?;
            }
            let is_moving = self.on_frame()?;
            self.window.conn.flush().map_err(failed)?;
            std::thread::sleep(if is_moving { FRAME } else { REST });
        }
        self.window.conn.destroy_window(self.window.id).map_err(failed)?;
        self.window.conn.flush().map_err(failed)
    }

    fn on_event(&mut self, event: &Event) -> Result<(), BarError> {
        let on_canvas = |x: i16, y: i16| ((f64::from(x) / self.window.scale) as f32, (f64::from(y) / self.window.scale) as f32);
        match event {
            Event::Expose(_) => self.exposed = true,
            Event::EnterNotify(at) => self.pointer = Some(on_canvas(at.event_x, at.event_y)),
            Event::LeaveNotify(_) if self.drag.is_none() => self.pointer = None,
            Event::MotionNotify(at) => {
                self.pointer = Some(on_canvas(at.event_x, at.event_y));
                self.on_drag((i32::from(at.root_x), i32::from(at.root_y)))?;
            }
            Event::ButtonPress(at) if at.detail == 1 => {
                self.pointer = Some(on_canvas(at.event_x, at.event_y));
                if self.content == Content::Idle {
                    let at = (i32::from(at.root_x), i32::from(at.root_y));
                    self.flight = None;
                    self.drag = Some(Drag { start: at, grab: (at.0 - self.origin.0, at.1 - self.origin.1), moved: false });
                }
            }
            Event::ButtonRelease(at) if at.detail == 1 => {
                self.pointer = Some(on_canvas(at.event_x, at.event_y));
                self.on_release((i32::from(at.root_x), i32::from(at.root_y)))?;
            }
            _ => {}
        }
        Ok(())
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

    fn position(&self) -> BarPosition {
        if self.at_top() { BarPosition::Top } else { BarPosition::Bottom }
    }

    fn home(&self) -> (i32, i32) {
        let canvas = (self.surface.width(), self.surface.height());
        canvas_origin(self.dock(), self.area, canvas, self.window.scale as f32, self.position())
    }

    fn move_to(&mut self, origin: (i32, i32)) -> Result<(), BarError> {
        if origin != self.origin {
            self.origin = origin;
            let place = ConfigureWindowAux::new().x(origin.0).y(origin.1);
            self.window.conn.configure_window(self.window.id, &place).map_err(failed)?;
        }
        Ok(())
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
            let size = if text.is_empty() { (0.0, 0.0) } else { self.measure(text, 13.0, false, Some(TEXT_MAX_WIDTH)) };
            let widths: Vec<f32> = buttons.iter().map(|button| self.measure(button.label, 12.5, true, None).0).collect();
            self.layout = lay_out_message(&self.content, size, &widths);
        }
    }

    fn text_layout(&self, text: &str, size: f64, medium: bool, limit: Option<f32>) -> pango::Layout {
        let layout = pango::Layout::new(&self.text);
        let mut font = pango::FontDescription::from_string("Sans");
        font.set_absolute_size(size * f64::from(pango::SCALE));
        font.set_weight(if medium { pango::Weight::Semibold } else { pango::Weight::Normal });
        layout.set_font_description(Some(&font));
        if let Some(limit) = limit {
            layout.set_width((f64::from(limit) * f64::from(pango::SCALE)) as i32);
            layout.set_wrap(pango::WrapMode::WordChar);
        }
        layout.set_text(text);
        layout
    }

    fn measure(&self, text: &str, size: f64, medium: bool, limit: Option<f32>) -> (f32, f32) {
        let (width, height) = self.text_layout(text, size, medium, limit).pixel_size();
        (width as f32, height as f32)
    }

    /// One step, and whether the next is due soon.
    fn on_frame(&mut self) -> Result<bool, BarError> {
        if self.area_looked.elapsed() >= LOOK_AT_SCREEN && self.drag.is_none() && self.flight.is_none() {
            self.look_at_screen()?;
        }
        let wanted = *self.shared.view.lock().unwrap();
        if self.shown != Some(wanted) {
            if self.content == Content::Idle && self.drag.is_none() {
                self.look_at_screen()?;
            }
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
            self.relayout();
            // A window that came up since may be over it.
            let above = ConfigureWindowAux::new().stack_mode(StackMode::ABOVE);
            self.window.conn.configure_window(self.window.id, &above).map_err(failed)?;
        }

        if self.content == Content::Idle {
            if self.drag.is_none() {
                let reach = self.idle_reach();
                self.idle_hovered = self.pointer.is_some_and(|(x, y)| reach.contains(x, y));
                self.hovered = self.idle_hovered.then_some(HoverTarget::Start);
            }
        } else {
            self.hovered = self.pointer.and_then(|(x, y)| self.hit_test(x, y));
        }

        if let Some(flight) = self.flight {
            let progress = (flight.started.elapsed().as_secs_f64() / FLIGHT.as_secs_f64()).min(1.0);
            let eased = 1.0 - (1.0 - progress).powi(3);
            let between = |from: i32, to: i32| from + (f64::from(to - from) * eased).round() as i32;
            self.move_to((between(flight.from.0, flight.to.0), between(flight.from.1, flight.to.1)))?;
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
        self.set_reach()?;

        let is_moving = self.content.is_animated()
            || self.flight.is_some()
            || self.drag.is_some()
            || self.width != width
            || self.height != height
            || self.hovered.is_some();
        let clock = self.recorded();
        if is_moving || self.exposed || self.last_size != (self.width, self.height) || self.clock_drawn != clock {
            self.exposed = false;
            self.last_size = (self.width, self.height);
            self.clock_drawn = clock;
            self.draw()?;
        }
        // One more after the last, which shows it at rest.
        self.exposed |= is_moving;
        Ok(is_moving)
    }

    /// Another screen, another panel along its edge, or another size of text.
    fn look_at_screen(&mut self) -> Result<(), BarError> {
        self.area_looked = Instant::now();
        self.area = self.window.area();
        let home = self.home();
        self.move_to(home)
    }

    /// Only the bar itself takes clicks, and only when there is something to click.
    fn set_reach(&mut self) -> Result<(), BarError> {
        let region = match &self.content {
            Content::Idle => Some(self.idle_reach()),
            content if content.is_interactive() => Some(self.capsule_rect()),
            _ => None,
        };
        let reach = region.map(|region| self.in_pixels(region));
        if reach != self.reach {
            self.reach = reach;
            self.window.set_region(SK::INPUT, reach.as_slice())?;
            if reach.is_none() {
                self.pointer = None;
            }
        }
        Ok(())
    }

    fn in_pixels(&self, rect: Rect) -> Rectangle {
        let pixels = |points: f32| (f64::from(points) * self.window.scale).round() as i32;
        let (left, top) = (pixels(rect.left).max(0), pixels(rect.top).max(0));
        let (right, bottom) = (pixels(rect.right).min(self.surface.width()), pixels(rect.bottom).min(self.surface.height()));
        Rectangle { x: left as i16, y: top as i16, width: (right - left).max(0) as u16, height: (bottom - top).max(0) as u16 }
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

    fn on_drag(&mut self, pointer: (i32, i32)) -> Result<(), BarError> {
        let Some(mut drag) = self.drag else { return Ok(()) };
        let reach = (f64::from(DRAG_START) * self.window.scale) as i32;
        drag.moved |= (pointer.0 - drag.start.0).abs() >= reach || (pointer.1 - drag.start.1).abs() >= reach;
        self.drag = Some(drag);
        if drag.moved { self.move_to((pointer.0 - drag.grab.0, pointer.1 - drag.grab.1)) } else { Ok(()) }
    }

    fn on_release(&mut self, pointer: (i32, i32)) -> Result<(), BarError> {
        let drag = self.drag.take();
        if drag.is_some_and(|drag| drag.moved) {
            return self.land(pointer);
        }
        let action = match self.pointer.and_then(|(x, y)| self.hit_test(x, y)) {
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
        Ok(())
    }

    /// The nearest place takes it. It glides there from exactly where the hand left it.
    fn land(&mut self, pointer: (i32, i32)) -> Result<(), BarError> {
        self.area = self.window.area();
        let before = self.capsule_rect();
        let bar_x = bar_x_of(dock_for(pointer, self.area, self.at_top()));
        self.shared.bar_x.store(bar_x, Ordering::Relaxed);
        (self.on_moved)(bar_x);
        let after = self.capsule_rect();
        let pixels = |points: f32| (f64::from(points) * self.window.scale).round() as i32;
        let from = (self.origin.0 + pixels(before.left - after.left), self.origin.1 + pixels(before.top - after.top));
        self.move_to(from)?;
        self.pointer = None;
        self.flight = Some(Flight { from, to: self.home(), started: Instant::now() });
        Ok(())
    }

    fn draw(&mut self) -> Result<(), BarError> {
        {
            let pen = Pen { on: Context::new(&self.surface).map_err(failed)?, state: self };
            pen.on.set_operator(Operator::Source);
            pen.on.set_source_rgba(0.0, 0.0, 0.0, 0.0);
            pen.on.paint().map_err(failed)?;
            pen.on.set_operator(Operator::Over);
            pen.on.scale(self.window.scale, self.window.scale);
            pen.draw();
            pen.on.status().map_err(failed)?;
        }
        self.put_on_screen()
    }

    fn put_on_screen(&mut self) -> Result<(), BarError> {
        self.surface.flush();
        let (width, height, stride) = (self.surface.width() as usize, self.surface.height() as usize, self.surface.stride() as usize);
        let Window { conn, id, gc, is_blended, .. } = &self.window;
        let data = self.surface.data().map_err(failed)?;
        if !*is_blended {
            let solid = solid_rows(&data, width, height, stride);
            conn.shape_rectangles(SO::SET, SK::BOUNDING, ClipOrdering::UNSORTED, *id, 0, 0, &solid).map_err(failed)?;
        }
        // As many rows at a time as one request may hold.
        let rows = ((conn.maximum_request_bytes().saturating_sub(64)) / stride).clamp(1, height);
        for top in (0..height).step_by(rows) {
            let part = &data[top * stride..(top + rows).min(height) * stride];
            let count = (part.len() / stride) as u16;
            conn.put_image(ImageFormat::Z_PIXMAP, *id, *gc, width as u16, count, 0, top as i16, 0, 32, part).map_err(failed)?;
        }
        Ok(())
    }
}

/// What is more there than not, as runs along the rows.
fn solid_rows(data: &[u8], width: usize, height: usize, stride: usize) -> Vec<Rectangle> {
    let is_solid = |x: usize, y: usize| {
        let at = y * stride + x * 4;
        u32::from_ne_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]]) >> 24 > 100
    };
    let mut runs = Vec::new();
    for y in 0..height {
        let mut start = None;
        for x in 0..=width {
            match (x < width && is_solid(x, y), start) {
                (true, None) => start = Some(x),
                (false, Some(from)) => {
                    runs.push(Rectangle { x: from as i16, y: y as i16, width: (x - from) as u16, height: 1 });
                    start = None;
                }
                _ => {}
            }
        }
    }
    runs
}

fn inside(capsule: Rect, part: Rect) -> Rect {
    Rect {
        left: capsule.left + part.left,
        top: capsule.top + part.top,
        right: capsule.left + part.right,
        bottom: capsule.top + part.bottom,
    }
}

/// A text of this size, centred in a row of this height.
fn centred_y(top: f32, row: f32, height: f32) -> f64 {
    f64::from(top + (row - height) / 2.0)
}

/// Draws one frame. What cannot be drawn is left out: the surface keeps the error (`Context::status`).
struct Pen<'a> {
    on: Context,
    state: &'a State,
}

impl Pen<'_> {
    fn ink(&self, rgb: Rgb, alpha: f64) {
        let part = |shift: u32| f64::from((rgb >> shift) & 0xFF) / 255.0;
        self.on.set_source_rgba(part(16), part(8), part(0), alpha);
    }

    fn round(&self, rect: Rect, radius: f64) {
        use std::f64::consts::{FRAC_PI_2, PI};
        let (left, top, right, bottom) = (f64::from(rect.left), f64::from(rect.top), f64::from(rect.right), f64::from(rect.bottom));
        let radius = radius.min((right - left) / 2.0).min((bottom - top) / 2.0).max(0.0);
        self.on.new_sub_path();
        self.on.arc(right - radius, top + radius, radius, -FRAC_PI_2, 0.0);
        self.on.arc(right - radius, bottom - radius, radius, 0.0, FRAC_PI_2);
        self.on.arc(left + radius, bottom - radius, radius, FRAC_PI_2, PI);
        self.on.arc(left + radius, top + radius, radius, PI, PI + FRAC_PI_2);
        self.on.close_path();
    }

    fn fill_round(&self, rect: Rect, radius: f64, rgb: Rgb, alpha: f64) {
        self.ink(rgb, alpha);
        self.round(rect, radius);
        let _ = self.on.fill();
    }

    fn stroke_round(&self, rect: Rect, radius: f64, rgb: Rgb, alpha: f64) {
        self.ink(rgb, alpha);
        self.round(rect, radius);
        self.on.set_line_width(1.0);
        let _ = self.on.stroke();
    }

    fn lines(&self, points: &[(f64, f64)], rgb: Rgb, width: f64) {
        let Some((first, rest)) = points.split_first() else { return };
        self.ink(rgb, 1.0);
        self.on.set_line_width(width);
        self.on.move_to(first.0, first.1);
        for (x, y) in rest {
            self.on.line_to(*x, *y);
        }
        let _ = self.on.stroke();
    }

    fn write(&self, layout: &pango::Layout, x: f64, y: f64, rgb: Rgb) {
        self.ink(rgb, 1.0);
        self.on.move_to(x, y);
        pangocairo::functions::show_layout(&self.on, layout);
    }

    fn write_in_row(&self, text: &str, x: f32, top: f32, row: f32, size: f64, rgb: Rgb) {
        let layout = self.state.text_layout(text, size, true, None);
        let height = layout.pixel_size().1 as f32;
        self.write(&layout, f64::from(x), centred_y(top, row, height), rgb);
    }

    fn draw(&self) {
        let state = self.state;
        let capsule = state.capsule_rect();
        let is_card = state.height > f64::from(PILL_HEIGHT) + 20.0;
        let radius = if is_card { f64::from(CARD_RADIUS) } else { (state.height.min(state.width) / 2.0).min(8.0) };
        if state.content == Content::Idle && !state.idle_hovered && state.height.min(state.width) < f64::from(PILL_HEIGHT) / 2.0 {
            self.fill_round(capsule, radius, PILL, 0.55);
            self.stroke_round(capsule, radius, EDGE, 0.28);
            return;
        }
        self.fill_round(capsule, radius, PILL, 0.98);
        self.stroke_round(capsule, radius, EDGE, 0.14);
        if (state.width - f64::from(state.target_size().0)).abs() >= 4.0 {
            return;
        }
        match &state.content {
            Content::Idle => match state.recorded() {
                Some(seconds) => self.draw_clock(capsule, seconds),
                None if state.idle_hovered => {
                    self.draw_mic(capsule);
                    self.draw_bubble(capsule, Label::Hint.text(state.locale));
                }
                None => {}
            },
            Content::Level { hands_free } => self.draw_level(capsule, *hands_free),
            Content::Dots => self.draw_dots(capsule),
            Content::Message { text, tone, .. } => self.draw_message(capsule, text, *tone),
        }
    }

    fn draw_mic(&self, capsule: Rect) {
        let (x, y) = (f64::from(capsule.left + capsule.right) / 2.0, f64::from(capsule.top + capsule.bottom) / 2.0);
        let body = Rect { left: (x - 2.5) as f32, top: (y - 7.0) as f32, right: (x + 2.5) as f32, bottom: (y + 2.0) as f32 };
        self.fill_round(body, 2.5, WHITE, 1.0);
        let cup = [(-5.0, -1.0), (-5.0, 1.0), (-3.0, 4.0), (0.0, 5.0), (3.0, 4.0), (5.0, 1.0), (5.0, -1.0)];
        self.lines(&cup.map(|(dx, dy)| (x + dx, y + dy)), WHITE, 1.2);
        self.lines(&[(x, y + 5.0), (x, y + 8.0)], WHITE, 1.2);
    }

    /// A meeting being written down.
    fn draw_clock(&self, capsule: Rect, seconds: u64) {
        self.fill_round(inside(capsule, RECORDING_DOT), f64::from(RECORDING_DOT.right - RECORDING_DOT.left) / 2.0, AMBER, 1.0);
        self.write_in_row(&clock(seconds), capsule.left + RECORDING_TEXT_X, capsule.top, PILL_HEIGHT, 12.0, WHITE);
        if self.state.idle_hovered {
            self.draw_bubble(capsule, Label::Meeting.text(self.state.locale));
        }
    }

    /// One line over the pill, or under it when the bar is at the top.
    fn draw_bubble(&self, capsule: Rect, text: &str) {
        if self.state.drag.is_some_and(|drag| drag.moved) {
            return;
        }
        let width = self.state.measure(text, 12.5, true, None).0 + PADDING * 2.0;
        let left = capsule_left((capsule.left + capsule.right) / 2.0, width);
        let top = if self.state.at_top() { capsule.bottom + HINT_GAP } else { capsule.top - HINT_GAP - HINT_HEIGHT };
        let bubble = Rect { left, top, right: left + width, bottom: top + HINT_HEIGHT };
        self.fill_round(bubble, f64::from(HINT_HEIGHT) / 2.0, PILL, 0.98);
        self.stroke_round(bubble, f64::from(HINT_HEIGHT) / 2.0, EDGE, 0.14);
        self.write_in_row(text, left + PADDING, top, HINT_HEIGHT, 12.5, WHITE);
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
        for (index, level) in self.state.bars.heights().iter().enumerate() {
            let height = MIN_HEIGHT + level * (MAX_HEIGHT - MIN_HEIGHT);
            let x = start + index as f32 * (BAR_WIDTH + BAR_GAP);
            let bar = Rect { left: x, top: middle - height / 2.0, right: x + BAR_WIDTH, bottom: middle + height / 2.0 };
            self.fill_round(bar, f64::from(BAR_WIDTH) / 2.0, CREAM, 1.0);
        }
        // The words heard so far, where they cannot be written in place.
        let live = self.state.shared.live.lock().unwrap().clone();
        if !live.is_empty() {
            self.draw_bubble(capsule, &live);
        }
        if hands_free {
            let cancel = inside(capsule, CANCEL_BUTTON);
            let fill = if self.state.hovered == Some(HoverTarget::Cancel) { RAISED_HOVER } else { RAISED };
            self.fill_round(cancel, f64::from(cancel.bottom - cancel.top) / 2.0, fill, 1.0);
            self.draw_cross(cancel);
            let finish = inside(capsule, FINISH_BUTTON);
            let fill = if self.state.hovered == Some(HoverTarget::Finish) { CREAM_HOVER } else { CREAM };
            self.fill_round(finish, f64::from(finish.bottom - finish.top) / 2.0, fill, 1.0);
            let (x, y) = (f64::from(finish.left + finish.right) / 2.0, f64::from(finish.top + finish.bottom) / 2.0);
            self.lines(&[(x - 3.5, y), (x - 1.0, y + 2.5), (x + 3.5, y - 3.0)], BLACK, 1.5);
        }
    }

    fn draw_dots(&self, capsule: Rect) {
        const RADIUS: f32 = 2.0;
        const SPACING: f32 = 8.0;
        let time = self.state.view_started.elapsed().as_secs_f32();
        let (center_x, center_y) = ((capsule.left + capsule.right) / 2.0, (capsule.top + capsule.bottom) / 2.0);
        for index in 0..3 {
            let pulse = 0.5 + 0.5 * (time * 5.0 - index as f32 * 0.7).sin();
            let x = center_x + (index as f32 - 1.0) * SPACING;
            let dot = Rect { left: x - RADIUS, top: center_y - RADIUS, right: x + RADIUS, bottom: center_y + RADIUS };
            self.fill_round(dot, f64::from(RADIUS), WHITE, f64::from(0.3 + 0.7 * pulse));
        }
    }

    fn draw_message(&self, capsule: Rect, text: &str, tone: Tone) {
        let Some(layout) = &self.state.layout else { return };
        if !text.is_empty() {
            if tone == Tone::Error {
                let (x, y) = (f64::from(capsule.left + PADDING) + WARNING_ROOM, f64::from(capsule.top + layout.text_y) + 9.0);
                self.lines(&[(x - 6.0, y + 5.0), (x, y - 6.0), (x + 6.0, y + 5.0), (x - 6.0, y + 5.0)], AMBER, 1.3);
                self.lines(&[(x, y - 2.0), (x, y + 2.0)], AMBER, 1.3);
            }
            let words = self.state.text_layout(text, 13.0, false, Some(TEXT_MAX_WIDTH));
            self.write(&words, f64::from(capsule.left + layout.text_x), f64::from(capsule.top + layout.text_y), WHITE);
        }
        for (index, button) in layout.buttons.iter().enumerate() {
            let hovered = self.state.hovered == Some(HoverTarget::Button(index));
            let (fill, ink) = match (button.spec.primary, hovered) {
                (true, false) => (CREAM, BLACK),
                (true, true) => (CREAM_HOVER, BLACK),
                (false, false) => (RAISED, WHITE),
                (false, true) => (RAISED_HOVER, WHITE),
            };
            let rect = inside(capsule, button.rect);
            self.fill_round(rect, f64::from(BUTTON_HEIGHT) / 2.0, fill, 1.0);
            self.write_in_row(button.spec.label, capsule.left + button.text_x, rect.top, BUTTON_HEIGHT, 12.5, ink);
        }
        if let Some(close) = layout.close {
            let rect = inside(capsule, close);
            if self.state.hovered == Some(HoverTarget::Close) {
                self.fill_round(rect, f64::from(rect.bottom - rect.top) / 2.0, RAISED_HOVER, 1.0);
            }
            self.draw_cross(rect);
        }
    }

    fn draw_cross(&self, rect: Rect) {
        let (x, y) = (f64::from(rect.left + rect.right) / 2.0, f64::from(rect.top + rect.bottom) / 2.0);
        self.lines(&[(x - 3.5, y - 3.5), (x + 3.5, y + 3.5)], WHITE, 1.4);
        self.lines(&[(x + 3.5, y - 3.5), (x - 3.5, y + 3.5)], WHITE, 1.4);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEFT: Area = Area { left: 0, top: 0, right: 1920, bottom: 1080 };
    const RIGHT: Area = Area { left: 1920, top: 0, right: 3840, bottom: 1080 };

    #[test]
    fn it_stands_on_the_screen_the_pointer_is_on() {
        let screens = [(true, LEFT), (false, RIGHT)];
        assert_eq!(choose_monitor(&screens, (2000, 500)), Some(RIGHT));
        assert_eq!(choose_monitor(&screens, (5000, 500)), Some(LEFT), "the main one when the pointer is on none");
        assert_eq!(choose_monitor(&[], (0, 0)), None);
    }

    #[test]
    fn it_keeps_off_the_panels_of_the_desktop() {
        let work = Area { left: 70, top: 27, right: 3840, bottom: 1080 };
        assert_eq!(within(LEFT, work), Area { left: 70, top: 27, right: 1920, bottom: 1080 });
        assert_eq!(within(RIGHT, Area { left: 0, top: 27, right: 1920, bottom: 1080 }), RIGHT, "not reached by the work area at all");
    }

    #[test]
    fn it_is_as_large_as_the_desktops_own_text() {
        assert_eq!(scale_from("Xcursor.size:\t24\nXft.dpi:\t192\n"), 2.0);
        assert_eq!(scale_from("Xft.dpi: 120"), 1.25);
        assert_eq!(scale_from(""), 1.0);
        assert_eq!(scale_from("Xft.dpi: 10"), 1.0, "never smaller than it is drawn");
    }

    #[test]
    fn without_blending_the_window_is_cut_to_what_is_drawn() {
        let clear = 0u32.to_ne_bytes();
        let full = 0xFF15_3A2A_u32.to_ne_bytes();
        let data: Vec<u8> = [clear, full, full, clear, clear, clear, clear, full].concat();
        let runs = solid_rows(&data, 4, 2, 16);
        assert_eq!(runs, [Rectangle { x: 1, y: 0, width: 2, height: 1 }, Rectangle { x: 3, y: 1, width: 1, height: 1 }]);
    }
}
