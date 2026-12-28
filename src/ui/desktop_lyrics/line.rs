//! How a line of the desktop lyrics is drawn: on one row, its words filling with color and
//! lifting a little as they're sung, over a soft shadow so it reads on any window. A line
//! longer than the window moves along with the singing.

use egui::epaint::{Mesh, Vertex};
use egui::{Color32, FontId, Painter, Rect, Shape, TextureId, Vec2, pos2, vec2};

use crate::lyrics::Line;

/// Words not sung yet, and text that isn't sung at all.
pub const DIM: Color32 = Color32::from_rgb(224, 228, 237);

/// A piece of a line that fills at once: a word, or a character of Chinese or Japanese.
#[derive(Debug, PartialEq)]
struct Unit {
    /// When it starts, in seconds from the line's start, and how long it's sung.
    t: f64,
    d: f64,
    chars: usize,
}

/// A line's text on one row and its timing.
pub struct Sung {
    pub text: String,
    units: Vec<Unit>,
    /// How long it's sung, in seconds.
    pub dur: f64,
}

/// `next`: when the line after it starts.
pub fn sung(line: &Line, next: Option<i32>) -> Sung {
    let gap = next.map_or(10.0, |n| f64::from(n - line.start) / 1000.0).max(0.3);
    let mut text = String::new();
    // Breaks and indents between timed words show as one space.
    let mut add = |s: &str| {
        let before = text.chars().count();
        for c in s.chars() {
            if !c.is_whitespace() {
                text.push(c);
            } else if !text.is_empty() && !text.ends_with(' ') {
                text.push(' ');
            }
        }
        text.chars().count() - before
    };
    let main: Vec<_> = line.parts.iter().filter(|p| !p.bg && !p.text.trim().is_empty()).collect();
    if main.iter().any(|p| p.dur > 0) {
        let units: Vec<Unit> = main.iter().map(|p| Unit { t: (f64::from(p.start - line.start) / 1000.0).max(0.0), d: (f64::from(p.dur) / 1000.0).max(0.05), chars: add(&p.text) }).collect();
        let dur = units.iter().map(|u| u.t + u.d).fold(0.3, f64::max);
        return Sung { text, units, dur };
    }
    // Timed by the line alone: its words share its time by their length.
    add(line.text.trim());
    let dur = (text.chars().count() as f64 * 0.4).clamp(2.5, 10.0).min(gap);
    let pieces = pieces(&text);
    let total: f64 = pieces.iter().map(|p| p.1).sum::<f64>().max(1.0);
    let mut t = 0.0;
    let units = pieces
        .into_iter()
        .map(|(chars, weight)| {
            let d = dur * 0.94 * weight / total;
            t += d;
            Unit { t: t - d, d: d.max(0.01), chars }
        })
        .collect();
    Sung { text, units, dur }
}

/// `text` in words, or characters where it's written without spaces, each with the spaces
/// after it: how many characters, and how much of the line's time it takes.
fn pieces(text: &str) -> Vec<(usize, f64)> {
    let wordy = |c: char| c.is_alphanumeric() && (c as u32) < 0x2E80 || matches!(c, '\'' | '’' | '-');
    let mut out: Vec<(usize, f64)> = Vec::new();
    let mut last: Option<char> = None;
    for c in text.chars() {
        let joins = c.is_whitespace() || last.is_some_and(|l| wordy(l) && wordy(c));
        match out.last_mut().filter(|_| joins) {
            Some(piece) => {
                piece.0 += 1;
                if !c.is_whitespace() {
                    piece.1 += 0.45;
                }
            }
            None => out.push((1, if wordy(c) { 0.55 } else { 1.0 })),
        }
        last = Some(c);
    }
    out
}

/// What the words do as they're sung.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Effect {
    /// Fill from left to right, and stay a little raised.
    Fill,
    /// Fill, each with a hop.
    Bounce,
    /// The whole line in color.
    Still,
}

#[derive(Clone, Copy)]
pub enum Ink {
    /// Sung this far, in seconds from the line's start.
    Sung(f64),
    Flat(Color32),
}

pub struct Look {
    /// The sung words' colors, from one end of the line to the other.
    pub stops: &'static [Color32],
    pub effect: Effect,
    /// A hard dark edge around the letters, beside the soft shadow.
    pub edge: bool,
}

/// Where and how a line is drawn: in `area`, at `align` across it (0: left, 1: right).
pub struct Place {
    pub area: Rect,
    pub align: f32,
    /// Moved down by this, scaled about its middle, and faded: a line coming or going.
    pub down: f32,
    pub scale: f32,
    pub alpha: f32,
}

fn ramp(stops: &[Color32], x: f32) -> Color32 {
    let at = x.clamp(0.0, 0.9999) * (stops.len() - 1) as f32;
    let i = at as usize;
    if i + 1 >= stops.len() { stops[stops.len() - 1] } else { stops[i].lerp_to_gamma(stops[i + 1], at.fract()) }
}

/// How much of the fill's soft edge there is, as a share of a word's width.
const SOFT: f32 = 0.24;

pub fn paint(p: &Painter, line: &Sung, font: impl Fn(f32) -> FontId, size: f32, ink: Ink, look: &Look, at: &Place) {
    if at.alpha <= 0.003 || line.text.is_empty() {
        return;
    }
    let mut size = size;
    let mut g = p.layout_no_wrap(line.text.clone(), font(size), Color32::WHITE);
    // Text that doesn't move along with the singing is made to fit instead.
    if let Ink::Flat(_) = ink
        && g.size().x > at.area.width()
    {
        size = (size * at.area.width() / g.size().x).max(size * 0.6);
        g = p.layout_no_wrap(line.text.clone(), font(size), Color32::WHITE);
    }
    let over = (g.size().x - at.area.width()).max(0.0);
    let along = match ink {
        Ink::Sung(t) => ((t / line.dur.max(0.3) - 0.12) / 0.76).clamp(0.0, 1.0) as f32,
        Ink::Flat(_) => 0.0,
    };
    let x = if over > 0.0 { at.area.left() - over * along } else { at.area.left() + (at.area.width() - g.size().x) * at.align };
    let origin = pos2(x, at.area.center().y - g.size().y / 2.0 + at.down);
    let pivot = pos2(at.area.left() + at.area.width() * at.align, at.area.center().y + at.down);

    let atlas = p.ctx().fonts(|f| f.font_image_size());
    let Some(row) = g.rows.first() else { return };
    let glyphs = &row.row.glyphs;
    // Which unit each glyph is in, and each unit's sides.
    let mut of = Vec::with_capacity(glyphs.len());
    let mut sides: Vec<(f32, f32)> = vec![(f32::INFINITY, f32::NEG_INFINITY); line.units.len().max(1)];
    let (mut unit, mut left) = (0, line.units.first().map_or(usize::MAX, |u| u.chars));
    for gl in glyphs {
        while left == 0 && unit + 1 < line.units.len() {
            unit += 1;
            left = line.units[unit].chars;
        }
        left = left.saturating_sub(1);
        of.push(unit);
        let s = &mut sides[unit];
        // The space after a word isn't part of what fills.
        if gl.chr != ' ' {
            *s = (s.0.min(gl.pos.x), s.1.max(gl.pos.x + gl.advance_width));
        }
    }
    let base = row.pos.to_vec2();
    let mut quads: Vec<(Rect, Rect, f32, f32, f32)> = Vec::with_capacity(glyphs.len());
    for (gl, &u) in glyphs.iter().zip(&of) {
        let uv = gl.uv_rect;
        if uv.is_nothing() {
            continue;
        }
        let (l, r) = sides[u];
        let (l, r) = (origin.x + base.x + l, origin.x + base.x + r);
        // How far its unit is sung, and what that does to it.
        let (done, lift, grow) = match (ink, line.units.get(u)) {
            (Ink::Sung(_), _) if look.effect == Effect::Still => (1.0, 0.0, 1.0),
            (Ink::Sung(t), Some(unit)) => {
                let done = ((t - unit.t) / unit.d).clamp(0.0, 1.0) as f32;
                if look.effect == Effect::Bounce {
                    let hop = (std::f64::consts::PI * ((t - unit.t) / unit.d.clamp(0.24, 0.42)).clamp(0.0, 1.0)).sin() as f32;
                    (done, 0.2 * hop, 1.0 + 0.1 * hop)
                } else {
                    // A long note swells while it's held.
                    let swell = if unit.d >= 0.9 { 0.07 * (std::f32::consts::PI * done).sin() } else { 0.0 };
                    (done, 0.07 * (1.0 - (1.0 - done).powi(2)), 1.0 + swell)
                }
            }
            _ => (0.0, 0.0, 1.0),
        };
        let mut q = Rect::from_min_size(origin + base + gl.pos.to_vec2() + uv.offset, uv.size);
        let foot = pos2((l + r) / 2.0, origin.y + g.size().y * 0.85);
        q = Rect::from_min_max(foot + (q.min - foot) * grow, foot + (q.max - foot) * grow).translate(vec2(0.0, -lift * size));
        q = Rect::from_min_max(pivot + (q.min - pivot) * at.scale, pivot + (q.max - pivot) * at.scale);
        let (l, r) = (pivot.x + (l - pivot.x) * at.scale, pivot.x + (r - pivot.x) * at.scale);
        let uvr = Rect::from_min_max(pos2(uv.min[0] as f32 / atlas[0] as f32, uv.min[1] as f32 / atlas[1] as f32), pos2(uv.max[0] as f32 / atlas[0] as f32, uv.max[1] as f32 / atlas[1] as f32));
        quads.push((q, uvr, l, r - l, done));
    }

    let mut mesh = Mesh::with_texture(TextureId::default());
    // The shadow: a wide faint ring a little below, and a close one that gives white
    // letters an edge on a white window.
    let unit = (size / 30.0).clamp(0.6, 2.0);
    let mut rings = vec![(3.0 * unit, 1.8 * unit, 0.10), (1.1 * unit, 0.4 * unit, 0.36)];
    if look.edge {
        rings.push((1.6 * unit, 0.0, 0.85));
    }
    for (radius, down, strength) in rings {
        let c = Color32::from_black_alpha((255.0 * strength * at.alpha) as u8);
        for i in 0..8 {
            let d = Vec2::angled(i as f32 * std::f32::consts::FRAC_PI_4) * radius + vec2(0.0, down);
            for (q, uv, ..) in &quads {
                quad(&mut mesh, q.translate(d), *uv, [0.0; 2], |_| c);
            }
        }
    }
    let (first, last) = (x, x + g.size().x.max(1.0));
    for (q, uv, l, w, done) in &quads {
        match ink {
            Ink::Flat(c) => quad(&mut mesh, *q, *uv, [0.0; 2], |_| c.gamma_multiply(at.alpha)),
            Ink::Sung(_) => {
                let w = w.max(1.0);
                let end = done * (1.0 + SOFT);
                let lit = |x: f32| ((end - (x - l) / w) / SOFT).clamp(0.0, 1.0);
                let color = |x: f32| DIM.lerp_to_gamma(ramp(look.stops, (x - first) / (last - first)), lit(x)).gamma_multiply(at.alpha);
                quad(&mut mesh, *q, *uv, [l + (end - SOFT) * w, l + end * w], color);
            }
        }
    }
    // Only across: letters may rise out of their row.
    let clip = Rect::from_x_y_ranges(at.area.left() - 6.0..=at.area.right() + 6.0, p.clip_rect().y_range());
    p.with_clip_rect(clip.intersect(p.clip_rect())).add(Shape::mesh(mesh));
}

/// A glyph, its color changing across it: exact at the `cuts` that fall in it.
fn quad(mesh: &mut Mesh, r: Rect, uv: Rect, cuts: [f32; 2], color: impl Fn(f32) -> Color32) {
    let mut xs = [r.left(), r.right(), r.right(), r.right()];
    let mut n = 1;
    for c in cuts {
        if c > xs[n - 1] && c < r.right() {
            xs[n] = c;
            n += 1;
        }
    }
    xs[n] = r.right();
    let u = |x: f32| uv.left() + (x - r.left()) / r.width().max(1e-6) * uv.width();
    for s in xs[..=n].windows(2) {
        let at = mesh.vertices.len() as u32;
        for (x, y, v) in [(s[0], r.top(), uv.top()), (s[1], r.top(), uv.top()), (s[1], r.bottom(), uv.bottom()), (s[0], r.bottom(), uv.bottom())] {
            mesh.vertices.push(Vertex { pos: pos2(x, y), uv: pos2(u(x), v), color: color(x) });
        }
        mesh.indices.extend_from_slice(&[at, at + 1, at + 2, at, at + 2, at + 3]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lyrics::Part;

    fn part(start: i32, dur: i32, text: &str, bg: bool) -> Part {
        Part { start, dur, text: text.into(), bg }
    }

    #[test]
    fn timed_words_keep_their_times_and_cover_the_text() {
        let line = Line { start: 1000, dur: 900, parts: vec![part(1000, 300, "Hel", false), part(1300, 200, "lo\n    ", false), part(1600, 300, "you", false), part(1600, 300, "(ooh)", true)], ..Default::default() };
        let s = sung(&line, Some(5000));
        assert_eq!(s.text, "Hello you");
        assert_eq!(s.units.iter().map(|u| u.chars).collect::<Vec<_>>(), [3, 3, 3]);
        assert!((s.units[2].t - 0.6).abs() < 1e-9 && (s.dur - 0.9).abs() < 1e-9);
    }

    #[test]
    fn a_line_without_word_times_shares_its_time_out() {
        let line = Line { start: 0, dur: 4000, text: "故事的 little flower".into(), ..Default::default() };
        let s = sung(&line, Some(4000));
        // Each character of Chinese, and each word, with the space after it.
        assert_eq!(s.units.iter().map(|u| u.chars).collect::<Vec<_>>(), [1, 1, 2, 7, 6]);
        assert_eq!(s.units.iter().map(|u| u.chars).sum::<usize>(), s.text.chars().count());
        assert!(s.units.windows(2).all(|w| w[1].t >= w[0].t) && s.dur <= 4.0);
        let end = s.units.last().map(|u| u.t + u.d).unwrap();
        assert!(end <= s.dur, "{end}");
    }

    #[test]
    fn colors_run_from_the_first_stop_to_the_last() {
        let stops = [Color32::RED, Color32::GREEN, Color32::BLUE];
        assert_eq!(ramp(&stops, 0.0), Color32::RED);
        assert_eq!(ramp(&stops, 0.5), Color32::GREEN);
        assert!(ramp(&stops, 1.0).b() > 250);
        assert_eq!(ramp(&[Color32::WHITE], 0.7), Color32::WHITE);
    }
}
