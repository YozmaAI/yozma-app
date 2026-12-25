//! The Win32 side of the bar. Software Direct2D into a layered window: no GPU memory, per-pixel
//! transparency, and no animation timer running unless something is actually moving.

use crate::layout::{
    Area, BUTTON_HEIGHT, CANCEL_BUTTON, CANVAS_HEIGHT, CANVAS_WIDTH, CARD_RADIUS, Content, DRAG_START, Dock, EDGE_GAP, FINISH_BUTTON,
    HANDS_FREE_WIDTH, HINT_GAP, HINT_HEIGHT, IDLE_HEIGHT, IDLE_WIDTH, LISTENING_WIDTH, LIVE_MAX_CHARS, LevelBars, MIC_WIDTH, MessageLayout,
    PADDING, PILL_HEIGHT, PROCESSING_WIDTH, RECORDING_DOT, RECORDING_TEXT_X, Rect, TEXT_MAX_WIDTH, Tone, bar_x_of, canvas_origin,
    capsule_left, capsule_x, clock, content_for, dock_for, dock_of, idle_size, lay_out_message, listening_width, live_tail,
};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU16, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{COLORREF, HMODULE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D_RECT_F, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ELLIPSE, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_FEATURE_LEVEL_DEFAULT, D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_RENDER_TARGET_USAGE_GDI_COMPATIBLE,
    D2D1_ROUNDED_RECT, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, D2D1CreateFactory, ID2D1DCRenderTarget, ID2D1Factory, ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_FONT_WEIGHT_NORMAL,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_NEAR, DWRITE_TEXT_METRICS,
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, IDWriteTextLayout,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
    DeleteDC, DeleteObject, GetMonitorInfoW, HBITMAP, HDC, HGDIOBJ, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromWindow, SelectObject,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor, MDT_EFFECTIVE_DPI, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent};
use windows::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DispatchMessageW, GWL_EXSTYLE, GetCursorPos, GetForegroundWindow, GetMessageW,
    GetWindowLongPtrW, HWND_TOPMOST, IDC_ARROW, IDC_HAND, IDC_SIZEALL, KillTimer, LoadCursorW, MA_NOACTIVATE, MSG, PostMessageW,
    PostQuitMessage, RegisterClassW, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetCursor, SetTimer, SetWindowLongPtrW,
    SetWindowPos, ShowWindow, TranslateMessage, ULW_ALPHA, UpdateLayeredWindow, WM_APP, WM_CAPTURECHANGED, WM_DESTROY, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_SETCURSOR, WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::{HSTRING, Result, w};
use windows_numerics::Vector2;
use yozma_core::Locale;
use yozma_core::ports::{BarAction, BarSink, BarView};
use yozma_core::settings::{BAR_X_MIDDLE, BarPosition};
use yozma_core::strings::Label;

/// Lives in the common controls headers, which nothing else here needs.
const WM_MOUSELEAVE: u32 = 0x02A3;
const WM_YOZMA_UPDATE: u32 = WM_APP + 1;
const WM_YOZMA_QUIT: u32 = WM_APP + 2;
const TIMER_ANIMATE: usize = 1;
const TIMER_HOVER: usize = 2;
const ANIMATE_MS: u32 = 33;
const HOVER_POLL_MS: u32 = 200;
/// Each frame covers this share of the remaining distance to the new capsule size.
const SIZE_EASE: f32 = 0.35;

// The bar sits on an arbitrary background, so it is always the deep green block, in light and dark
// mode alike. The thin edge keeps it visible on a dark wallpaper or window.
const BLACK: u32 = 0x111111;
/** The site's deep green (#153a2a): the same pill the home page draws. Clay is the warning sign. */
const PILL: u32 = 0x153A2A;
const RAISED: u32 = 0x27604A;
const RAISED_HOVER: u32 = 0x3C6F5B;
const EDGE: u32 = 0xFDFBF7;
const AMBER: u32 = 0xD96B43;
const CREAM: u32 = 0xFDFBF7;
const CREAM_HOVER: u32 = 0xF5F2EA;
const WHITE: u32 = 0xFDFBF7;
const MUTED: u32 = 0xA0AEA5;

// Segoe MDL2 Assets, which every Windows 10 and 11 has: icons the system already draws.
const ICON_MIC: &str = "\u{E720}";
const ICON_CANCEL: &str = "\u{E711}";
const ICON_CHECK: &str = "\u{E73E}";
const ICON_WARNING: &str = "\u{E7BA}";

fn color(rgb: u32, alpha: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: ((rgb >> 16) & 0xFF) as f32 / 255.0, g: ((rgb >> 8) & 0xFF) as f32 / 255.0, b: (rgb & 0xFF) as f32 / 255.0, a: alpha }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

struct Shared {
    view: Mutex<(BarView, Locale)>,
    /// Bits of an f32. The audio side only stores; the window reads it once per frame.
    level: AtomicU32,
    hwnd: AtomicIsize,
    at_top: AtomicBool,
    /// Which of its three places it is in. See `dock_of`.
    bar_x: AtomicU16,
    /// The words heard so far, over the listening pill. The level animation repaints every frame
    /// while listening, so storing them is enough.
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

/// Handle to the bar. The window lives on its own thread with its own message loop.
pub struct Bar {
    shared: Arc<Shared>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Bar {
    /// `on_moved` hears where the person put the bar down, to be there next time too.
    pub fn start(on_action: impl Fn(BarAction) + Send + 'static, on_moved: impl Fn(u16) + Send + 'static) -> Result<Self> {
        let shared = Arc::new(Shared {
            view: Mutex::new((BarView::Idle, Locale::default())),
            level: AtomicU32::new(0),
            hwnd: AtomicIsize::new(0),
            at_top: AtomicBool::new(false),
            bar_x: AtomicU16::new(BAR_X_MIDDLE),
            live: Mutex::new(String::new()),
            meeting: Mutex::new(None),
        });
        let for_thread = shared.clone();
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("yozma-bar".into())
            .spawn(move || run(for_thread, Box::new(on_action), Box::new(on_moved), ready_tx))
            .expect("spawning the bar thread");
        ready_rx.recv().unwrap_or_else(|_| Err(windows::core::Error::from_thread()))?;
        Ok(Self { shared, thread: Some(thread) })
    }

    pub fn meeting_sign(&self) -> MeetingSign {
        MeetingSign(self.shared.clone())
    }

    fn poke(&self, message: u32) {
        let hwnd = HWND(self.shared.hwnd.load(Ordering::SeqCst) as *mut _);
        let _ = unsafe { PostMessageW(Some(hwnd), message, WPARAM(0), LPARAM(0)) };
    }
}

impl BarSink for Bar {
    fn show(&self, view: BarView) {
        // Whatever was heard belongs to the listening view; anything after it starts clean.
        if !matches!(view, BarView::Listening { warning: None, .. }) {
            self.shared.live.lock().unwrap().clear();
        }
        self.shared.view.lock().unwrap().0 = view;
        self.poke(WM_YOZMA_UPDATE);
    }

    fn live(&self, text: &str) {
        *self.shared.live.lock().unwrap() = live_tail(text, LIVE_MAX_CHARS);
    }

    fn level(&self, level: f32) {
        self.shared.level.store(level.to_bits(), Ordering::Relaxed);
    }

    fn set_locale(&self, locale: Locale) {
        self.shared.view.lock().unwrap().1 = locale;
        self.poke(WM_YOZMA_UPDATE);
    }

    fn set_position(&self, position: BarPosition, x: u16) {
        self.shared.at_top.store(position == BarPosition::Top, Ordering::Relaxed);
        self.shared.bar_x.store(x, Ordering::Relaxed);
        self.poke(WM_YOZMA_UPDATE);
    }
}

impl Drop for Bar {
    fn drop(&mut self) {
        self.poke(WM_YOZMA_QUIT);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// The off-screen surface: a 32-bit DIB with a Direct2D target bound to it.
struct Surface {
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    bits: *mut core::ffi::c_void,
    width: i32,
    height: i32,
}

impl Surface {
    fn new(width: i32, height: i32) -> Result<Self> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            let dc = CreateCompatibleDC(None);
            let mut bits = std::ptr::null_mut();
            let bitmap = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
            let previous = SelectObject(dc, HGDIOBJ(bitmap.0));
            Ok(Self { dc, bitmap, previous, bits, width, height })
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.previous);
            let _ = DeleteObject(HGDIOBJ(self.bitmap.0));
            let _ = DeleteDC(self.dc);
        }
    }
}

struct Painter {
    write: IDWriteFactory,
    target: ID2D1DCRenderTarget,
    text_format: IDWriteTextFormat,
    message_format: IDWriteTextFormat,
    button_format: IDWriteTextFormat,
    icon_format: IDWriteTextFormat,
    brush: ID2D1SolidColorBrush,
}

impl Painter {
    fn new(dpi: f32) -> Result<Self> {
        unsafe {
            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let properties = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: dpi,
                dpiY: dpi,
                usage: D2D1_RENDER_TARGET_USAGE_GDI_COMPATIBLE,
                minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
            };
            let target = factory.CreateDCRenderTarget(&properties)?;
            // Sub-pixel text cannot be blended onto a transparent surface.
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            target.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            let write: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let make_format = |family: windows::core::PCWSTR, weight, size, alignment| -> Result<IDWriteTextFormat> {
                let format =
                    write.CreateTextFormat(family, None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!(""))?;
                format.SetParagraphAlignment(alignment)?;
                Ok(format)
            };
            let ui = w!("Segoe UI");
            let text_format = make_format(ui, DWRITE_FONT_WEIGHT_MEDIUM, 12.5, DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            let message_format = make_format(ui, DWRITE_FONT_WEIGHT_SEMI_BOLD, 13.0, DWRITE_PARAGRAPH_ALIGNMENT_NEAR)?;
            let button_format = make_format(ui, DWRITE_FONT_WEIGHT_SEMI_BOLD, 12.5, DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            let icon_format = make_format(w!("Segoe MDL2 Assets"), DWRITE_FONT_WEIGHT_NORMAL, 10.0, DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            let brush = target.CreateSolidColorBrush(&color(WHITE, 1.0), None)?;
            Ok(Self { write, target, text_format, message_format, button_format, icon_format, brush })
        }
    }

    fn layout(&self, text: &str, format: &IDWriteTextFormat, height: f32) -> Result<(IDWriteTextLayout, f32)> {
        unsafe {
            let layout = self.write.CreateTextLayout(&wide(text), format, CANVAS_WIDTH, height)?;
            let mut metrics = DWRITE_TEXT_METRICS::default();
            layout.GetMetrics(&mut metrics)?;
            Ok((layout, metrics.widthIncludingTrailingWhitespace))
        }
    }

    fn set_color(&self, rgb: u32, alpha: f32) {
        unsafe { self.brush.SetColor(&color(rgb, alpha)) };
    }

    fn fill_round(&self, area: Rect, radius: f32, rgb: u32, alpha: f32) {
        self.set_color(rgb, alpha);
        let rect = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F { left: area.left, top: area.top, right: area.right, bottom: area.bottom },
            radiusX: radius,
            radiusY: radius,
        };
        unsafe { self.target.FillRoundedRectangle(&rect, &self.brush) };
    }

    /// Wraps at the width a line may take. Returns the width and height it really came to.
    fn wrapped(&self, text: &str, format: &IDWriteTextFormat) -> Result<(IDWriteTextLayout, f32, f32)> {
        unsafe {
            let layout = self.write.CreateTextLayout(&wide(text), format, TEXT_MAX_WIDTH, CANVAS_HEIGHT)?;
            let mut metrics = DWRITE_TEXT_METRICS::default();
            layout.GetMetrics(&mut metrics)?;
            Ok((layout, metrics.width, metrics.height))
        }
    }

    fn stroke_round(&self, area: Rect, radius: f32, rgb: u32, alpha: f32) {
        self.set_color(rgb, alpha);
        let rect = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F { left: area.left + 0.5, top: area.top + 0.5, right: area.right - 0.5, bottom: area.bottom - 0.5 },
            radiusX: radius,
            radiusY: radius,
        };
        unsafe { self.target.DrawRoundedRectangle(&rect, &self.brush, 1.0, None) };
    }

    /// One system icon, centered on a spot.
    fn draw_icon(&self, icon: &str, area: Rect, rgb: u32) {
        if let Ok((layout, width)) = self.layout(icon, &self.icon_format, area.bottom - area.top) {
            self.draw_layout(&layout, area.left + (area.right - area.left - width) / 2.0, area.top, rgb);
        }
    }

    fn draw_layout(&self, layout: &IDWriteTextLayout, x: f32, y: f32, rgb: u32) {
        self.set_color(rgb, 1.0);
        unsafe {
            self.target.DrawTextLayout(Vector2 { X: x, Y: y }, layout, &self.brush, D2D1_DRAW_TEXT_OPTIONS_NONE);
        }
    }
}

struct State {
    hwnd: HWND,
    shared: Arc<Shared>,
    on_action: Box<dyn Fn(BarAction) + Send>,
    on_moved: Box<dyn Fn(u16) + Send>,
    painter: Painter,
    surface: Surface,
    dpi: f32,
    /// The monitor's area the bar was last placed on.
    work: RECT,
    /// Top-left of the canvas on the virtual screen.
    origin: POINT,
    /// The middle of the capsule on the canvas. Off the canvas's middle only near a screen's side.
    /// On its way home after being let go.
    flight: Option<Flight>,
    drag: Option<Drag>,
    content: Content,
    locale: Locale,
    layout: Option<MessageLayout>,
    width: f32,
    height: f32,
    bars: LevelBars,
    view_started: Instant,
    animating: bool,
    hover_polling: bool,
    idle_hovered: bool,
    /// The time on the meeting's clock, as last drawn.
    clock_drawn: Option<u64>,
    hovered_action: Option<HoverTarget>,
    tracking_mouse: bool,
    transparent: bool,
}

/// A press on the idle bar. It is a click until the hand moves.
#[derive(Debug, Clone, Copy)]
struct Drag {
    start: POINT,
    /// From the canvas's corner to the pointer, so that the bar does not jump under the hand.
    grab: POINT,
    moved: bool,
}

/// How long a bar let go takes to reach its place.
const FLIGHT: Duration = Duration::from_millis(220);

#[derive(Debug, Clone, Copy)]
struct Flight {
    from: POINT,
    to: POINT,
    started: Instant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HoverTarget {
    Button(usize),
    Close,
    Start,
    Cancel,
    Finish,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn monitor_placement() -> (RECT, f32) {
    unsafe {
        let monitor = MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(monitor, &mut info);
        let (mut dpi_x, mut dpi_y) = (96, 96);
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
        (info.rcWork, dpi_x as f32)
    }
}

impl State {
    fn scale(&self) -> f32 {
        self.dpi / 96.0
    }

    /// Follows the window the user is working in, across monitors and DPI changes.
    fn place(&mut self) -> Result<()> {
        let (work, dpi) = monitor_placement();
        if (dpi - self.dpi).abs() > f32::EPSILON {
            self.dpi = dpi;
            self.painter = Painter::new(dpi)?;
            let scale = self.scale();
            self.surface = Surface::new((CANVAS_WIDTH * scale).ceil() as i32, (CANVAS_HEIGHT * scale).ceil() as i32)?;
            self.relayout()?;
        }
        self.work = work;
        let home = self.home();
        match &mut self.flight {
            Some(flight) => flight.to = home,
            None => self.origin = home,
        }
        Ok(())
    }

    fn dock(&self) -> Dock {
        dock_of(self.shared.bar_x.load(Ordering::Relaxed))
    }

    fn area(&self) -> Area {
        Area { left: self.work.left, top: self.work.top, right: self.work.right, bottom: self.work.bottom }
    }

    /// Where the canvas stands when the bar is in its place.
    fn home(&self) -> POINT {
        let scale = self.scale();
        let canvas = ((CANVAS_WIDTH * scale).ceil() as i32, (CANVAS_HEIGHT * scale).ceil() as i32);
        let position = if self.at_top() { BarPosition::Top } else { BarPosition::Bottom };
        let (x, y) = canvas_origin(self.dock(), self.area(), canvas, scale, position);
        POINT { x, y }
    }

    /// The mic is the one thing with nothing else to do with a press and a move: every other view
    /// has buttons that a slipping hand must not be taken away from.
    fn on_press(&mut self) {
        let mut cursor = POINT::default();
        if self.content != Content::Idle || !self.idle_hovered || unsafe { GetCursorPos(&mut cursor) }.is_err() {
            return;
        }
        self.flight = None;
        self.drag = Some(Drag { start: cursor, grab: POINT { x: cursor.x - self.origin.x, y: cursor.y - self.origin.y }, moved: false });
        unsafe { SetCapture(self.hwnd) };
    }

    fn on_drag(&mut self) -> Result<()> {
        let mut cursor = POINT::default();
        let Some(drag) = &mut self.drag else {
            return Ok(());
        };
        if unsafe { GetCursorPos(&mut cursor) }.is_err() {
            return Ok(());
        }
        let scale = self.dpi / 96.0;
        let reach = (DRAG_START * scale) as i32;
        drag.moved |= (cursor.x - drag.start.x).abs() >= reach || (cursor.y - drag.start.y).abs() >= reach;
        if !drag.moved {
            return Ok(());
        }
        self.origin = POINT { x: cursor.x - drag.grab.x, y: cursor.y - drag.grab.y };
        // The capture keeps WM_SETCURSOR from coming while the bar is being carried.
        unsafe {
            if let Ok(arrows) = LoadCursorW(None, IDC_SIZEALL) {
                SetCursor(Some(arrows));
            }
        }
        self.paint()
    }

    /// Whether what ended was a real carry rather than the start of a click. Safe to call anytime.
    fn finish_drag(&mut self) -> bool {
        let Some(drag) = self.drag.take() else {
            return false;
        };
        unsafe {
            let _ = ReleaseCapture();
        }
        if drag.moved {
            self.land();
        }
        drag.moved
    }

    /// The nearest place takes it. It glides there from exactly where the hand left it.
    fn land(&mut self) {
        let mut cursor = POINT::default();
        if unsafe { GetCursorPos(&mut cursor) }.is_err() {
            cursor = self.origin;
        }
        let before = self.capsule_rect();
        let dock = dock_for((cursor.x, cursor.y), self.area(), self.at_top());
        let bar_x = bar_x_of(dock);
        self.shared.bar_x.store(bar_x, Ordering::Relaxed);
        (self.on_moved)(bar_x);
        let after = self.capsule_rect();
        let scale = self.scale();
        self.origin.x += ((before.left - after.left) * scale) as i32;
        self.origin.y += ((before.top - after.top) * scale) as i32;
        self.flight = Some(Flight { from: self.origin, to: self.home(), started: Instant::now() });
        self.sync_timers();
    }

    fn carrying(&self) -> bool {
        self.drag.is_some_and(|drag| drag.moved)
    }

    fn set_transparent(&mut self, transparent: bool) {
        if transparent == self.transparent {
            return;
        }
        self.transparent = transparent;
        unsafe {
            let style = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
            let flag = WS_EX_TRANSPARENT.0 as isize;
            SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, if transparent { style | flag } else { style & !flag });
        }
    }

    fn relayout(&mut self) -> Result<()> {
        self.layout = None;
        if let Content::Message { text, buttons, .. } = &self.content {
            let text_size = if text.is_empty() {
                (0.0, 0.0)
            } else {
                let (_, width, height) = self.painter.wrapped(text, &self.painter.message_format)?;
                (width, height)
            };
            let mut widths = Vec::with_capacity(buttons.len());
            for button in buttons {
                widths.push(self.painter.layout(button.label, &self.painter.button_format, BUTTON_HEIGHT)?.1);
            }
            self.layout = lay_out_message(&self.content, text_size, &widths);
        }
        Ok(())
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

    /// For how many seconds a meeting has been written down, if one is.
    fn recorded(&self) -> Option<u64> {
        self.shared.meeting.lock().unwrap().map(|since| since.elapsed().as_secs())
    }

    fn at_top(&self) -> bool {
        self.shared.at_top.load(Ordering::Relaxed)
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
        self.capsule_of(self.width, self.height)
    }

    /// Covers the bar at rest and the mic it turns into, so that turning into it cannot take the
    /// pointer off it and make it turn back.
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

    fn update_view(&mut self) -> Result<()> {
        // A dictation may start with the other hand: the bar is needed where it is.
        self.finish_drag();
        let (view, locale) = *self.shared.view.lock().unwrap();
        let was_idle = self.content == Content::Idle;
        self.locale = locale;
        self.content = content_for(view, locale);
        self.view_started = Instant::now();
        self.idle_hovered = false;
        self.hovered_action = None;
        if matches!(self.content, Content::Level { .. }) {
            self.bars.reset();
            self.shared.level.store(0f32.to_bits(), Ordering::Relaxed);
        }
        if was_idle {
            self.place()?;
        }
        self.relayout()?;
        self.set_transparent(!self.content.is_interactive());
        // Other always-on-top windows may have come along since the last dictation.
        unsafe {
            let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
        self.sync_timers();
        self.paint()
    }

    fn needs_animation(&self) -> bool {
        let (width, height) = self.target_size();
        self.flight.is_some() || self.content.is_animated() || (self.width - width).abs() > 0.5 || (self.height - height).abs() > 0.5
    }

    fn sync_timers(&mut self) {
        let animate = self.needs_animation();
        if animate != self.animating {
            self.animating = animate;
            unsafe {
                if animate {
                    SetTimer(Some(self.hwnd), TIMER_ANIMATE, ANIMATE_MS, None);
                } else {
                    let _ = KillTimer(Some(self.hwnd), TIMER_ANIMATE);
                }
            }
        }
        let poll = self.content == Content::Idle;
        if poll != self.hover_polling {
            self.hover_polling = poll;
            unsafe {
                if poll {
                    SetTimer(Some(self.hwnd), TIMER_HOVER, HOVER_POLL_MS, None);
                } else {
                    let _ = KillTimer(Some(self.hwnd), TIMER_HOVER);
                }
            }
        }
    }

    fn on_animate(&mut self) -> Result<()> {
        let (width, height) = self.target_size();
        self.width += (width - self.width) * SIZE_EASE;
        self.height += (height - self.height) * SIZE_EASE;
        if (self.width - width).abs() <= 0.5 {
            self.width = width;
        }
        if (self.height - height).abs() <= 0.5 {
            self.height = height;
        }
        if let Some(flight) = self.flight {
            let progress = (flight.started.elapsed().as_secs_f32() / FLIGHT.as_secs_f32()).min(1.0);
            let eased = 1.0 - (1.0 - progress).powi(3);
            self.origin.x = flight.from.x + ((flight.to.x - flight.from.x) as f32 * eased) as i32;
            self.origin.y = flight.from.y + ((flight.to.y - flight.from.y) as f32 * eased) as i32;
            if progress >= 1.0 {
                self.origin = flight.to;
                self.flight = None;
            }
        }
        self.bars.set_level(f32::from_bits(self.shared.level.load(Ordering::Relaxed)));
        self.bars.advance();
        self.paint()?;
        self.sync_timers();
        Ok(())
    }

    /// The idle bar lets every click through, so the cursor is looked at instead of listened to.
    fn on_hover_poll(&mut self) -> Result<()> {
        let clock = self.recorded();
        if clock != self.clock_drawn {
            self.clock_drawn = clock;
            self.sync_timers();
            self.paint()?;
        }
        let mut cursor = POINT::default();
        // A hand drifting off the bar while carrying it must not make it let go.
        if self.drag.is_some() || unsafe { GetCursorPos(&mut cursor) }.is_err() {
            return Ok(());
        }
        let (x, y) = self.to_canvas(cursor.x, cursor.y);
        let hovered = self.idle_reach().contains(x, y);
        if hovered != self.idle_hovered {
            self.idle_hovered = hovered;
            // Clicks fall through the idle bar, except on the mic while the pointer is on it.
            self.set_transparent(!hovered);
            self.hovered_action = hovered.then_some(HoverTarget::Start);
            self.sync_timers();
            // The clock keeps its size under the pointer, so nothing else would draw its hint.
            if clock.is_some() {
                self.paint()?;
            }
        }
        Ok(())
    }

    fn to_canvas(&self, screen_x: i32, screen_y: i32) -> (f32, f32) {
        let scale = self.scale();
        ((screen_x - self.origin.x) as f32 / scale, (screen_y - self.origin.y) as f32 / scale)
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

    fn on_mouse_move(&mut self, x: f32, y: f32) -> Result<()> {
        if !self.tracking_mouse {
            let mut track =
                TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.hwnd, dwHoverTime: 0 };
            self.tracking_mouse = unsafe { TrackMouseEvent(&mut track) }.is_ok();
        }
        let hovered = self.hit_test(x, y);
        if hovered != self.hovered_action {
            self.hovered_action = hovered;
            self.paint()?;
        }
        Ok(())
    }

    fn on_click(&mut self, x: f32, y: f32) {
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

    fn render(&mut self) -> Result<()> {
        let bounds = RECT { left: 0, top: 0, right: self.surface.width, bottom: self.surface.height };
        unsafe {
            self.painter.target.BindDC(self.surface.dc, &bounds)?;
            self.painter.target.BeginDraw();
            self.painter.target.Clear(Some(&color(0, 0.0)));
        }
        self.draw();
        unsafe { self.painter.target.EndDraw(None, None) }
    }

    fn paint(&mut self) -> Result<()> {
        self.render()?;
        unsafe {
            let position = self.origin;
            let size = SIZE { cx: self.surface.width, cy: self.surface.height };
            let source = POINT::default();
            let blend =
                BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
            UpdateLayeredWindow(
                self.hwnd,
                None,
                Some(&position),
                Some(&size),
                Some(self.surface.dc),
                Some(&source),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )?;
        }
        Ok(())
    }

    fn draw(&self) {
        let capsule = self.capsule_rect();
        let is_card = self.height > PILL_HEIGHT + 20.0;
        // A rounded block, not a pill: this is one of the shapes that makes the bar ours.
        let radius = if is_card { CARD_RADIUS } else { (self.height.min(self.width) / 2.0).min(8.0) };
        let painter = &self.painter;
        let settled = (self.width - self.target_size().0).abs() < 4.0;

        if self.content == Content::Idle && !self.idle_hovered && self.height.min(self.width) < PILL_HEIGHT / 2.0 {
            painter.fill_round(capsule, radius, PILL, 0.55);
            painter.stroke_round(capsule, radius, EDGE, 0.28);
            return;
        }
        painter.fill_round(capsule, radius, PILL, 0.98);
        painter.stroke_round(capsule, radius, EDGE, 0.14);
        if !settled {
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

    /// The mic, and over it the one thing worth knowing.
    fn draw_idle_hover(&self, capsule: Rect) {
        let painter = &self.painter;
        painter.draw_icon(ICON_MIC, capsule, WHITE);
        self.draw_bubble(capsule, Label::Hint.text(self.locale));
    }

    /// A meeting being written down.
    fn draw_clock(&self, capsule: Rect, seconds: u64) {
        let painter = &self.painter;
        painter.fill_round(inside(capsule, RECORDING_DOT), (RECORDING_DOT.right - RECORDING_DOT.left) / 2.0, AMBER, 1.0);
        if let Ok((layout, _)) = painter.layout(&clock(seconds), &painter.text_format, PILL_HEIGHT) {
            painter.draw_layout(&layout, capsule.left + RECORDING_TEXT_X, capsule.top, WHITE);
        }
        if self.idle_hovered {
            self.draw_bubble(capsule, Label::Meeting.text(self.locale));
        }
    }

    /// One line over the pill, or under it when the bar is at the top.
    fn draw_bubble(&self, capsule: Rect, text: &str) {
        if self.carrying() {
            return;
        }
        let painter = &self.painter;
        if let Ok((layout, width)) = painter.layout(text, &painter.text_format, HINT_HEIGHT) {
            let bubble_width = width + PADDING * 2.0;
            let left = capsule_left((capsule.left + capsule.right) / 2.0, bubble_width);
            let top = if self.at_top() { capsule.bottom + HINT_GAP } else { capsule.top - HINT_GAP - HINT_HEIGHT };
            let bubble = Rect { left, top, right: left + bubble_width, bottom: top + HINT_HEIGHT };
            painter.fill_round(bubble, HINT_HEIGHT / 2.0, PILL, 0.98);
            painter.stroke_round(bubble, HINT_HEIGHT / 2.0, EDGE, 0.14);
            painter.draw_layout(&layout, left + PADDING, top, WHITE);
        }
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
        let painter = &self.painter;
        let total = LevelBars::COUNT as f32 * (BAR_WIDTH + BAR_GAP) - BAR_GAP;
        let room = if hands_free { HANDS_FREE_WIDTH } else { LISTENING_WIDTH };
        let start = capsule.left + (room - total) / 2.0;
        let middle = (capsule.top + capsule.bottom) / 2.0;
        for (index, level) in self.bars.heights().iter().enumerate() {
            let height = MIN_HEIGHT + level * (MAX_HEIGHT - MIN_HEIGHT);
            let x = start + index as f32 * (BAR_WIDTH + BAR_GAP);
            let bar = Rect { left: x, top: middle - height / 2.0, right: x + BAR_WIDTH, bottom: middle + height / 2.0 };
            painter.fill_round(bar, BAR_WIDTH / 2.0, CREAM, 1.0);
        }
        self.draw_live(capsule);
        if hands_free {
            let cancel = inside(capsule, CANCEL_BUTTON);
            let hovered = self.hovered_action == Some(HoverTarget::Cancel);
            painter.fill_round(cancel, (cancel.bottom - cancel.top) / 2.0, if hovered { RAISED_HOVER } else { RAISED }, 1.0);
            painter.draw_icon(ICON_CANCEL, cancel, WHITE);
            let finish = inside(capsule, FINISH_BUTTON);
            let hovered = self.hovered_action == Some(HoverTarget::Finish);
            painter.fill_round(finish, (finish.bottom - finish.top) / 2.0, if hovered { CREAM_HOVER } else { CREAM }, 1.0);
            painter.draw_icon(ICON_CHECK, finish, BLACK);
        }
    }

    fn draw_dots(&self, capsule: Rect) {
        const RADIUS: f32 = 2.0;
        const SPACING: f32 = 8.0;
        let painter = &self.painter;
        let time = self.view_started.elapsed().as_secs_f32();
        let center_x = (capsule.left + capsule.right) / 2.0;
        let center_y = (capsule.top + capsule.bottom) / 2.0;
        for index in 0..3 {
            let phase = time * 5.0 - index as f32 * 0.7;
            let pulse = 0.5 + 0.5 * phase.sin();
            painter.set_color(WHITE, 0.3 + 0.7 * pulse);
            let ellipse = D2D1_ELLIPSE {
                point: Vector2 { X: center_x + (index as f32 - 1.0) * SPACING, Y: center_y },
                radiusX: RADIUS,
                radiusY: RADIUS,
            };
            unsafe { painter.target.FillEllipse(&ellipse, &painter.brush) };
        }
    }

    fn draw_message(&self, capsule: Rect, text: &str, tone: Tone) {
        let painter = &self.painter;
        let Some(layout) = &self.layout else {
            return;
        };
        if !text.is_empty()
            && let Ok((text_layout, _, _)) = painter.wrapped(text, &painter.message_format)
        {
            if tone == Tone::Error {
                let sign = Rect {
                    left: capsule.left + PADDING,
                    top: capsule.top + layout.text_y,
                    right: capsule.left + layout.text_x - 6.0,
                    bottom: capsule.top + layout.text_y + 18.0,
                };
                painter.draw_icon(ICON_WARNING, sign, AMBER);
            }
            painter.draw_layout(&text_layout, capsule.left + layout.text_x, capsule.top + layout.text_y, WHITE);
        }
        for (index, button) in layout.buttons.iter().enumerate() {
            let rect = button.rect;
            let hovered = self.hovered_action == Some(HoverTarget::Button(index));
            let (fill, ink) = match (button.spec.primary, hovered) {
                (true, false) => (CREAM, BLACK),
                (true, true) => (CREAM_HOVER, BLACK),
                (false, false) => (RAISED, WHITE),
                (false, true) => (RAISED_HOVER, WHITE),
            };
            painter.fill_round(inside(capsule, rect), 7.0, fill, 1.0);
            if let Ok((label, _)) = painter.layout(button.spec.label, &painter.button_format, BUTTON_HEIGHT) {
                painter.draw_layout(&label, capsule.left + button.text_x, capsule.top + rect.top, ink);
            }
        }
        if let Some(close) = layout.close {
            let area = inside(capsule, close);
            let hovered = self.hovered_action == Some(HoverTarget::Close);
            if hovered {
                painter.fill_round(area, (close.bottom - close.top) / 2.0, RAISED, 1.0);
            }
            painter.stroke_round(area, (close.bottom - close.top) / 2.0, MUTED, 0.8);
            painter.draw_icon(ICON_CANCEL, area, WHITE);
        }
    }
}

/// What a view looks like, drawn into memory with no window on screen, for looking at it without
/// taking a picture of someone's desktop. Blue, green, red and alpha, top row first.
pub struct Preview {
    pub width: i32,
    pub height: i32,
    pub bgra: Vec<u8>,
}

/// `recorded` is for how many seconds a meeting has been written down.
pub fn render_preview(view: BarView, locale: Locale, level: f32, hovered: bool, at_top: bool, recorded: Option<u64>) -> Result<Preview> {
    let shared = Arc::new(Shared {
        view: Mutex::new((view, locale)),
        level: AtomicU32::new(level.to_bits()),
        hwnd: AtomicIsize::new(0),
        at_top: AtomicBool::new(at_top),
        bar_x: AtomicU16::new(BAR_X_MIDDLE),
        live: Mutex::new(String::new()),
        meeting: Mutex::new(recorded.and_then(|seconds| Instant::now().checked_sub(Duration::from_secs(seconds)))),
    });
    let width = CANVAS_WIDTH.ceil() as i32;
    let height = CANVAS_HEIGHT.ceil() as i32;
    let mut state = State {
        hwnd: HWND::default(),
        shared,
        on_action: Box::new(|_| {}),
        on_moved: Box::new(|_| {}),
        painter: Painter::new(96.0)?,
        surface: Surface::new(width, height)?,
        dpi: 96.0,
        work: RECT::default(),
        origin: POINT::default(),
        flight: None,
        drag: None,
        content: content_for(view, locale),
        locale,
        layout: None,
        width: IDLE_WIDTH,
        height: IDLE_HEIGHT,
        bars: LevelBars::default(),
        view_started: Instant::now(),
        animating: false,
        hover_polling: false,
        idle_hovered: hovered,
        clock_drawn: None,
        hovered_action: None,
        tracking_mouse: false,
        transparent: true,
    };
    state.relayout()?;
    (state.width, state.height) = state.target_size();
    state.bars.set_level(level);
    for _ in 0..40 {
        state.bars.advance();
    }
    state.render()?;
    let length = width as usize * height as usize * 4;
    // SAFETY: the surface's DIB is exactly this size and stays alive until `state` is dropped.
    let bgra = unsafe { std::slice::from_raw_parts(state.surface.bits as *const u8, length) }.to_vec();
    Ok(Preview { width, height, bgra })
}

/// A rectangle laid out relative to the capsule, on the canvas.
fn inside(capsule: Rect, rect: Rect) -> Rect {
    Rect {
        left: capsule.left + rect.left,
        top: capsule.top + rect.top,
        right: capsule.left + rect.right,
        bottom: capsule.top + rect.bottom,
    }
}

fn with_state<R>(work: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.with(|cell| cell.try_borrow_mut().ok().and_then(|mut slot| slot.as_mut().map(work)))
}

fn canvas_point(lparam: LPARAM, scale: f32) -> (f32, f32) {
    let x = (lparam.0 & 0xFFFF) as i16 as f32;
    let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
    (x / scale, y / scale)
}

fn report(result: Result<()>) {
    if let Err(error) = result {
        log::warn!("bar: {error}");
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        // The heart of the bar: clicks here must not move focus away from the user's window.
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_YOZMA_UPDATE => {
            with_state(|state| report(state.update_view()));
            LRESULT(0)
        }
        WM_YOZMA_QUIT | WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        WM_TIMER => {
            with_state(|state| match wparam.0 {
                TIMER_ANIMATE => report(state.on_animate()),
                TIMER_HOVER => report(state.on_hover_poll()),
                _ => {}
            });
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            with_state(|state| {
                if state.drag.is_some() {
                    report(state.on_drag());
                } else {
                    let (x, y) = canvas_point(lparam, state.scale());
                    report(state.on_mouse_move(x, y));
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            with_state(State::on_press);
            LRESULT(0)
        }
        // Something else took the mouse. What the hand did until now stands.
        WM_CAPTURECHANGED => {
            with_state(State::finish_drag);
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            with_state(|state| {
                state.tracking_mouse = false;
                state.hovered_action = None;
                report(state.paint());
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            with_state(|state| {
                if !state.finish_drag() {
                    let (x, y) = canvas_point(lparam, state.scale());
                    state.on_click(x, y);
                }
            });
            LRESULT(0)
        }
        WM_SETCURSOR => {
            let over_button = with_state(|state| state.hovered_action.is_some()).unwrap_or(false);
            unsafe {
                if let Ok(cursor) = LoadCursorW(None, if over_button { IDC_HAND } else { IDC_ARROW }) {
                    SetCursor(Some(cursor));
                }
            }
            LRESULT(1)
        }
        // SAFETY: forwarding the unmodified arguments we were given.
        _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
}

fn create_window() -> Result<HWND> {
    unsafe {
        // Sharp text on high-DPI screens. Fails harmlessly if the host already chose an awareness.
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

        let module: HMODULE = GetModuleHandleW(None)?;
        let class = w!("YozmaBar");
        let window_class = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(window_proc),
            hInstance: module.into(),
            lpszClassName: class,
            ..Default::default()
        };
        RegisterClassW(&window_class);
        let title = HSTRING::from("Yozma Bar");
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
            class,
            &title,
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            Some(module.into()),
            None,
        )?;
        Ok(hwnd)
    }
}

fn run(
    shared: Arc<Shared>,
    on_action: Box<dyn Fn(BarAction) + Send>,
    on_moved: Box<dyn Fn(u16) + Send>,
    ready: std::sync::mpsc::Sender<Result<()>>,
) {
    let setup = (|| -> Result<()> {
        let hwnd = create_window()?;
        shared.hwnd.store(hwnd.0 as isize, Ordering::SeqCst);
        let (_, dpi) = monitor_placement();
        let scale = dpi / 96.0;
        let surface = Surface::new((CANVAS_WIDTH * scale).ceil() as i32, (CANVAS_HEIGHT * scale).ceil() as i32)?;
        let painter = Painter::new(dpi)?;
        let (view, locale) = *shared.view.lock().unwrap();
        let mut state = State {
            hwnd,
            shared: shared.clone(),
            on_action,
            on_moved,
            painter,
            surface,
            dpi,
            work: RECT::default(),
            origin: POINT::default(),
            flight: None,
            drag: None,
            content: content_for(view, locale),
            locale,
            layout: None,
            width: IDLE_WIDTH,
            height: IDLE_HEIGHT,
            bars: LevelBars::default(),
            view_started: Instant::now(),
            animating: false,
            hover_polling: false,
            idle_hovered: false,
            clock_drawn: None,
            hovered_action: None,
            tracking_mouse: false,
            transparent: true,
        };
        state.place()?;
        state.paint()?;
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
        state.sync_timers();
        STATE.with_borrow_mut(|slot| *slot = Some(state));
        Ok(())
    })();
    let failed = setup.is_err();
    let _ = ready.send(setup);
    if failed {
        return;
    }

    let mut message = MSG::default();
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.as_bool() {
        unsafe {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    STATE.with_borrow_mut(|slot| *slot = None);
}
