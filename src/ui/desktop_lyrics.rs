//! Desktop lyrics: the line being sung in a see-through window of its own, above the other
//! windows, so the lyrics can be read over any app or game. Locked, it lets every click
//! through to what's under it; unlocked, pointing at it shows a frame to drag it by, its
//! sides to resize it from, and buttons to lock or hide it.
//!
//! Turned on, locked and sized from Now playing's ⋯ menu (see `nowplaying`), or the
//! command palette.
//!
//! Only OpenGL can make the window see-through, and only when the app's first window was
//! made so: the setting takes effect from the next start (see `main`). On Wayland the app
//! opens an X11 window instead, which can be placed and kept above the others.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use egui::{Color32, Pos2, Rect, ResizeDirection, Sense, Ui, Vec2, ViewportBuilder, ViewportCommand, ViewportId, pos2, vec2};

use super::widgets;
use super::{App, karaoke};
use crate::theme::{self, icon};

// Decisions that are easy to change.

/// The window the first time, in points.
const SIZE: Vec2 = vec2(860.0, 0.0);
const MIN_SIZE: Vec2 = vec2(320.0, 64.0);
/// Above the work area's bottom, the first time: clear of a taskbar or dock.
const BOTTOM_GAP: f32 = 80.0;
/// The line's text size in points: min, max, step, and the first one.
pub const TEXT: (f32, f32, f32) = (12.0, 96.0, 1.0);
pub const TEXT_DEFAULT: f32 = 30.0;
/// The A− and A+ buttons' step, in points.
const TEXT_BUTTON_STEP: f32 = 2.0;
/// The frame's corners.
const RADIUS: f32 = 14.0;
/// Its sides, where a drag resizes the window.
const EDGE: f32 = 8.0;
/// The least height that shows a line whole that takes two rows, and its translation, at
/// `text` points. What isn't used of it is see-through.
fn height_for(text: f32) -> f32 {
    (text * 5.0 + 12.0).ceil().max(MIN_SIZE.y)
}
/// Around a line, above and below: room for its glow and outline.
const LINE_PAD: f32 = 6.0;
/// After the pointer leaves, the frame stays this long, in seconds.
const LINGER: f64 = 0.6;

static SEE_THROUGH: AtomicBool = AtomicBool::new(false);

/// This run's first window was made see-through, on OpenGL: the lyrics' window can be
/// too. Set once by `main`, before the window opens.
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
    /// A dark outline around the words, so they read over a light window too.
    pub outline: bool,
    /// Its outer top-left and inner size, in points, where it was last.
    place: Option<Pos2>,
    size: Vec2,
    /// Where this opening started. The builder keeps it so egui doesn't move the window
    /// back each frame while it's dragged or resized.
    opened: Option<(Option<Pos2>, Vec2)>,
    view: karaoke::View,
    key: u64,
    /// The sung line's height, with its translation: the lines around it are cut off there.
    line_h: f32,
    #[cfg(windows)]
    window: native::Window,
    /// When the pointer was last on it, in egui's time.
    hovered_at: f64,
}

impl DesktopLyrics {
    pub fn load(get: impl Fn(&str) -> Option<String>) -> Self {
        let rect = get("desktop_lyrics_rect").and_then(|v| {
            let n: Vec<f32> = v.split(',').filter_map(|x| x.trim().parse().ok()).collect();
            (n.len() == 4 && n.iter().all(|x| x.is_finite())).then(|| (pos2(n[0], n[1]), vec2(n[2], n[3]).max(MIN_SIZE)))
        });
        DesktopLyrics {
            on: get("desktop_lyrics").is_some_and(|v| v == "1"),
            locked: get("desktop_lyrics_locked").is_some_and(|v| v == "1"),
            outline: get("desktop_lyrics_outline").is_none_or(|v| v == "1"),
            text: get("desktop_lyrics_text").and_then(|v| v.parse::<f32>().ok()).filter(|v| v.is_finite()).unwrap_or(TEXT_DEFAULT).clamp(TEXT.0, TEXT.1),
            place: rect.map(|r| r.0),
            size: rect.map_or(SIZE, |r| r.1),
            opened: None,
            view: karaoke::View::default(),
            key: 0,
            line_h: 0.0,
            #[cfg(windows)]
            window: Default::default(),
            hovered_at: f64::NEG_INFINITY,
        }
    }

    pub fn save(&self, storage: &mut dyn eframe::Storage) {
        let b = |on: bool| if on { "1" } else { "0" }.to_owned();
        storage.set_string("desktop_lyrics", b(self.on));
        storage.set_string("desktop_lyrics_locked", b(self.locked));
        storage.set_string("desktop_lyrics_text", format!("{}", self.text));
        storage.set_string("desktop_lyrics_outline", b(self.outline));
        if let Some(p) = self.place {
            storage.set_string("desktop_lyrics_rect", format!("{},{},{},{}", p.x, p.y, self.size.x, self.size.y));
        }
    }

    /// Turned on, it shows only from the next start: the window it needs is made then.
    pub fn needs_restart(&self) -> bool {
        self.on && (!see_through() || (crate::wayland_session() && crate::wayland_window()))
    }
}

/// Shows where the lyrics' window can be: OpenGL draws the app.
pub fn available() -> bool {
    crate::renderer::active() == crate::renderer::Renderer::OpenGl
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
    if !showing(app) {
        app.desktop_lyrics.opened = None;
        #[cfg(windows)]
        {
            app.desktop_lyrics.window = Default::default();
        }
        return;
    }
    let d = &mut app.desktop_lyrics;
    d.size.y = d.size.y.max(height_for(d.text));
    let (start, size) = *d.opened.get_or_insert_with(|| (d.place.or_else(|| first_place(ctx, d.size)), d.size));
    let mut builder = ViewportBuilder::default()
        .with_title(crate::tr!("settings-desktop-lyrics"))
        .with_app_id("ytm-rs-lyrics")
        .with_inner_size(size)
        .with_min_inner_size(MIN_SIZE)
        .with_decorations(false)
        .with_resizable(true)
        .with_always_on_top()
        .with_taskbar(false)
        .with_transparent(true)
        // Not the keyboard: the user is in another app, reading along.
        .with_active(false)
        .with_mouse_passthrough(app.desktop_lyrics.locked);
    if let Some(p) = start {
        builder = builder.with_position(p);
    }
    let id = ViewportId::from_hash_of("desktop-lyrics");
    let wait = ctx.show_viewport_immediate(id, builder, |ui, _| body(app, ui));
    #[cfg(windows)]
    app.desktop_lyrics.window.settle(crate::tr!("settings-desktop-lyrics"));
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
/// Windows gives a window without a frame and which would show around nothing; no place in
/// Alt+Tab; and a click on it leaves the keyboard where it was.
#[cfg(windows)]
mod native {
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::Graphics::Dwm::{DWMNCRP_DISABLED, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_NCRENDERING_POLICY, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DwmSetWindowAttribute};
    use windows::Win32::Graphics::Gdi::{CreateRectRgn, SetWindowRgn};
    use windows::Win32::System::Threading::GetCurrentProcessId;
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, GWL_EXSTYLE, GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, SetWindowLongPtrW, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW};
    use windows::core::{HSTRING, PCWSTR};

    #[derive(Default)]
    pub struct Window {
        hwnd: Option<isize>,
        /// The size its region was last cut to.
        cut: (i32, i32),
    }

    impl Window {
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
    // Where it is now, to open there next time. Only once the system has placed it.
    if let Some(o) = ctx.input(|i| i.viewport().outer_rect).filter(|o| o.width() >= MIN_SIZE.x * 0.5) {
        app.desktop_lyrics.place = Some(o.min);
    }
    if let Some(i) = ctx.input(|i| i.viewport().inner_rect).filter(|i| i.width() >= MIN_SIZE.x * 0.5) {
        app.desktop_lyrics.size = i.size();
        // The text was made larger, or its sides dragged in too far.
        let least = height_for(app.desktop_lyrics.text);
        if i.height() < least - 1.0 && !ctx.input(|i| i.pointer.any_down()) {
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(i.width(), least)));
        }
    }

    let locked = app.desktop_lyrics.locked;
    let hovered = !locked && ctx.input(|i| i.pointer.hover_pos().is_some());
    if hovered {
        app.desktop_lyrics.hovered_at = now;
    }
    let lingering = now - app.desktop_lyrics.hovered_at < LINGER;
    let frame = if locked { 0.0 } else { theme::anim_bool(&ctx, "desktop-lyrics-frame", hovered || lingering, 0.15) };
    if !locked && !hovered && lingering {
        ctx.request_repaint_after(Duration::from_secs_f64(LINGER - (now - app.desktop_lyrics.hovered_at)));
    }
    // Without a see-through window this one is black anyway: give it its frame for good.
    let fill = if see_through() { frame } else { 1.0 };
    if fill > 0.0 {
        let p = ui.painter();
        p.rect_filled(r.shrink(1.0), RADIUS, Color32::from_black_alpha((120.0 * fill) as u8));
        p.rect_stroke(r.shrink(1.0), RADIUS, egui::Stroke::new(1.0, Color32::from_white_alpha((40.0 * frame) as u8)), egui::StrokeKind::Inside);
    }

    if !locked {
        moves(ui, r);
        // The wheel over it sizes the text: there's nothing in it to scroll.
        let wheel = ctx.input(|i| if i.pointer.hover_pos().is_some() { i.smooth_scroll_delta.y } else { 0.0 });
        if wheel != 0.0 {
            set_text(app, app.desktop_lyrics.text + wheel / 20.0);
        }
    }
    let lines = r.shrink2(vec2(28.0, 6.0));
    let wait = lyric(app, ui, lines, now);
    if !locked && frame > 0.01 {
        buttons(app, ui, r, frame);
    }
    if frame > 0.0 && frame < 1.0 { Some(FRAME) } else { wait }
}

/// Unlocked: its background drags the window, its sides resize it.
fn moves(ui: &mut Ui, r: Rect) {
    let ctx = ui.ctx().clone();
    let bg = ui.interact(r, egui::Id::unique("desktop-lyrics-move"), Sense::drag()).on_hover_cursor(egui::CursorIcon::Grab);
    if bg.drag_started() {
        ctx.send_viewport_cmd(ViewportCommand::StartDrag);
    }
    for (side, dir, cursor) in [
        (Rect::from_min_max(pos2(r.right() - EDGE, r.top()), r.max), ResizeDirection::East, egui::CursorIcon::ResizeHorizontal),
        (Rect::from_min_max(r.min, pos2(r.left() + EDGE, r.bottom())), ResizeDirection::West, egui::CursorIcon::ResizeHorizontal),
        (Rect::from_min_max(pos2(r.left() + EDGE, r.bottom() - EDGE), pos2(r.right() - EDGE, r.bottom())), ResizeDirection::South, egui::CursorIcon::ResizeVertical),
        (Rect::from_min_max(pos2(r.left() + EDGE, r.top()), pos2(r.right() - EDGE, r.top() + EDGE)), ResizeDirection::North, egui::CursorIcon::ResizeVertical),
    ] {
        let edge = ui.interact(side, egui::Id::unique(("desktop-lyrics-edge", format!("{dir:?}"))), Sense::drag()).on_hover_cursor(cursor);
        if edge.drag_started() {
            ctx.send_viewport_cmd(ViewportCommand::BeginResize(dir));
        }
    }
}

/// Kept unrounded, so the wheel's small steps add up; drawn at whole points.
fn set_text(app: &mut App, size: f32) {
    app.desktop_lyrics.text = size.clamp(TEXT.0, TEXT.1);
}

/// Lock and hide in the top-right corner, and text smaller and larger in the top-left,
/// while the frame shows.
fn buttons(app: &mut App, ui: &mut Ui, r: Rect, shown: f32) {
    let mut x = r.left() + 8.0;
    for (label, name, step) in [("A\u{2212}", crate::tr!("desktop-lyrics-smaller"), -TEXT_BUTTON_STEP), ("A+", crate::tr!("desktop-lyrics-larger"), TEXT_BUTTON_STEP)] {
        let at = Rect::from_min_size(pos2(x, r.top() + 6.0), vec2(36.0, 31.0));
        let resp = ui.interact(at, egui::Id::unique(("desktop-lyrics-text", label)), Sense::click()).on_hover_text(name).on_hover_cursor(egui::CursorIcon::PointingHand);
        let resp = widgets::named(resp, name);
        let p = ui.painter();
        if resp.hovered() {
            p.rect_filled(at, 8.0, Color32::from_white_alpha((30.0 * shown) as u8));
        }
        p.text(at.center(), egui::Align2::CENTER_CENTER, label, theme::semibold(15.0), Color32::from_white_alpha((230.0 * shown) as u8));
        if resp.clicked() {
            set_text(app, app.desktop_lyrics.text.round() + step);
        }
        x += at.width() + 2.0;
    }
    let size = 15.0;
    let d: f32 = size + 16.0;
    let mut x = r.right() - 8.0 - d;
    for (glyph, name, key) in [
        (icon::X, crate::tr!("desktop-lyrics-hide"), "hide"),
        (icon::PIN, crate::tr!("desktop-lyrics-lock"), "lock"),
    ] {
        let at = Rect::from_min_size(pos2(x, r.top() + 6.0), Vec2::splat(d));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(at));
        child.multiply_opacity(shown);
        if widgets::icon_button(&mut child, glyph, size, name, false).clicked() {
            match key {
                "hide" => app.desktop_lyrics.on = false,
                _ => app.desktop_lyrics.locked = true,
            }
        }
        x -= d;
    }
}

/// The line being sung, with the same word-by-word sweep as the mini player's pill.
/// Before the first line (and for a song without synced lyrics) the song's name, dimmed.
/// Returns when it wants to be drawn again, if it does.
fn lyric(app: &mut App, ui: &mut Ui, area: Rect, now: f64) -> Option<Duration> {
    let size = app.desktop_lyrics.text.round();
    let playing = app.playing();
    let pos = app.audio.status.position_smooth().as_secs_f64() - app.audio.status.lyric_latency().as_secs_f64();
    let speed = f64::from(app.audio.status.speed());
    let pos = app.lyric_clock.tick(pos, playing, now, speed);
    // The fields one by one, not `app`'s methods: the lyrics stay borrowed while the view,
    // beside them, changes.
    let synced = app.lyrics.as_ref().and_then(|(id, set)| Some((id, set.get(app.lyric_prefs.choose(id, set)?)?)));
    let Some((id, lyrics)) = synced.filter(|(_, l)| l.sync != crate::lyrics::Sync::None) else {
        name(app, ui, area, size);
        return None;
    };
    let t = pos - app.lyric_prefs.offset(id, lyrics.provider, lyrics.sync == crate::lyrics::Sync::Word);
    let t_ms = (t * 1000.0) as i32;
    if !lyrics.lines.iter().any(|l| !l.instrumental && !l.text.trim().is_empty() && l.start <= t_ms) {
        let wait = playing.then(|| until_next(lyrics, t_ms, speed));
        name(app, ui, area, size);
        return wait;
    }
    // Its translation under it, while Now playing shows those.
    let language = lyrics.language.as_deref();
    let translate = app.show_trans && !app.lyric_prefs.skips_translation(language);
    let (_, trans) = super::nowplaying::decorations(false, translate, app.lyric_prefs.target_for(language), app.lyrics_extras.as_ref(), id, lyrics);
    let key = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        id.hash(&mut h);
        lyrics.provider.key().hash(&mut h);
        "desktop".hash(&mut h);
        trans.hash(&mut h);
        size.to_bits().hash(&mut h);
        h.finish()
    };
    if app.desktop_lyrics.key != key {
        app.desktop_lyrics.key = key;
        app.desktop_lyrics.view.reset();
        app.desktop_lyrics.line_h = 0.0;
    }
    // Only the line being sung: those around it are cut off where its height ends, and
    // roll in and out there.
    let h = Some(app.desktop_lyrics.line_h).filter(|h| *h > 0.0).map_or(area.height(), |h| h.min(area.height()));
    let h = ui.ctx().animate_value_with_time(egui::Id::unique(("desktop-lyrics-band", key)), h, 0.2);
    let mut line_ui = ui.new_child(egui::UiBuilder::new().max_rect(area));
    line_ui.set_clip_rect(Rect::from_center_size(area.center(), vec2(area.width(), h)));
    let frame = karaoke::Frame {
        lyrics,
        key,
        roman: Vec::new(),
        trans,
        roman_only: false,
        t,
        playing,
        now,
        rect: area,
        style: style(),
        accent: Color32::WHITE,
        centered: true,
        own: karaoke::Own {
            scale: 1.0,
            weight: None,
            deco_scale: 1.0,
            size: Some(size),
            anchor: Some(0.5),
            padding: Some(LINE_PAD),
            ink: None,
            follow: true,
            active_row: true,
            next_line: false,
            outline: if app.desktop_lyrics.outline { outline_width(size) } else { 0.0 },
        },
        fullscreen: false,
        glass_chip: None,
        quick_scroll: false,
        soft: false,
        copy_menu: false,
    };
    let out = app.desktop_lyrics.view.show(&mut line_ui, frame);
    if out.active_h > 0.0 {
        app.desktop_lyrics.line_h = out.active_h;
    }
    if out.animating { Some(FRAME) } else { playing.then(|| until_next(lyrics, t_ms, speed)) }
}

/// The outline's width for text `size` points: thin enough to keep the letters open.
fn outline_width(size: f32) -> f32 {
    (size * 0.05).clamp(1.0, 3.0)
}

/// The mini player pill's look, with a shadow under the words and the unsung ones brighter,
/// so they read over any window.
fn style() -> &'static crate::preset::LyricStyle {
    static STYLE: std::sync::OnceLock<crate::preset::LyricStyle> = std::sync::OnceLock::new();
    STYLE.get_or_init(|| {
        let mut s = crate::preset::pill_lyrics().clone();
        s.dim_alpha = s.dim_alpha.max(0.55);
        s.word_shadow = Some([1.5, 0.85]);
        s.word_shadow_unsung = true;
        s
    })
}

/// The song's title and artists, dimmed, in the middle.
fn name(app: &App, ui: &Ui, area: Rect, size: f32) {
    let Some(t) = app.current() else { return };
    let text = format!("{} · {}", t.title, t.artist_line());
    let g = widgets::galley(ui, &text, theme::semibold(size * 0.6), Color32::WHITE, area.width());
    let at = area.center() - g.size() / 2.0;
    let p = ui.painter();
    if app.desktop_lyrics.outline {
        let w = outline_width(size * 0.6);
        for i in 0..8 {
            let a = i as f32 * std::f32::consts::FRAC_PI_4;
            p.galley_with_override_text_color(at + vec2(a.cos(), a.sin()) * w, g.clone(), Color32::from_black_alpha(200));
        }
    }
    p.galley_with_override_text_color(at + vec2(0.0, 1.5), g.clone(), Color32::from_black_alpha(180));
    p.galley_with_override_text_color(at, g, Color32::from_white_alpha(220));
}
