//! Now playing's record, for a theme with a `ring` around its cover: the music as rays that
//! stand out from the disc, and under the song its album and a row of buttons.

use egui::epaint::{Mesh, Vertex};
use egui::{Color32, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2, pos2, vec2};

use super::widgets;
use super::{Action, App};
use crate::model::Track;
use crate::theme::{self, icon};

/// Rays on each half: the lowest notes at the bottom, the highest at the top.
const RAYS: usize = 48;
/// The disc's side in its column, and the room for the ring on each side of it, as a share
/// of the disc's.
const WIDTH: f32 = 0.62;
const ROOM: f32 = 0.2;
/// What's under the ring: the song, its album and the buttons.
const BELOW: f32 = 158.0;
const MAX_SIDE: f32 = 420.0;
const MIN_SIDE: f32 = 140.0;
const BUTTON: f32 = 40.0;

/// How tall each ray is now, 0 to 1.
pub struct Levels([f32; RAYS]);

impl Default for Levels {
    fn default() -> Self {
        Self([0.0; RAYS])
    }
}

/// The disc in `col`, with its ring over what's under it, in the middle together.
pub fn disc(col: Rect) -> Rect {
    let side = (col.width() * WIDTH).min((col.height() - BELOW) / (1.0 + 2.0 * ROOM)).clamp(MIN_SIDE, MAX_SIDE);
    let whole = side * (1.0 + 2.0 * ROOM) + BELOW;
    let top = col.top() + ((col.height() - whole) / 2.0).max(0.0);
    Rect::from_center_size(pos2(col.center().x, top + side * (0.5 + ROOM)), Vec2::splat(side))
}

/// How far under a disc `side` wide the song's name goes.
pub fn title_gap(side: f32) -> f32 {
    side * ROOM + 6.0
}

/// A band of the spectrum as a ray's height. The bands are in decibels, where a song's all
/// sit high: spread out, so the beat shows, with a little more for the high notes, which are
/// quieter in any song.
fn height(bands: &[f32], ray: usize) -> f32 {
    let at = ray as f32 / (RAYS - 1) as f32 * (bands.len() - 1) as f32;
    let (i, f) = (at as usize, at.fract());
    let v = bands[i] + (bands[(i + 1).min(bands.len() - 1)] - bands[i]) * f;
    if v <= 0.0 {
        return 0.0;
    }
    ((v + 0.12 * ray as f32 / RAYS as f32 - 0.36) / 0.56).clamp(0.0, 1.0).powf(1.6)
}

fn hsl(h: f32, s: f32, l: f32) -> Color32 {
    let k = |n: f32| (n + h / 30.0) % 12.0;
    let a = s * l.min(1.0 - l);
    let c = |n: f32| ((l - a * (k(n) - 3.0).min(9.0 - k(n)).clamp(-1.0, 1.0)) * 255.0).round() as u8;
    Color32::from_rgb(c(0.0), c(8.0), c(4.0))
}

/// The rays around `art`, under the cover. Drawn again at 30 fps while they move.
pub(super) fn paint(app: &mut App, ui: &Ui, art: Rect, now: f64) {
    let playing = app.playing() && !super::shell::on_phone(app);
    let bands = app.audio.status.spectrum();
    let id = egui::Id::unique("np-ring-last-frame");
    let dt = (now - ui.data(|d| d.get_temp::<f64>(id)).unwrap_or(now)).clamp(0.0, 0.1) as f32;
    ui.data_mut(|d| d.insert_temp(id, now));
    // Up at once with a beat, and down more slowly, whatever the frame rate.
    let (up, down) = (1.0 - (-dt * 40.0).exp(), 1.0 - (-dt * 9.0).exp());
    let levels = &mut app.ring_levels.0;
    for (i, level) in levels.iter_mut().enumerate() {
        let to = if playing { height(&bands, i) } else { 0.0 };
        *level += (to - *level) * if to > *level { up } else { down };
    }
    let bass = levels[..6].iter().sum::<f32>() / 6.0;
    let side = art.width();
    let r0 = side / 2.0 + side * 0.028 + bass * side * 0.014;
    let p = ui.painter();
    glow(p, art.center(), r0 - 6.0, r0 + side * (0.17 + bass * 0.07), hsl(222.0, 1.0, 0.64).gamma_multiply(0.2 + bass * 0.22));
    let n = RAYS * 2;
    let width = (std::f32::consts::TAU * r0 / n as f32 * 0.46).max(2.0);
    let spin = (now / 14.0) as f32 % std::f32::consts::TAU;
    for i in 0..n {
        let k = if i < RAYS { i } else { n - 1 - i };
        let level = levels[k];
        let dir = Vec2::angled(std::f32::consts::FRAC_PI_2 + (i as f32 + 0.5) / n as f32 * std::f32::consts::TAU + if playing { spin } else { app.ring_rest });
        let color = hsl(188.0 + k as f32 / RAYS as f32 * 92.0, 0.92, 0.64 + level * 0.1).gamma_multiply(0.72 + level * 0.28);
        let (a, b) = (art.center() + dir * r0, art.center() + dir * (r0 + side * (0.014 + level * 0.155)));
        p.line_segment([a, b], Stroke::new(width, color));
        // Round ends.
        p.circle_filled(b, width / 2.0, color);
    }
    // Paused, it stops where it is rather than jump.
    if playing {
        app.ring_rest = spin;
    }
    if !app.window_hidden && (playing || app.ring_levels.0.iter().any(|l| *l > 0.004)) {
        super::pace::repaint_after(ui.ctx(), std::time::Duration::from_millis(33));
    }
}

/// Light that fades from `inner` out to `outer`.
fn glow(p: &egui::Painter, c: Pos2, inner: f32, outer: f32, color: Color32) {
    const STEPS: u32 = 72;
    let mut mesh = Mesh::default();
    let at = |r: f32, i: u32| c + Vec2::angled(i as f32 / STEPS as f32 * std::f32::consts::TAU) * r;
    // Two bands, for a fall that's quick at first.
    let rings = [(inner, color), (inner + (outer - inner) * 0.4, color.gamma_multiply(0.38)), (outer, Color32::TRANSPARENT)];
    for i in 0..=STEPS {
        for (r, color) in rings {
            mesh.vertices.push(Vertex { pos: at(r, i), uv: egui::epaint::WHITE_UV, color });
        }
    }
    for i in 0..STEPS {
        for k in 0..2 {
            let v = i * 3 + k;
            mesh.indices.extend_from_slice(&[v, v + 1, v + 3, v + 1, v + 4, v + 3]);
        }
    }
    p.add(Shape::mesh(mesh));
}

/// The album's name and the buttons, from `top` down, in the middle at `x`.
pub(super) fn song_buttons(app: &mut App, ui: &mut Ui, x: f32, top: f32, width: f32, track: &Track) {
    if let Some(album) = track.album.as_ref().filter(|a| !a.name.is_empty()) {
        let g = widgets::galley(ui, &album.name, theme::regular(13.0), Color32::from_white_alpha(140), width);
        ui.painter().galley(pos2(x - g.size().x / 2.0, top), g, Color32::WHITE);
    }
    let liked = app.heard_liked();
    let saved = crate::downloads::file_for(track);
    let buttons = [
        (icon::HEART, if liked { crate::tr!("ui-unlike") } else { crate::tr!("ui-like-song") }),
        (icon::LIST_PLUS, crate::tr!("ui-add-playlist")),
        if saved.is_some() { (icon::FOLDER_OPEN, crate::tr!("widget-show-in-folder")) } else { (icon::DOWNLOAD, crate::tr!("settings-download")) },
        (icon::RADIO, crate::tr!("player-start-radio")),
    ];
    const GAP: f32 = 11.0;
    let left = x - (BUTTON * buttons.len() as f32 + GAP * (buttons.len() - 1) as f32) / 2.0;
    for (i, (glyph, name)) in buttons.into_iter().enumerate() {
        let r = Rect::from_min_size(pos2(left + i as f32 * (BUTTON + GAP), top + 32.0), Vec2::splat(BUTTON));
        let resp = widgets::named(ui.interact(r, ui.scope_id().with(("np-song-button", i)), Sense::click()), name).on_hover_text(name).on_hover_cursor(egui::CursorIcon::PointingHand);
        let h = theme::anim_bool(ui.ctx(), resp.id.with("h"), resp.hovered(), 0.12);
        ui.painter().circle(r.center(), BUTTON / 2.0, Color32::from_white_alpha((30.0 + 26.0 * h) as u8), Stroke::new(1.0, Color32::from_white_alpha(44)));
        if i == 0 && liked {
            let red = Color32::from_rgb(255, 77, 109);
            super::ratings::unlike_heart(ui, r.center(), 18.0, 1.0, red, red, 0.0);
        } else {
            widgets::icon_at(ui, r.center(), glyph, 18.0, Color32::WHITE);
        }
        if !resp.clicked() {
            continue;
        }
        match i {
            0 => {
                if let Some(rating) = app.heard_like_action(!liked) {
                    app.actions.push(rating);
                }
            }
            1 => app.actions.push(Action::AddToPlaylist(vec![track.clone()])),
            2 => match &saved {
                Some(path) => crate::downloads::show_file(path),
                None => app.actions.push(Action::Download(track.clone())),
            },
            _ => app.actions.push(Action::Radio(track.clone())),
        }
    }
}

/// Under the artists' line, whose text is `artist_px`: where `song_buttons` starts.
pub fn buttons_top(artists: f32, artist_px: f32) -> f32 {
    artists + artist_px * 1.5 + vec2(0.0, 2.0).y
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_disc_its_ring_and_the_buttons_fit_their_column() {
        for size in [vec2(460.0, 640.0), vec2(900.0, 560.0), vec2(380.0, 900.0), vec2(1200.0, 1300.0)] {
            let col = Rect::from_min_size(pos2(30.0, 50.0), size);
            let art = disc(col);
            assert!((MIN_SIDE..=MAX_SIDE).contains(&art.width()), "{size}");
            let around = art.expand(art.width() * ROOM);
            assert!(col.expand(0.5).contains_rect(around), "{size}: {around}");
            assert!(around.bottom() + BELOW <= col.bottom() + 0.5, "{size}");
        }
    }

    #[test]
    fn a_louder_band_is_a_taller_ray_and_silence_none() {
        let mut bands = [0.0; crate::audio::spectrum::BARS];
        assert!((0..RAYS).all(|i| height(&bands, i) == 0.0));
        bands.fill(0.6);
        let mid = height(&bands, 10);
        bands.fill(0.9);
        assert!(mid > 0.1 && height(&bands, 10) > mid && height(&bands, RAYS - 1) <= 1.0);
    }

    #[test]
    fn hues_are_the_ones_named() {
        assert_eq!((hsl(0.0, 1.0, 0.5), hsl(120.0, 1.0, 0.5), hsl(240.0, 1.0, 0.5)), (Color32::RED, Color32::GREEN, Color32::BLUE));
    }
}
