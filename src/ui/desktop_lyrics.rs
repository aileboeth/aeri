//! Desktop lyrics: the line being sung in a see-through window of its own, above the other
//! windows, so the lyrics can be read over any app or game. Pointing at it shows a bar with
//! the player's buttons and how the lyrics look; its background drags it, its sides resize it.
//! Locked, it lets every click through to what's under it, but for a small pill that shows
//! while the pointer is on it, to unlock it.
//!
//! Turned on and locked from the player bar, Now playing's ⋯ menu (see `nowplaying`), the
//! command palette, or the tray icon's menu.
//!
//! Only OpenGL can make the window see-through, and but for Windows only when the app's first
//! window was made so: there the setting takes effect from the next start (see `main`). On
//! Wayland the app opens an X11 window instead, which can be placed and kept above the others.

mod line;

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use egui::{Color32, Pos2, Rect, ResizeDirection, Sense, Ui, Vec2, ViewportBuilder, ViewportCommand, ViewportId, pos2, vec2};

use self::line::{Ink, Look, Place, Sung};
use super::App;
use super::widgets;
use crate::theme::{self, icon};

// Decisions that are easy to change.

/// The window's width the first time, in points; its height goes by the text.
const WIDTH: f32 = 720.0;
const MIN_WIDTH: f32 = 320.0;
/// Above the work area's bottom, the first time: clear of a taskbar or dock.
const BOTTOM_GAP: f32 = 40.0;
/// The line's text size in points: min, max, step, and the first one.
pub const TEXT: (f32, f32, f32) = (18.0, 72.0, 1.0);
pub const TEXT_DEFAULT: f32 = 30.0;
/// The A− and A+ buttons' step, in points.
const TEXT_BUTTON_STEP: f32 = 2.0;
const RADIUS: f32 = 14.0;
/// Its sides, where a drag resizes the window.
const EDGE: f32 = 8.0;
/// The room over the lyrics for the bar.
const BAR: f32 = 36.0;
/// The bar and the pill stay this long after the pointer last moved, in seconds.
const LINGER: f64 = 1.8;
/// The pill of a locked window.
const PILL: Vec2 = vec2(72.0, 28.0);
/// A translation's, or the next line's, size against the line's.
const SUB: f32 = 0.56;
/// A line comes up this long before it's sung, so it's there to read.
const LEAD: f64 = 0.2;
/// A line comes in, and the one before goes out, in this long.
const COME: f64 = 0.5;
const GO: f64 = 0.3;
/// A break at least this long between two lines shows three dots that fill up.
const BREAK: f64 = 6.0;

/// Text that isn't sung: the song's name, and what's under the line, dimmer.
const PLAIN: Color32 = Color32::from_rgba_premultiplied(230, 230, 230, 230);
const UNDER: Color32 = Color32::from_rgba_premultiplied(199, 199, 199, 199);
/// Paused, the lyrics fade by this.
const PAUSED: f32 = 0.82;

/// The window's height with text of `text` points: the bar's room, then the line with its
/// translation.
fn height_for(text: f32) -> f32 {
    (BAR + text * 1.5 + text * SUB * 1.5 + 2.0 + 10.0).round()
}

static SEE_THROUGH: AtomicBool = AtomicBool::new(false);

/// The lyrics' window can be see-through in this run. Set once by `main`, before the app's
/// own window opens.
pub fn set_see_through(on: bool) {
    SEE_THROUGH.store(on, Ordering::Relaxed);
}

pub fn see_through() -> bool {
    SEE_THROUGH.load(Ordering::Relaxed)
}

pub(super) struct DesktopLyrics {
    pub on: bool,
    /// Clicks go through it.
    pub locked: bool,
    /// The line's text size, in points.
    pub text: f32,
    /// A hard dark edge around the letters, for a busy background.
    pub outline: bool,
    /// Its outer top-left, in points, and its width, where it was last.
    place: Option<Pos2>,
    width: f32,
    /// Where this opening started. The builder keeps it so egui doesn't move the window
    /// back each frame while it's dragged or resized.
    opened: Option<(Option<Pos2>, Vec2)>,
    #[cfg(windows)]
    window: native::Window,
    /// The song and source shown, its line, the line before, and when it changed.
    shown: (u64, Option<usize>, Option<usize>, f64),
    /// Where the pointer is on the window, and when it last moved, in egui's time.
    pointer: Option<Pos2>,
    moved_at: f64,
    /// Points to the window's pixels.
    ppp: f32,
}

impl DesktopLyrics {
    pub fn load(get: impl Fn(&str) -> Option<String>) -> Self {
        let rect = get("desktop_lyrics_rect").and_then(|v| {
            let n: Vec<f32> = v.split(',').filter_map(|x| x.trim().parse().ok()).collect();
            (n.len() == 4 && n.iter().all(|x| x.is_finite())).then(|| (pos2(n[0], n[1]), n[2].max(MIN_WIDTH)))
        });
        let on = |k: &str| get(k).is_some_and(|v| v == "1");
        DesktopLyrics {
            on: on("desktop_lyrics"),
            locked: on("desktop_lyrics_locked"),
            // By another name than the outline that used to be on for everyone.
            outline: on("desktop_lyrics_edge"),
            text: get("desktop_lyrics_text").and_then(|v| v.parse::<f32>().ok()).filter(|v| v.is_finite()).unwrap_or(TEXT_DEFAULT).clamp(TEXT.0, TEXT.1),
            place: rect.map(|r| r.0),
            width: rect.map_or(WIDTH, |r| r.1),
            opened: None,
            #[cfg(windows)]
            window: Default::default(),
            shown: (0, None, None, f64::NEG_INFINITY),
            pointer: None,
            moved_at: f64::NEG_INFINITY,
            ppp: 1.0,
        }
    }

    pub fn save(&self, storage: &mut dyn eframe::Storage) {
        let b = |on: bool| if on { "1" } else { "0" }.to_owned();
        storage.set_string("desktop_lyrics", b(self.on));
        storage.set_string("desktop_lyrics_locked", b(self.locked));
        storage.set_string("desktop_lyrics_text", format!("{}", self.text));
        storage.set_string("desktop_lyrics_edge", b(self.outline));
        if let Some(p) = self.place {
            storage.set_string("desktop_lyrics_rect", format!("{},{},{},{}", p.x, p.y, self.width, self.height()));
        }
    }

    /// Turned on, it shows only from the next start: the window it needs is made then.
    pub fn needs_restart(&self) -> bool {
        self.on && (!see_through() || (crate::wayland_session() && crate::wayland_window()))
    }

    fn height(&self) -> f32 {
        height_for(self.text.round())
    }

    /// The pointer moved on it a moment ago, or rests on the locked window's pill.
    fn pointed(&self, now: f64) -> bool {
        self.pointer.is_some() && (now - self.moved_at < LINGER || self.locked && self.on_pill() || super::dev_var("YTM_LYRICS_POINTER").is_some())
    }

    fn on_pill(&self) -> bool {
        self.pointer.is_some_and(|p| pill(self.width).expand(4.0).contains(p))
    }
}

/// Where a locked window's pill is, in a window `width` wide.
fn pill(width: f32) -> Rect {
    Rect::from_center_size(pos2(width / 2.0, 4.0 + PILL.y / 2.0), PILL)
}

/// Shows where the lyrics' window can be: OpenGL draws the app.
pub fn available() -> bool {
    crate::renderer::active() == crate::renderer::Renderer::OpenGl
}

/// Turns them on or off, saying so where that has to wait for the next start.
pub(super) fn toggle(app: &mut App) {
    app.desktop_lyrics.on = !app.desktop_lyrics.on;
    if app.desktop_lyrics.needs_restart() {
        app.toast(crate::tr!("settings-desktop-lyrics-restart-desc"));
    }
}

/// The lyrics' window is up, whatever the app's own is doing.
pub(super) fn showing(app: &App) -> bool {
    app.desktop_lyrics.on && available() && app.current().is_some()
}

/// From `App::logic`: with every window hidden, eframe runs no `ui`, so this one would never
/// open for a song started from the tray. One pass is asked for; once it's open, it's in
/// sight, and the passes go on by themselves.
pub(super) fn open_while_hidden(app: &App, ctx: &egui::Context) {
    if app.window_hidden && showing(app) && app.desktop_lyrics.opened.is_none() {
        ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
        ctx.request_repaint();
    }
}

/// The lyrics' window. From `App::ui`, before the hidden window's early return: it stays
/// up with the app in the tray or minimized.
pub(super) fn show(app: &mut App, ctx: &egui::Context) {
    let id = ViewportId::from_hash_of("desktop-lyrics");
    if !showing(app) {
        app.desktop_lyrics.opened = None;
        #[cfg(windows)]
        {
            app.desktop_lyrics.window.watch(false, ctx, id);
            app.desktop_lyrics.window = Default::default();
        }
        return;
    }
    let now = ctx.input(|i| i.time);
    let d = &mut app.desktop_lyrics;
    // Locked, the window isn't told of the pointer: it's asked for.
    #[cfg(windows)]
    {
        if d.locked {
            let at = d.window.pointer().map(|p| (p.to_vec2() / d.ppp).to_pos2());
            if at != d.pointer {
                d.moved_at = now;
            }
            d.pointer = at;
        }
    }
    let through = d.locked && !(d.pointed(now) && d.on_pill());
    let size = vec2(d.width, d.height());
    let (start, size) = *d.opened.get_or_insert_with(|| (d.place.or_else(|| first_place(ctx, size)), size));
    let mut builder = ViewportBuilder::default()
        .with_title(crate::tr!("settings-desktop-lyrics"))
        .with_app_id("ytm-rs-lyrics")
        .with_inner_size(size)
        .with_min_inner_size(vec2(MIN_WIDTH, 60.0))
        .with_decorations(false)
        .with_resizable(true)
        .with_always_on_top()
        .with_taskbar(false)
        .with_transparent(true)
        // Not the keyboard: the user is in another app, reading along.
        .with_active(false)
        .with_mouse_passthrough(through);
    if let Some(p) = start {
        builder = builder.with_position(p);
    }
    let wait = ctx.show_viewport_immediate(id, builder, |ui, _| body(app, ui));
    #[cfg(windows)]
    {
        let d = &mut app.desktop_lyrics;
        d.window.settle(crate::tr!("settings-desktop-lyrics"));
        // After the window is found, so a locked one is watched even if no other frame comes.
        d.window.watch(d.locked, ctx, id);
    }
    let Some(wait) = wait else { return };
    if app.window_hidden {
        // eframe holds a minimized or hidden window to 10 fps, and this one is drawn in its
        // pass. Asked for by this one, which is in sight, the pass comes when it's due.
        ctx.request_repaint_after_for(wait, id);
    } else {
        super::pace::repaint_after(ctx, wait);
    }
}

/// What egui has no way to ask of the window: no shadow, border or line along its top, which
/// Windows gives a window without a frame and which would show around nothing; no old-style
/// title bar, which it draws over one cut to a region; no place in Alt+Tab; and a click on it
/// leaves the keyboard where it was.
#[cfg(windows)]
mod native {
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows::Win32::Graphics::Dwm::{DWMNCRP_DISABLED, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_NCRENDERING_POLICY, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DwmSetWindowAttribute};
    use windows::Win32::Graphics::Gdi::{CreateRectRgn, SetWindowRgn};
    use windows::Win32::System::Threading::GetCurrentProcessId;
    use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, GWL_EXSTYLE, GetCursorPos, GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, SetWindowLongPtrW, WM_NCACTIVATE, WM_NCDESTROY, WM_NCPAINT, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW};
    use windows::core::{HSTRING, PCWSTR};

    #[derive(Default)]
    pub struct Window {
        hwnd: Option<isize>,
        /// The size its region was last cut to.
        cut: (i32, i32),
        /// Where on the window, in its pixels, the pointer holds it as it's dragged.
        grab: Option<egui::Vec2>,
    }

    impl Window {
        /// Where the pointer is on the window, in its pixels, whether or not the window lets
        /// it through.
        pub fn pointer(&self) -> Option<egui::Pos2> {
            pointer(self.hwnd?)
        }

        /// Dragged along with the pointer while `held`: where the window goes now, in pixels.
        /// Windows' own way isn't for this one: egui only asks for it for a window that has
        /// the keyboard, which this one never takes.
        pub fn dragged_to(&mut self, held: bool) -> Option<egui::Pos2> {
            let Some(hwnd) = self.hwnd.filter(|_| held) else {
                self.grab = None;
                return None;
            };
            let (at, r) = (cursor()?, rect(hwnd)?);
            let grab = *self.grab.get_or_insert(at - r.min);
            Some(at - grab).filter(|to| *to != r.min)
        }

        /// While on, the window is drawn again as the pointer moves over it: one that lets the
        /// pointer through isn't told of it.
        pub fn watch(&self, on: bool, ctx: &egui::Context, id: egui::ViewportId) {
            use std::sync::Mutex;
            use std::sync::atomic::{AtomicBool, Ordering};
            static WATCHED: Mutex<isize> = Mutex::new(0);
            static RUNNING: AtomicBool = AtomicBool::new(false);
            let hwnd = self.hwnd.filter(|_| on).unwrap_or(0);
            *WATCHED.lock().unwrap() = hwnd;
            if hwnd == 0 || RUNNING.swap(true, Ordering::AcqRel) {
                return;
            }
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let mut last = None;
                loop {
                    std::thread::sleep(std::time::Duration::from_millis(60));
                    let watched = WATCHED.lock().unwrap();
                    if *watched == 0 {
                        // Under the lock, so one that's wanted again starts another.
                        RUNNING.store(false, Ordering::Release);
                        return;
                    }
                    let now = pointer(*watched);
                    drop(watched);
                    if now != last {
                        last = now;
                        ctx.request_repaint_of(id);
                    }
                }
            });
        }

        /// Every frame: winit writes the styles anew when the window is locked or unlocked.
        pub fn settle(&mut self, title: &str) {
            let Some(h) = self.hwnd.or_else(|| find(title)) else { return };
            let hwnd = HWND(h as *mut _);
            let mut r = RECT::default();
            // SAFETY: the app's own window, on its own thread; it's closed only by the app no
            // longer showing it, which forgets `hwnd`. The attributes point to values here, and
            // once set, the system owns the region.
            unsafe {
                if self.hwnd.is_none() {
                    self.hwnd = Some(h);
                    let _ = SetWindowSubclass(hwnd, Some(frameless), 1, 0);
                    let (policy, border, corners) = (DWMNCRP_DISABLED, DWMWA_COLOR_NONE, DWMWCP_DONOTROUND);
                    let _ = DwmSetWindowAttribute(hwnd, DWMWA_NCRENDERING_POLICY, &policy as *const _ as *const _, size_of_val(&policy) as u32);
                    let _ = DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, &border as *const _ as *const _, size_of_val(&border) as u32);
                    let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &corners as *const _ as *const _, size_of_val(&corners) as u32);
                }
                let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
                let want = style & !(WS_EX_APPWINDOW.0 as isize) | (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE).0 as isize;
                if style != want {
                    SetWindowLongPtrW(hwnd, GWL_EXSTYLE, want);
                }
                if GetWindowRect(hwnd, &mut r).is_ok() && self.cut != (r.right - r.left, r.bottom - r.top) {
                    self.cut = (r.right - r.left, r.bottom - r.top);
                    // Its top row of pixels isn't the app's to draw on.
                    SetWindowRgn(hwnd, Some(CreateRectRgn(0, 1, self.cut.0, self.cut.1)), true);
                }
            }
        }
    }

    /// Cut to a region, the window's frame is Windows' own to draw, not the desktop's: an
    /// old-style title bar and border over the lyrics as the window is locked. None of it is.
    unsafe extern "system" fn frameless(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM, id: usize, _: usize) -> LRESULT {
        // Not in the documentation, but what themed frames are drawn by.
        const WM_NCUAHDRAWCAPTION: u32 = 0xAE;
        const WM_NCUAHDRAWFRAME: u32 = 0xAF;
        const WM_MOUSELEAVE: u32 = 0x2A3;
        // SAFETY: called by Windows with the window's own message, passed on as it came but for
        // the lparam that has Windows leave the frame alone.
        unsafe {
            match msg {
                WM_NCPAINT | WM_NCUAHDRAWCAPTION | WM_NCUAHDRAWFRAME => return LRESULT(0),
                WM_NCACTIVATE => {
                    DefSubclassProc(hwnd, msg, wparam, LPARAM(-1));
                    return LRESULT(1);
                }
                // Dev hook: a test's pointer is only in the messages it sends. Windows sees the
                // real one elsewhere and says after each of them that it left.
                WM_MOUSELEAVE if super::super::dev_var("YTM_LYRICS_CURSOR").is_some() => return LRESULT(0),
                WM_NCDESTROY => {
                    let _ = RemoveWindowSubclass(hwnd, Some(frameless), id);
                }
                _ => {}
            }
            DefSubclassProc(hwnd, msg, wparam, lparam)
        }
    }

    fn pointer(hwnd: isize) -> Option<egui::Pos2> {
        // Dev hook: a test window has no pointer over it, so it says where one would be.
        if let Some(at) = super::super::dev_var("YTM_LYRICS_POINTER") {
            let (x, y) = at.split_once(',')?;
            return Some(egui::pos2(x.parse().ok()?, y.parse().ok()?));
        }
        let (p, r) = (cursor()?, rect(hwnd)?);
        let inside = (r.left()..r.right()).contains(&p.x) && (r.top()..r.bottom()).contains(&p.y);
        inside.then(|| (p - r.min).to_pos2())
    }

    /// Where the pointer is on the screen, in pixels.
    fn cursor() -> Option<egui::Pos2> {
        // Dev hook: a file that says so, for a test that leaves the real one alone.
        if let Some(file) = super::super::dev_var("YTM_LYRICS_CURSOR") {
            let at = std::fs::read_to_string(file).ok()?;
            let (x, y) = at.trim().split_once(',')?;
            return Some(egui::pos2(x.parse().ok()?, y.parse().ok()?));
        }
        let mut p = POINT::default();
        // SAFETY: it's ours to write to.
        unsafe { GetCursorPos(&mut p) }.ok()?;
        Some(egui::pos2(p.x as f32, p.y as f32))
    }

    /// Where the window is on the screen, in pixels.
    fn rect(hwnd: isize) -> Option<egui::Rect> {
        let mut r = RECT::default();
        // SAFETY: it's ours to write to; a window that's gone is an error.
        unsafe { GetWindowRect(HWND(hwnd as *mut _), &mut r) }.ok()?;
        Some(egui::Rect::from_min_max(egui::pos2(r.left as f32, r.top as f32), egui::pos2(r.right as f32, r.bottom as f32)))
    }

    /// This app's window called `title`.
    fn find(title: &str) -> Option<isize> {
        let title = HSTRING::from(title);
        let mut after = None;
        // SAFETY: plain lookups; `title` outlives them.
        unsafe {
            loop {
                let h = FindWindowExW(None, after, PCWSTR::null(), &title).ok()?;
                let mut pid = 0;
                GetWindowThreadProcessId(h, Some(&mut pid));
                if pid == GetCurrentProcessId() {
                    return Some(h.0 as isize);
                }
                after = Some(h);
            }
        }
    }
}

/// Between frames while something moves.
const FRAME: Duration = Duration::from_millis(16);

/// When a line that isn't up yet is looked at again: as it starts, but not so often that
/// it's drawn for nothing, nor so late that a seek goes unseen. `speed`: how much song goes
/// by each second.
fn until_next(lyrics: &crate::lyrics::Lyrics, t_ms: i32, speed: f64) -> Duration {
    let next = lyrics.lines.iter().map(|l| l.start).filter(|s| *s > t_ms).min();
    let ms = next.map_or(f64::INFINITY, |s| f64::from(s - t_ms) / speed.max(0.1));
    Duration::from_secs_f64((ms / 1000.0).clamp(0.05, 0.5))
}

/// Centered above the work area's bottom.
fn first_place(ctx: &egui::Context, size: Vec2) -> Option<Pos2> {
    let ppp = ctx.pixels_per_point();
    let area = crate::fullscreen::work_area()
        .map(|r| Rect::from_min_max((r.min.to_vec2() / ppp).to_pos2(), (r.max.to_vec2() / ppp).to_pos2()))
        .or_else(|| ctx.input(|i| i.viewport().monitor_size).map(|s| Rect::from_min_size(Pos2::ZERO, s)))?;
    Some(pos2(area.center().x - size.x / 2.0, area.bottom() - size.y - BOTTOM_GAP))
}

/// Draws the window's contents. Returns when it wants to be drawn again, if it does.
fn body(app: &mut App, ui: &mut Ui) -> Option<Duration> {
    let ctx = ui.ctx().clone();
    let r = ctx.content_rect();
    let now = ctx.input(|i| i.time);
    if ctx.input(|i| i.viewport().close_requested()) {
        app.desktop_lyrics.on = false;
    }
    let d = &mut app.desktop_lyrics;
    d.ppp = ctx.pixels_per_point();
    // Where it is now, to open there next time. Only once the system has placed it.
    if let Some(o) = ctx.input(|i| i.viewport().outer_rect).filter(|o| o.width() >= MIN_WIDTH * 0.5) {
        d.place = Some(o.min);
    }
    if let Some(i) = ctx.input(|i| i.viewport().inner_rect).filter(|i| i.width() >= MIN_WIDTH * 0.5) {
        d.width = i.width();
        if (i.height() - d.height()).abs() > 1.5 && !ctx.input(|i| i.pointer.any_down()) {
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(i.width(), d.height())));
        }
    }
    if !d.locked {
        let at = ctx.input(|i| i.pointer.hover_pos());
        #[cfg(windows)]
        let at = at.or_else(|| super::dev_var("YTM_LYRICS_POINTER").and_then(|_| d.window.pointer()).map(|p| (p.to_vec2() / d.ppp).to_pos2()));
        if at != d.pointer {
            d.moved_at = now;
        }
        d.pointer = at;
    }
    let (locked, pointed) = (d.locked, d.pointed(now));
    let bar = theme::anim_bool(&ctx, "desktop-lyrics-bar", pointed && !locked, 0.15);
    let pill = theme::anim_bool(&ctx, "desktop-lyrics-pill", pointed && locked, 0.15);
    if pointed {
        ctx.request_repaint_after(Duration::from_secs_f64((LINGER - (now - d.moved_at)).max(0.05)));
    }
    // Without a see-through window this one is black anyway: give it its background for good.
    let fill = if see_through() { bar } else { 1.0 };
    if fill > 0.0 {
        ui.painter().rect_filled(r.shrink(1.0), RADIUS, Color32::from_rgba_unmultiplied(18, 20, 32, (128.0 * fill) as u8));
    }
    // Dev hook: something under them, to see the lyrics over what isn't black in a screenshot.
    if let Some(back) = super::dev_var("YTM_LYRICS_BACK").and_then(crate::preset::hex) {
        ui.painter().rect_filled(r, 0.0, back);
    }
    let mut dragged = false;
    if !locked {
        dragged = moves(app, ui, r);
        // The wheel over it sizes the text: there's nothing in it to scroll.
        let wheel = ctx.input(|i| if i.pointer.hover_pos().is_some() { i.smooth_scroll_delta.y } else { 0.0 });
        if wheel != 0.0 {
            set_text(app, app.desktop_lyrics.text + wheel / 20.0);
        }
    }
    let wait = lyric(app, ui, Rect::from_min_max(pos2(r.left() + 16.0, r.top() + BAR), pos2(r.right() - 16.0, r.bottom())), now);
    if bar > 0.01 {
        controls(app, ui, r, bar);
    }
    if pill > 0.01 {
        locked_pill(app, ui, pill);
    }
    if dragged || [bar, pill].iter().any(|a| *a > 0.0 && *a < 1.0) { Some(FRAME) } else { wait }
}

/// Unlocked: its background drags the window, its sides resize it. Whether it's dragged now.
#[cfg_attr(not(windows), allow(unused_variables))]
fn moves(app: &mut App, ui: &mut Ui, r: Rect) -> bool {
    let ctx = ui.ctx().clone();
    let bg = ui.interact(r, egui::Id::unique("desktop-lyrics-move"), Sense::drag());
    #[cfg(windows)]
    {
        let d = &mut app.desktop_lyrics;
        if let Some(to) = d.window.dragged_to(bg.dragged()) {
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition((to.to_vec2() / d.ppp).to_pos2()));
        }
        if bg.dragged() {
            // It moves under the pointer, which so rests on it: the bar stays.
            d.moved_at = ctx.input(|i| i.time);
        }
    }
    #[cfg(not(windows))]
    if bg.drag_started() {
        ctx.send_viewport_cmd(ViewportCommand::StartDrag);
    }
    for (x, dir) in [(r.left()..=r.left() + EDGE, ResizeDirection::West), (r.right() - EDGE..=r.right(), ResizeDirection::East)] {
        let side = Rect::from_x_y_ranges(x, r.y_range());
        let edge = ui.interact(side, egui::Id::unique(("desktop-lyrics-edge", format!("{dir:?}"))), Sense::drag()).on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
        if edge.drag_started() {
            ctx.send_viewport_cmd(ViewportCommand::BeginResize(dir));
        }
    }
    bg.dragged()
}

/// Kept unrounded, so the wheel's small steps add up; drawn at whole points.
fn set_text(app: &mut App, size: f32) {
    app.desktop_lyrics.text = size.clamp(TEXT.0, TEXT.1);
}

enum Face {
    Icon(char),
    Text(&'static str),
}

/// A button of the bar or the pill, `shown` of the way in.
fn button(ui: &mut Ui, at: Rect, face: &Face, tip: &str, sense: Sense, shown: f32) -> egui::Response {
    let resp = ui.interact(at, egui::Id::unique(("desktop-lyrics-button", tip)), sense).on_hover_text(tip);
    let resp = widgets::named(resp, tip);
    let p = ui.painter();
    if resp.hovered() || resp.dragged() {
        p.rect_filled(at, 8.0, Color32::from_white_alpha((46.0 * shown) as u8));
    }
    let ink = Color32::from_white_alpha((if resp.hovered() { 255.0 } else { 220.0 } * shown) as u8);
    let (text, font) = match face {
        Face::Icon(c) => (c.to_string(), theme::icon_font(15.0)),
        Face::Text(t) => ((*t).to_owned(), theme::semibold(12.5)),
    };
    p.text(at.center(), egui::Align2::CENTER_CENTER, text, font, ink);
    resp
}

/// The bar over the lyrics: the player's buttons, the text's size, lock and close.
fn controls(app: &mut App, ui: &mut Ui, r: Rect, shown: f32) {
    #[derive(Clone, Copy)]
    enum Do {
        Prev,
        Toggle,
        Next,
        Smaller,
        Larger,
        Lock,
        Close,
    }
    let play = if app.playing() { (icon::PAUSE, tr!("ui-pause")) } else { (icon::PLAY, tr!("ui-play")) };
    let groups: [&[(Do, Face, &str)]; 3] = [
        &[(Do::Prev, Face::Icon(icon::SKIP_BACK), tr!("ui-previous")), (Do::Toggle, Face::Icon(play.0), play.1), (Do::Next, Face::Icon(icon::SKIP_FORWARD), tr!("ui-next"))],
        &[(Do::Smaller, Face::Text("A\u{2212}"), tr!("desktop-lyrics-smaller")), (Do::Larger, Face::Text("A+"), tr!("desktop-lyrics-larger"))],
        // In words: as a pin, it read as "keep on top".
        &[(Do::Lock, Face::Text(tr!("desktop-lyrics-lock-short")), tr!("desktop-lyrics-lock-tip")), (Do::Close, Face::Icon(icon::X), tr!("desktop-lyrics-hide"))],
    ];
    let width = |ui: &Ui, f: &Face| match f {
        Face::Icon(_) => 28.0,
        Face::Text(t) => ui.painter().layout_no_wrap((*t).to_owned(), theme::semibold(12.5), Color32::WHITE).size().x + 16.0,
    };
    const GAP: f32 = 9.0;
    let total: f32 = groups.iter().flat_map(|g| g.iter()).map(|(_, f, _)| width(ui, f)).sum::<f32>() + GAP * 2.0 + 16.0;
    let bar = Rect::from_center_size(pos2(r.center().x, r.top() + 4.0 + 15.0), vec2(total, 30.0));
    ui.painter().rect_filled(bar, 15.0, Color32::from_black_alpha((130.0 * shown) as u8));
    let mut x = bar.left() + 8.0;
    let mut done = None;
    for (i, group) in groups.iter().enumerate() {
        if i > 0 {
            ui.painter().vline(x + GAP / 2.0, bar.center().y - 7.0..=bar.center().y + 7.0, egui::Stroke::new(1.0, Color32::from_white_alpha((60.0 * shown) as u8)));
            x += GAP;
        }
        for (act, face, tip) in *group {
            let w = width(ui, face);
            if button(ui, Rect::from_min_size(pos2(x, bar.top() + 2.0), vec2(w, 26.0)), face, tip, Sense::click(), shown).clicked() {
                done = Some(*act);
            }
            x += w;
        }
    }
    let d = &mut app.desktop_lyrics;
    match done {
        None => {}
        Some(Do::Prev) => app.prev(),
        Some(Do::Toggle) => app.toggle(),
        Some(Do::Next) => app.next(),
        Some(Do::Smaller) => set_text(app, app.desktop_lyrics.text.round() - TEXT_BUTTON_STEP),
        Some(Do::Larger) => set_text(app, app.desktop_lyrics.text.round() + TEXT_BUTTON_STEP),
        Some(Do::Lock) => d.locked = true,
        Some(Do::Close) => d.on = false,
    }
}

/// On a locked window: its way out.
fn locked_pill(app: &mut App, ui: &mut Ui, shown: f32) {
    let r = pill(ui.ctx().content_rect().width());
    ui.painter().rect_filled(r, r.height() / 2.0, Color32::from_black_alpha((170.0 * shown) as u8));
    if button(ui, r.shrink(2.0), &Face::Text(crate::tr!("desktop-lyrics-unlock-short")), crate::tr!("desktop-lyrics-unlock"), Sense::click(), shown).clicked() {
        app.desktop_lyrics.locked = false;
    }
}

/// Text that isn't sung: the song's name, a translation, the next line.
fn flat(text: &str) -> Sung {
    line::sung(&crate::lyrics::Line { text: text.to_owned(), ..Default::default() }, None)
}

/// Past the end and a little back, for a line coming in.
fn settle(p: f64) -> f32 {
    let u = p.clamp(0.0, 1.0) as f32 - 1.0;
    1.0 + 2.1 * u * u * u + 1.1 * u * u
}

/// The line being sung, and under it its translation or the next one.
/// Before the first line (and for a song without synced lyrics) the song's name. Returns
/// when it wants to be drawn again, if it does.
fn lyric(app: &mut App, ui: &mut Ui, area: Rect, now: f64) -> Option<Duration> {
    let playing = app.playing();
    let pos = app.audio.status.position_smooth().as_secs_f64() - app.audio.status.lyric_latency().as_secs_f64();
    let speed = f64::from(app.audio.status.speed());
    let pos = app.lyric_clock.tick(pos, playing, now, speed);
    let d = &app.desktop_lyrics;
    let size = d.text.round();
    let look = Look { edge: d.outline, spacing: 1.0 };
    let small = Look { spacing: 0.0, ..look };
    let mut p = ui.painter().clone();
    if !playing {
        p.set_opacity(PAUSED);
    }
    let row = Rect::from_min_size(area.min, vec2(area.width(), size * 1.5));
    let sub = Rect::from_min_size(pos2(area.left(), row.bottom() + 2.0), vec2(area.width(), size * SUB * 1.5));
    let still = |area: Rect| Place { area, down: 0.0, scale: 1.0, alpha: 1.0 };
    let name = |app: &App| {
        if let Some(t) = app.current() {
            line::paint(&p, &flat(&t.title), theme::bold, size, Ink::Flat(PLAIN), &look, &still(row));
            line::paint(&p, &flat(&t.artist_line()), theme::semibold, size * SUB, Ink::Flat(UNDER), &small, &still(sub));
        }
    };
    // The fields one by one, not `app`'s methods: the lyrics stay borrowed while what's
    // shown, beside them, changes.
    let synced = app.lyrics.as_ref().and_then(|(id, set)| Some((id, set.get(app.lyric_prefs.choose(id, set)?)?)));
    let Some((id, lyrics)) = synced.filter(|(_, l)| l.sync != crate::lyrics::Sync::None) else {
        name(app);
        return None;
    };
    let t = pos - app.lyric_prefs.offset(id, lyrics.provider, lyrics.sync == crate::lyrics::Sync::Word);
    let wait = playing.then(|| until_next(lyrics, ((t + LEAD) * 1000.0) as i32, speed));
    let sung: Vec<(usize, &crate::lyrics::Line)> = lyrics.lines.iter().enumerate().filter(|(_, l)| !l.instrumental && !l.text.trim().is_empty()).collect();
    let start = |i: usize| f64::from(sung[i].1.start) / 1000.0;
    let at = |i: usize| line::sung(sung[i].1, sung.get(i + 1).map(|n| n.1.start));
    let key = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (id, lyrics.provider.key()).hash(&mut h);
        h.finish()
    };
    let current = (0..sung.len()).rev().find(|&i| start(i) <= t + LEAD);
    let shown = &mut app.desktop_lyrics.shown;
    if shown.0 != key {
        *shown = (key, current, None, f64::NEG_INFINITY);
    } else if shown.1 != current {
        *shown = (key, current, shown.1, now);
    }
    let (_, _, before, since) = *shown;
    let since = now - since;
    let Some(i) = current else {
        name(app);
        return wait;
    };
    let moving = since < COME;
    let line = at(i);
    let come = |area: Rect| {
        let k = settle(since / COME);
        Place { area, down: (1.0 - k) * size * 0.9, scale: 0.9 + 0.1 * k, alpha: (since / 0.32).clamp(0.0, 1.0) as f32 }
    };
    let go = |area: Rect| {
        let k = (since / GO).clamp(0.0, 1.0) as f32;
        Place { area, down: -k * k * size * 0.9, scale: 1.0 - 0.1 * k, alpha: 1.0 - k }
    };
    let next = sung.get(i + 1).map(|n| n.1.text.trim().to_owned());
    // A break: three dots that fill up until the next line.
    let from = start(i) + line.dur + 0.4;
    let until = sung.get(i + 1).map(|_| start(i + 1) - LEAD);
    if let Some(until) = until.filter(|u| u - from >= BREAK && t >= from) {
        dots(&p, row, size, ((t - from) / (until - from)) as f32, now, playing);
        if let Some(next) = next {
            line::paint(&p, &flat(&next), theme::semibold, size * SUB, Ink::Flat(UNDER), &small, &still(sub));
        }
        return if playing { Some(FRAME) } else { None };
    }
    if let Some(b) = before.filter(|b| since < GO && *b < sung.len()) {
        line::paint(&p, &at(b), theme::bold, size, Ink::Sung(1e6), &look, &go(row));
    }
    line::paint(&p, &line, theme::bold, size, Ink::Sung(t - start(i)), &look, &come(row));
    // Its translation, while Now playing shows those; else the next line.
    let language = lyrics.language.as_deref();
    let translate = app.show_trans && !app.lyric_prefs.skips_translation(language);
    let (_, trans) = super::nowplaying::decorations(false, translate, app.lyric_prefs.target_for(language), app.lyrics_extras.as_ref(), id, lyrics);
    let under = trans.get(sung[i].0).copied().flatten().map(|t| t.trim().to_owned()).filter(|t| !t.is_empty()).or(next);
    if let Some(under) = under {
        let place = Place { alpha: (since / 0.3).clamp(0.0, 1.0) as f32, ..still(sub) };
        line::paint(&p, &flat(&under), theme::semibold, size * SUB, Ink::Flat(UNDER), &small, &place);
    }
    let singing = playing && t < start(i) + line.dur + 0.1;
    if moving || singing { Some(FRAME) } else { wait }
}

/// A break's three dots, `full` of the way through it.
fn dots(p: &egui::Painter, area: Rect, size: f32, full: f32, now: f64, playing: bool) {
    let breath = if playing { 1.0 + 0.08 * (now * std::f64::consts::TAU / 2.4).sin() as f32 } else { 1.0 };
    let step = size * 0.78;
    let x = area.center().x - step;
    for i in 0..3 {
        let v = (full * 3.0 - i as f32).clamp(0.0, 1.0);
        let (at, radius) = (pos2(x + step * i as f32, area.center().y), size * 0.21 * (0.75 + 0.35 * v) * breath);
        for (grow, a) in [(3.0, 30.0), (1.5, 60.0)] {
            p.circle_filled(at + vec2(0.0, 1.0), radius + grow, Color32::from_black_alpha(a as u8));
        }
        p.circle_filled(at, radius, Color32::from_white_alpha((255.0 * (0.45 + 0.55 * v)) as u8));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loaded(saved: &[(&str, &str)]) -> DesktopLyrics {
        DesktopLyrics::load(|k| saved.iter().find(|(s, _)| *s == k).map(|(_, v)| (*v).to_owned()))
    }

    #[test]
    fn a_locked_window_offers_its_pill_only_under_the_pointer() {
        let mut d = loaded(&[("desktop_lyrics_locked", "1"), ("desktop_lyrics_rect", "10,20,800,300")]);
        assert!(d.locked && d.width == 800.0 && !d.pointed(5.0));
        // On the lyrics: shown for a while, but clicks still go through there.
        (d.pointer, d.moved_at) = (Some(pos2(100.0, 80.0)), 5.0);
        assert!(d.pointed(6.0) && !d.on_pill() && !d.pointed(5.0 + LINGER + 0.1));
        // On the pill it stays.
        d.pointer = Some(pill(800.0).center());
        assert!(d.on_pill() && d.pointed(60.0));
        d.pointer = None;
        assert!(!d.pointed(5.1));
    }

    #[test]
    fn a_size_that_isnt_one_is_the_usual_and_every_height_holds_its_lines() {
        assert_eq!(loaded(&[("desktop_lyrics_text", "NaN")]).text, TEXT_DEFAULT);
        for text in [TEXT.0, TEXT_DEFAULT, TEXT.1] {
            assert!(height_for(text) >= BAR + text * 1.5 * (1.0 + SUB));
        }
    }

    #[test]
    fn a_line_settles_where_it_belongs() {
        assert!(settle(0.0).abs() < 1e-5 && (settle(1.0) - 1.0).abs() < 1e-5 && settle(5.0) == 1.0);
    }
}
