//! Dynamic EQ frequency response graph (ToneX #33): what a dynamic EQ does to the spectrum, drawn
//! the way the Parametric EQ panel draws its curve, plus the parts only a dynamic EQ has:
//!
//! - the **static curve**: the bands at their static gain (what plays while the signal stays below
//!   every threshold);
//! - the **live curve**: the bands at the gain the device reports right now;
//! - **range shading** per band: everywhere that band's gain can move, from its static gain to
//!   static + range x amount;
//! - **band points** to drag: left / right = frequency, up / down = static gain, wheel = Q,
//!   double-click = static gain back to 0 dB.
//!
//! The model is the common parallel dynamic EQ: every band is a constant-peak band-pass `BP` at its
//! frequency and Q, and the output is `x + sum((g - 1) * BP(x))`, so the response at a frequency is
//! `|1 + sum((g - 1) * BP(e^jw))|`. Device-neutral: the caller passes plain Hz / dB / Q per band and
//! gets the edits back in the same units.

use super::eq_q_handles;
use super::eq_spectrum::{self, SpectrumFeed, SpectrumShow};
use crate::theme;
use crate::widgets::wheel_steps;
use eframe::egui::{self, pos2, vec2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Stroke};

/// Sample rate the response is computed at (the devices run their DSP at 48 kHz).
pub const GRAPH_FS: f32 = 48_000.0;
/// The graph's dB range: +-this.
pub const GRAPH_DB: f32 = 26.0;

/// One band, as the graph shows it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DynEqBandView {
    /// The band runs.
    pub on: bool,
    pub freq_hz: f32,
    pub q: f32,
    /// Gain while the band's level stays below its threshold.
    pub static_db: f32,
    /// How far the gain moves (at full amount) above the threshold; negative cuts.
    pub range_db: f32,
    /// The gain the device reports now, if it reports one.
    pub live_db: Option<f32>,
    pub color: Color32,
}

/// What the user did on the graph.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DynEqGraphEdit {
    /// Dragged band `band` to `freq_hz` / `static_db` (emitted even if `on == false` so callers can auto-enable it).
    Move {
        band: usize,
        freq_hz: f32,
        static_db: f32,
    },
    /// Wheel on band `band`: Q up (`> 0`) or down by that many steps.
    Q { band: usize, steps: i32 },
    /// Dragged or double-clicked a Q-width handle on band `band` to exact `q`.
    SetQ { band: usize, q: f32 },
    /// Dragged or double-clicked the vertical Dynamic Range handle on band `band`.
    SetRange { band: usize, range_db: f32 },
    /// Double-click on band `band`: static gain back to 0 dB.
    ResetGain { band: usize },
}

/// The gain limits a band's movement is clamped to (what the device can play).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GainLimits {
    pub min_db: f32,
    pub max_db: f32,
}

impl Default for GainLimits {
    fn default() -> Self {
        Self {
            min_db: -36.0,
            max_db: 18.0,
        }
    }
}

/// Complex response of a constant-peak (0 dB) RBJ band-pass at `w` (rad/sample).
fn bandpass_at(freq_hz: f32, q: f32, w: f64) -> (f64, f64) {
    let f0 = freq_hz.clamp(10.0, 21_000.0) as f64;
    let q = q.clamp(0.1, 40.0) as f64;
    let w0 = std::f64::consts::TAU * f0 / GRAPH_FS as f64;
    let alpha = w0.sin() / (2.0 * q);
    let a0 = 1.0 + alpha;
    let (b0, a1, a2) = (alpha / a0, -2.0 * w0.cos() / a0, (1.0 - alpha) / a0);
    // H(z) = b0 (1 - z^-2) / (1 + a1 z^-1 + a2 z^-2), z = e^jw
    let (c1, s1, c2, s2) = (w.cos(), w.sin(), (2.0 * w).cos(), (2.0 * w).sin());
    let (nr, ni) = (b0 * (1.0 - c2), b0 * s2);
    let (dr, di) = (1.0 + a1 * c1 + a2 * c2, -(a1 * s1 + a2 * s2));
    let den = dr * dr + di * di;
    if den <= 1e-30 {
        return (0.0, 0.0);
    }
    ((nr * dr + ni * di) / den, (ni * dr - nr * di) / den)
}

fn db_to_lin(db: f32) -> f64 {
    10f64.powf(db as f64 / 20.0)
}

/// Response (dB) at `hz` with band `k` at linear gain `gains[k]` (bands that are off add nothing).
pub fn response_db(bands: &[DynEqBandView], gains_db: &[f32], hz: f32) -> f32 {
    let w = std::f64::consts::TAU * hz as f64 / GRAPH_FS as f64;
    let (mut re, mut im) = (1.0f64, 0.0f64);
    for (b, &g) in bands.iter().zip(gains_db) {
        if !b.on {
            continue;
        }
        let (hr, hi) = bandpass_at(b.freq_hz, b.q, w);
        let d = db_to_lin(g) - 1.0;
        re += d * hr;
        im += d * hi;
    }
    (10.0 * (re * re + im * im).max(1e-12).log10()) as f32
}

fn hz_to_x(rect: Rect, hz: f32) -> f32 {
    let norm = ((hz.clamp(20.0, 20_000.0) / 20.0).log10() / 3.0).clamp(0.0, 1.0);
    rect.left() + norm * rect.width()
}

fn x_to_hz(rect: Rect, x: f32) -> f32 {
    let norm = ((x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0);
    20.0 * 1000.0_f32.powf(norm)
}

fn db_to_y(rect: Rect, db: f32) -> f32 {
    let norm =
        (1.0 - (db.clamp(-GRAPH_DB, GRAPH_DB) + GRAPH_DB) / (2.0 * GRAPH_DB)).clamp(0.0, 1.0);
    rect.top() + norm * rect.height()
}

fn y_to_db(rect: Rect, y: f32) -> f32 {
    let norm = ((y - rect.top()) / rect.height().max(1.0)).clamp(0.0, 1.0);
    GRAPH_DB - norm * 2.0 * GRAPH_DB
}

/// A filled band between two curves of the same x positions.
fn fill_between(p: &egui::Painter, top: &[Pos2], bottom: &[Pos2], color: Color32) {
    if top.len() < 2 || top.len() != bottom.len() {
        return;
    }
    let mut mesh = egui::Mesh::default();
    let uv = egui::epaint::WHITE_UV;
    for (a, b) in top.iter().zip(bottom) {
        mesh.vertices
            .push(egui::epaint::Vertex { pos: *a, uv, color });
        mesh.vertices
            .push(egui::epaint::Vertex { pos: *b, uv, color });
    }
    for i in 0..(top.len() - 1) as u32 {
        let v = i * 2;
        mesh.indices
            .extend_from_slice(&[v, v + 2, v + 3, v, v + 3, v + 1]);
    }
    p.add(egui::Shape::mesh(mesh));
}

fn grid(p: &egui::Painter, rect: Rect) {
    p.rect_filled(rect, CornerRadius::same(8), Color32::from_rgb(16, 18, 24));
    let label = Color32::from_rgb(95, 102, 118);
    for &(hz, lbl) in &[
        (50.0, "50"),
        (100.0, "100"),
        (250.0, "250"),
        (500.0, "500"),
        (1000.0, "1k"),
        (2000.0, "2k"),
        (4000.0, "4k"),
        (8000.0, "8k"),
        (16000.0, "16k"),
    ] {
        let x = hz_to_x(rect, hz);
        p.line_segment(
            [pos2(x, rect.top()), pos2(x, rect.bottom())],
            Stroke::new(1.0_f32, Color32::from_rgb(30, 34, 42)),
        );
        p.text(
            pos2(x + 3.0, rect.bottom() - 4.0),
            egui::Align2::LEFT_BOTTOM,
            lbl,
            FontId::monospace(9.0),
            label,
        );
    }
    for &(db, lbl) in &[
        (24.0, "+24"),
        (18.0, ""),
        (12.0, "+12"),
        (6.0, ""),
        (0.0, "0 dB"),
        (-6.0, ""),
        (-12.0, "-12"),
        (-18.0, ""),
        (-24.0, "-24"),
    ] {
        let y = db_to_y(rect, db);
        let col = if db == 0.0 {
            Color32::from_rgb(60, 66, 80)
        } else {
            Color32::from_rgb(28, 31, 40)
        };
        p.line_segment(
            [pos2(rect.left(), y), pos2(rect.right(), y)],
            Stroke::new(1.0_f32, col),
        );
        if !lbl.is_empty() {
            let (pos, align) = if db >= 24.0 {
                (pos2(rect.left() + 5.0, y + 1.0), egui::Align2::LEFT_TOP)
            } else {
                (pos2(rect.left() + 5.0, y - 2.0), egui::Align2::LEFT_BOTTOM)
            };
            p.text(pos, align, lbl, FontId::monospace(9.0), label);
        }
    }
}

/// The graph, `height` px tall, the full width. `amount` (0..1) scales every band's range, as the
/// device does; `accent` draws the live curve. `selected` is the band whose controls the caller
/// shows; a click or drag selects.
#[allow(clippy::too_many_arguments)]
pub fn show_dyneq_graph(
    ui: &mut egui::Ui,
    id: egui::Id,
    accent: Color32,
    bands: &[DynEqBandView],
    amount: f32,
    limits: GainLimits,
    selected: &mut usize,
    height: f32,
) -> Option<DynEqGraphEdit> {
    show_dyneq_graph_live(ui, id, accent, bands, amount, limits, selected, height, None)
}

/// [`show_dyneq_graph`] with the live signal (`crate::views::eq_spectrum`): `live` `Some` =
/// the app can feed frames (the "Live signal" choice shows; `Some(None)` = none yet), its newest
/// frame behind the curves.
#[allow(clippy::too_many_arguments)]
pub fn show_dyneq_graph_live(
    ui: &mut egui::Ui,
    id: egui::Id,
    accent: Color32,
    bands: &[DynEqBandView],
    amount: f32,
    limits: GainLimits,
    selected: &mut usize,
    height: f32,
    live: Option<Option<SpectrumFeed>>,
) -> Option<DynEqGraphEdit> {
    let spectrum = live.map(|feed| {
        let shown = eq_spectrum::show_picker(ui, feed.is_some());
        (
            eq_spectrum::smoothed(
                ui.ctx(),
                id,
                feed.filter(|_| shown != SpectrumShow::Off),
            ),
            shown,
        )
    });
    let spectrum = spectrum.filter(|(_, shown)| *shown != SpectrumShow::Off);

    let width = ui.available_width().max(240.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let p = ui.painter().with_clip_rect(rect);
    grid(&p, rect);
    if let Some((s, shown)) = spectrum {
        eq_spectrum::paint_curves(&p, rect, &s, shown, |hz| hz_to_x(rect, hz));
    }

    let steps = ((rect.width() / 2.0) as usize).clamp(96, 720);
    let xs: Vec<f32> = (0..=steps)
        .map(|s| rect.left() + rect.width() * s as f32 / steps as f32)
        .collect();
    let curve = |gains: &[f32]| -> Vec<Pos2> {
        xs.iter()
            .map(|&x| {
                pos2(
                    x,
                    db_to_y(rect, response_db(bands, gains, x_to_hz(rect, x))),
                )
            })
            .collect()
    };
    let amount = amount.clamp(0.0, 1.0);
    let clamp = |db: f32| db.clamp(limits.min_db, limits.max_db);

    // Range shading: each band alone, from its static gain to where its range can take it.
    for (k, b) in bands.iter().enumerate() {
        if !b.on || (b.range_db * amount).abs() < 0.05 {
            continue;
        }
        let mut lo = vec![0.0f32; bands.len()];
        let mut hi = lo.clone();
        lo[k] = clamp(b.static_db);
        hi[k] = clamp(b.static_db + b.range_db * amount);
        let col = Color32::from_rgba_unmultiplied(
            b.color.r(),
            b.color.g(),
            b.color.b(),
            if k == *selected { 54 } else { 30 },
        );
        fill_between(&p, &curve(&lo), &curve(&hi), col);
    }

    // Static curve (what plays below the thresholds), then the live one on top.
    let statics: Vec<f32> = bands.iter().map(|b| clamp(b.static_db)).collect();
    let static_pts = curve(&statics);
    let zero: Vec<Pos2> = xs.iter().map(|&x| pos2(x, db_to_y(rect, 0.0))).collect();
    fill_between(
        &p,
        &static_pts,
        &zero,
        Color32::from_rgba_unmultiplied(200, 205, 215, 14),
    );
    p.add(egui::Shape::line(
        static_pts,
        Stroke::new(1.5_f32, Color32::from_rgb(150, 156, 170)),
    ));
    if bands.iter().any(|b| b.on && b.live_db.is_some()) {
        let live: Vec<f32> = bands
            .iter()
            .map(|b| clamp(b.live_db.unwrap_or(b.static_db)))
            .collect();
        p.add(egui::Shape::line(
            curve(&live),
            Stroke::new(2.2_f32, accent),
        ));
    }

    // Band points first; selected band's Q/Range handles win hit-testing over overlapping neighbor
    // nodes and paint on top.
    let ptr_for_hit = ui.input(|i| i.pointer.press_origin().or_else(|| i.pointer.hover_pos()));
    let sel_for_handles = (!bands.is_empty()).then(|| (*selected).min(bands.len() - 1));
    let handle_blocks_node = |k: usize, node_center: Pos2| -> bool {
        let Some(si) = sel_for_handles else {
            return false;
        };
        if k == si {
            return false;
        }
        let sb = bands[si];
        let s_center = pos2(hz_to_x(rect, sb.freq_hz), db_to_y(rect, sb.static_db));
        let tip_y = range_handle_tip_y(rect, s_center.y, sb.static_db, sb.range_db, amount, limits);
        let range_hit = Rect::from_center_size(pos2(s_center.x, tip_y), vec2(18.0, 18.0));
        let covered = eq_q_handles::handles_contain(rect, s_center, sb.q, node_center)
            || range_hit.contains(node_center);
        covered
            || ptr_for_hit.is_some_and(|pos| {
                eq_q_handles::handles_contain(rect, s_center, sb.q, pos)
                    || range_hit.contains(pos)
            })
    };
    let mut edit = None;
    for (k, b) in bands.iter().enumerate() {
        let center = pos2(hz_to_x(rect, b.freq_hz), db_to_y(rect, b.static_db));
        let hit = Rect::from_center_size(center, vec2(20.0, 20.0));
        let sense = if handle_blocks_node(k, center) {
            Sense::hover()
        } else {
            Sense::click_and_drag()
        };
        let resp = ui.interact(hit, id.with(("dyneq_node", k)), sense);
        if resp.clicked() || resp.dragged() {
            *selected = k;
        }
        if resp.double_clicked() {
            edit = Some(DynEqGraphEdit::ResetGain { band: k });
        } else if resp.dragged() {
            if let Some(ptr) = resp.interact_pointer_pos() {
                edit = Some(DynEqGraphEdit::Move {
                    band: k,
                    freq_hz: x_to_hz(rect, ptr.x),
                    static_db: y_to_db(rect, ptr.y).clamp(-12.0, 12.0),
                });
            }
        }
        let w = wheel_steps(ui, &resp);
        if w != 0 {
            *selected = k;
            edit = Some(DynEqGraphEdit::Q { band: k, steps: w });
        }

        // Where the band is now, joined to its point.
        if let (true, Some(live)) = (b.on, b.live_db) {
            let ly = db_to_y(rect, clamp(live));
            if (ly - center.y).abs() > 1.5 {
                p.line_segment(
                    [center, pos2(center.x, ly)],
                    Stroke::new(1.5_f32, b.color.gamma_multiply(0.7)),
                );
                p.circle_filled(pos2(center.x, ly), 3.0, b.color);
            }
        }
        let is_sel = *selected == k;
        let r = if is_sel {
            9.5
        } else if resp.hovered() {
            8.5
        } else {
            7.5
        };
        if is_sel {
            p.circle_stroke(
                center,
                r + 3.0,
                Stroke::new(1.5_f32, b.color.gamma_multiply(0.55)),
            );
        }
        let fill = if b.on {
            b.color
        } else {
            Color32::from_rgb(44, 48, 60)
        };
        p.circle_filled(center, r, fill);
        p.circle_stroke(
            center,
            r,
            Stroke::new(1.2_f32, Color32::from_rgb(18, 20, 26)),
        );
        let txt = if b.on {
            Color32::from_rgb(14, 16, 20)
        } else {
            theme::MUTED
        };
        p.text(
            center,
            egui::Align2::CENTER_CENTER,
            format!("{}", k + 1),
            FontId::proportional(if is_sel { 10.5 } else { 9.5 }),
            txt,
        );
        let drag_hint = if b.on {
            "Drag: Frequency / Gain"
        } else {
            "Drag: Enable & move Frequency / Gain"
        };
        resp.on_hover_text(format!(
            "Band {}{} · {:.0} Hz · Q {:.2}\nGain {:+.1} dB · Range {:+.1} dB\n{drag_hint} · Drag handles / Wheel: Q · Vertical handle: Range · Double-click: Gain 0 dB",
            k + 1,
            if b.on { "" } else { " (off)" },
            b.freq_hz,
            b.q,
            b.static_db,
            b.range_db,
        ));
    }

    if !bands.is_empty() {
        let sel_idx = (*selected).min(bands.len() - 1);
        *selected = sel_idx;
        let sb = bands[sel_idx];
        let s_center = pos2(hz_to_x(rect, sb.freq_hz), db_to_y(rect, sb.static_db));
        if let Some(new_q) = eq_q_handles::show_q_handles(
            ui,
            &p,
            rect,
            id.with(("dyneq_q", sel_idx)),
            s_center,
            9.5,
            sb.q,
            1.41,
            sb.color,
        ) {
            edit = Some(DynEqGraphEdit::SetQ {
                band: sel_idx,
                q: new_q,
            });
        }
        if let Some(new_range) = show_range_handle(
            ui,
            &p,
            rect,
            id.with(("dyneq_range_handle", sel_idx)),
            s_center,
            9.5,
            sb.static_db,
            sb.range_db,
            amount,
            limits,
            sb.color,
        ) {
            edit = Some(DynEqGraphEdit::SetRange {
                band: sel_idx,
                range_db: new_range,
            });
        }
    }

    p.rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(1.0_f32, Color32::from_rgb(48, 52, 64)),
        egui::StrokeKind::Inside,
    );
    edit
}

/// Minimum vertical clearance (px) from node center to the Dynamic Range diamond handle tip.
const MIN_RANGE_PX: f32 = 19.0;

fn range_handle_tip_y(
    rect: Rect,
    center_y: f32,
    static_db: f32,
    range_db: f32,
    amount: f32,
    limits: GainLimits,
) -> f32 {
    let eff_amount = if amount > 0.05 { amount } else { 1.0 };
    let target_db = (static_db + range_db * eff_amount).clamp(limits.min_db, limits.max_db);
    let raw_y = db_to_y(rect, target_db);
    let lo_y = rect.top() + 7.0;
    let hi_y = rect.bottom() - 7.0;
    if (raw_y - center_y).abs() >= MIN_RANGE_PX {
        raw_y.clamp(lo_y, hi_y)
    } else {
        let mut dir = if range_db > 0.05 { -1.0_f32 } else { 1.0_f32 };
        let candidate = center_y + dir * MIN_RANGE_PX;
        if candidate < lo_y || candidate > hi_y {
            dir = -dir;
        }
        (center_y + dir * MIN_RANGE_PX).clamp(lo_y, hi_y)
    }
}

#[allow(clippy::too_many_arguments)]
fn show_range_handle(
    ui: &mut egui::Ui,
    p: &egui::Painter,
    rect: Rect,
    id: egui::Id,
    center: Pos2,
    node_r: f32,
    static_db: f32,
    range_db: f32,
    amount: f32,
    limits: GainLimits,
    color: Color32,
) -> Option<f32> {
    let eff_amount = if amount > 0.05 { amount } else { 1.0 };
    let tip_y = range_handle_tip_y(rect, center.y, static_db, range_db, amount, limits);
    let tip = pos2(center.x, tip_y);
    let hit = Rect::from_center_size(tip, vec2(18.0, 18.0));
    let resp = ui.interact(hit, id, Sense::click_and_drag());
    if resp.hovered() || resp.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
    }

    let mut edited: Option<f32> = None;
    let mut shown_range = range_db;
    let grab_id = id.with("range_grab_offset_y");
    if resp.double_clicked() {
        edited = Some(0.0);
        shown_range = 0.0;
        ui.ctx().data_mut(|d| d.remove::<f32>(grab_id));
    } else if resp.dragged() {
        if resp.drag_started() {
            let start_pos = ui
                .input(|i| i.pointer.press_origin())
                .or_else(|| resp.interact_pointer_pos());
            if let Some(start) = start_pos {
                let true_y = db_to_y(
                    rect,
                    (static_db + range_db * eff_amount).clamp(limits.min_db, limits.max_db),
                );
                ui.ctx()
                    .data_mut(|d| d.insert_temp(grab_id, true_y - start.y));
            }
        }
        if let Some(ptr) = resp.interact_pointer_pos() {
            let offset = ui
                .ctx()
                .data(|d| d.get_temp::<f32>(grab_id))
                .unwrap_or(0.0);
            let ptr_db = y_to_db(rect, ptr.y + offset);
            let mut next = ((ptr_db - static_db) / eff_amount).clamp(-24.0, 24.0);
            if next.abs() < 0.35 {
                next = 0.0;
            }
            edited = Some(next);
            shown_range = next;
        }
    } else {
        ui.ctx().data_mut(|d| d.remove::<f32>(grab_id));
    }

    // Thin vertical stem from node rim to diamond handle.
    let stem_dir = if tip_y >= center.y { 1.0_f32 } else { -1.0_f32 };
    let stem_start = pos2(center.x, center.y + stem_dir * (node_r + 2.0));
    let stem_end = pos2(center.x, tip_y - stem_dir * 5.0);
    if (stem_end.y - stem_start.y) * stem_dir > 0.5 {
        p.line_segment(
            [stem_start, stem_end],
            Stroke::new(1.25_f32, color.gamma_multiply(0.75)),
        );
    }

    // 4-point diamond handle (distinct from circular horizontal Q handles).
    let active = resp.hovered() || resp.dragged();
    let hr = if active { 6.0_f32 } else { 5.0_f32 };
    let core = if resp.dragged() {
        color.gamma_multiply(0.55)
    } else {
        Color32::from_rgb(20, 22, 28)
    };
    let pts = vec![
        pos2(tip.x, tip.y - hr),
        pos2(tip.x + hr, tip.y),
        pos2(tip.x, tip.y + hr),
        pos2(tip.x - hr, tip.y),
    ];
    p.add(egui::Shape::convex_polygon(
        pts,
        core,
        Stroke::new(1.6_f32, color),
    ));

    let dragged = resp.dragged();
    resp.on_hover_text(format!(
        "Dynamic Range {:+.1} dB\nDrag vertically: adjust dynamic range · Double-click: reset 0 dB",
        range_db
    ));

    if dragged {
        let label = format!("Range {:+.1} dB", shown_range);
        let galley = p.layout_no_wrap(label, FontId::monospace(10.0), Color32::WHITE);
        let pad = vec2(6.0, 2.5);
        let sz = galley.size() + pad * 2.0;
        let side = if tip.x < rect.center().x { 1.0 } else { -1.0 };
        let bx = (tip.x + side * (hr + 8.0 + sz.x * 0.5))
            .clamp(rect.left() + sz.x * 0.5 + 4.0, rect.right() - sz.x * 0.5 - 4.0);
        let by = tip.y.clamp(rect.top() + sz.y * 0.5 + 4.0, rect.bottom() - sz.y * 0.5 - 4.0);
        let badge_rect = Rect::from_center_size(pos2(bx, by), sz);
        p.rect_filled(
            badge_rect,
            CornerRadius::same(4),
            Color32::from_rgba_unmultiplied(16, 18, 24, 228),
        );
        p.rect_stroke(
            badge_rect,
            CornerRadius::same(4),
            Stroke::new(1.0_f32, color.gamma_multiply(0.8)),
            egui::StrokeKind::Inside,
        );
        p.galley(badge_rect.min + pad, galley, Color32::WHITE);
    }

    edited
}

#[cfg(test)]
mod tests {
    use super::*;

    fn band(freq_hz: f32, q: f32, static_db: f32) -> DynEqBandView {
        DynEqBandView {
            on: true,
            freq_hz,
            q,
            static_db,
            range_db: -6.0,
            live_db: None,
            color: Color32::WHITE,
        }
    }

    #[test]
    fn a_band_at_its_gain_peaks_there_and_leaves_the_rest_alone() {
        let b = [band(1000.0, 1.0, -6.0)];
        assert!(
            (response_db(&b, &[-6.0], 1000.0) + 6.0).abs() < 0.05,
            "{}",
            response_db(&b, &[-6.0], 1000.0)
        );
        assert!(response_db(&b, &[-6.0], 30.0).abs() < 0.3);
        assert!(response_db(&b, &[-6.0], 18_000.0).abs() < 0.3);
        assert!(response_db(&b, &[0.0], 1000.0).abs() < 1e-4, "0 dB: flat");
        let boost = response_db(&b, &[6.0], 1000.0);
        assert!((boost - 6.0).abs() < 0.05, "{boost}");
    }

    #[test]
    fn bands_that_are_off_add_nothing_and_two_bands_sum() {
        let mut b = [band(100.0, 1.0, -6.0), band(5000.0, 1.0, -6.0)];
        b[1].on = false;
        assert!(response_db(&b, &[-6.0, -6.0], 5000.0).abs() < 0.3);
        b[1].on = true;
        assert!(response_db(&b, &[-6.0, -6.0], 5000.0) < -5.5);
        assert!(response_db(&b, &[-6.0, -6.0], 100.0) < -5.5);
    }

    #[test]
    fn the_scale_round_trips() {
        let r = Rect::from_min_size(pos2(10.0, 20.0), vec2(400.0, 160.0));
        for hz in [20.0, 108.0, 1000.0, 19_000.0] {
            assert!((x_to_hz(r, hz_to_x(r, hz)) - hz).abs() / hz < 1e-3);
        }
        for db in [-24.0, -18.0, -6.0, 0.0, 12.0, 24.0] {
            let y = db_to_y(r, db);
            assert!(r.top() < y && y < r.bottom());
            assert!((y_to_db(r, y) - db).abs() < 1e-3);
        }
    }

    #[test]
    fn live_spectrum_shows_picker_and_curves_only_when_enabled() {
        let bands = [band(250.0, 1.4, -3.0), band(2000.0, 1.2, 2.5)];
        let mut frame = super::eq_spectrum::SpectrumFrame::default();
        frame.input[24] = -18.0;
        frame.output[24] = -24.0;
        let feed = SpectrumFeed {
            frame: &frame,
            seq: 1,
        };
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(520.0, 260.0))),
            ..Default::default()
        };

        let ctx_live = egui::Context::default();
        let mut sel = 0;
        let out_live = ctx_live.run(raw.clone(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                show_dyneq_graph_live(
                    ui,
                    egui::Id::new("dyneq_live_test"),
                    Color32::from_rgb(95, 210, 175),
                    &bands,
                    1.0,
                    GainLimits::default(),
                    &mut sel,
                    176.0,
                    Some(Some(feed)),
                );
            });
        });
        let has_picker = out_live.shapes.iter().any(|cs| {
            matches!(&cs.shape, egui::Shape::Text(t) if t.galley.text() == "Live signal")
        });
        assert!(has_picker, "Some(Some(feed)) must show the Live signal picker");

        let ctx_none = egui::Context::default();
        let mut sel_none = 0;
        let out_none = ctx_none.run(raw, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                show_dyneq_graph_live(
                    ui,
                    egui::Id::new("dyneq_none_test"),
                    Color32::from_rgb(95, 210, 175),
                    &bands,
                    1.0,
                    GainLimits::default(),
                    &mut sel_none,
                    176.0,
                    None,
                );
            });
        });
        let has_picker_none = out_none.shapes.iter().any(|cs| {
            matches!(&cs.shape, egui::Shape::Text(t) if t.galley.text() == "Live signal")
        });
        assert!(
            !has_picker_none,
            "None must hide the Live signal picker"
        );
    }

    #[test]
    fn dragging_disabled_band_handle_selects_and_emits_move() {
        let mut bands = [band(100.0, 1.0, 0.0), band(1000.0, 1.0, 0.0)];
        bands[1].on = false;
        let graph_rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(520.0, 176.0));
        let start = pos2(hz_to_x(graph_rect, 1000.0), db_to_y(graph_rect, 0.0));
        let dest = pos2(start.x + 25.0, start.y - 20.0);
        let ctx = egui::Context::default();
        let mut sel = 0;

        let mut run_frame = |t: f64, events: Vec<egui::Event>| -> Option<DynEqGraphEdit> {
            let mut got = None;
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(520.0, 260.0))),
                time: Some(t),
                events,
                ..Default::default()
            };
            let _ = ctx.run(raw, |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        got = show_dyneq_graph_live(
                            ui,
                            egui::Id::new("dyneq_drag_disabled_test"),
                            Color32::from_rgb(95, 210, 175),
                            &bands,
                            1.0,
                            GainLimits::default(),
                            &mut sel,
                            176.0,
                            None,
                        );
                    });
            });
            got
        };

        let _ = run_frame(0.0, vec![]);
        let _ = run_frame(0.1, vec![]);
        let _ = run_frame(
            1.0,
            vec![
                egui::Event::PointerMoved(start),
                egui::Event::PointerButton {
                    pos: start,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Default::default(),
                },
            ],
        );
        let edit = run_frame(1.03, vec![egui::Event::PointerMoved(dest)]);
        assert_eq!(sel, 1);
        assert!(
            matches!(edit, Some(DynEqGraphEdit::Move { band: 1, .. })),
            "expected Move for band 1, got {edit:?}"
        );
    }

    #[test]
    fn q_handles_drag_adjusts_q_double_click_resets_and_center_drag_moves() {
        let mut bands = [band(1000.0, 1.41, 0.0)];
        bands[0].on = false;
        let graph_rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(520.0, 176.0));
        let center = pos2(hz_to_x(graph_rect, 1000.0), db_to_y(graph_rect, 0.0));
        let arm = eq_q_handles::arm_px_for_q(graph_rect.width(), 1.41);
        let r_tip = pos2(center.x + arm, center.y);

        let ctx = egui::Context::default();
        let mut sel = 0;
        let mut run_frame = |t: f64, events: Vec<egui::Event>, b: &[DynEqBandView]| {
            let mut got = None;
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(520.0, 260.0))),
                time: Some(t),
                events,
                ..Default::default()
            };
            let _ = ctx.run(raw, |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        got = show_dyneq_graph_live(
                            ui,
                            egui::Id::new("dyneq_q_handle_test"),
                            Color32::from_rgb(95, 210, 175),
                            b,
                            1.0,
                            GainLimits::default(),
                            &mut sel,
                            176.0,
                            None,
                        );
                    });
            });
            got
        };

        let press = |pos: Pos2| {
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Default::default(),
                },
            ]
        };
        let release = |pos: Pos2| {
            vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Default::default(),
            }]
        };

        // Prime layout.
        let _ = run_frame(0.0, vec![], &bands);
        let _ = run_frame(0.05, vec![], &bands);

        // Drag right handle outward -> Q decreases (wider).
        let _ = run_frame(0.10, press(r_tip), &bands);
        let out_edit = run_frame(
            0.13,
            vec![egui::Event::PointerMoved(pos2(r_tip.x + 28.0, r_tip.y))],
            &bands,
        );
        match out_edit {
            Some(DynEqGraphEdit::SetQ { band: 0, q }) => {
                assert!(q < 1.41, "dragging outward must lower Q, got {q}");
            }
            other => panic!("expected SetQ outward, got {other:?}"),
        }
        // Drag inward past initial tip -> Q increases (narrower).
        let in_edit = run_frame(
            0.16,
            vec![egui::Event::PointerMoved(pos2(r_tip.x - 20.0, r_tip.y))],
            &bands,
        );
        match in_edit {
            Some(DynEqGraphEdit::SetQ { band: 0, q }) => {
                assert!(q > 1.41, "dragging inward must raise Q, got {q}");
            }
            other => panic!("expected SetQ inward, got {other:?}"),
        }
        let _ = run_frame(0.19, release(pos2(r_tip.x - 20.0, r_tip.y)), &bands);

        // Double-click right handle resets Q to 1.41.
        bands[0].q = 4.5;
        let arm_narrow = eq_q_handles::arm_px_for_q(graph_rect.width(), 4.5);
        let r_tip_narrow = pos2(center.x + arm_narrow, center.y);
        let _ = run_frame(0.50, vec![], &bands);
        let _ = run_frame(0.55, press(r_tip_narrow), &bands);
        let _ = run_frame(0.57, release(r_tip_narrow), &bands);
        let _ = run_frame(0.62, press(r_tip_narrow), &bands);
        let reset_edit = run_frame(0.64, release(r_tip_narrow), &bands);
        match reset_edit {
            Some(DynEqGraphEdit::SetQ { band: 0, q }) => {
                assert!((q - 1.41).abs() < 1e-3, "expected reset to 1.41, got {q}");
            }
            other => panic!("expected SetQ reset on double-click, got {other:?}"),
        }

        // Center-node drag still emits Move, never SetQ.
        let _ = run_frame(1.20, press(center), &bands);
        let move_edit = run_frame(
            1.23,
            vec![egui::Event::PointerMoved(pos2(center.x + 18.0, center.y - 16.0))],
            &bands,
        );
        assert!(
            matches!(move_edit, Some(DynEqGraphEdit::Move { band: 0, .. })),
            "center drag must emit Move, got {move_edit:?}"
        );
    }

    #[test]
    fn range_handle_drag_and_double_click_emit_set_range_without_node_conflict() {
        let mut bands = [band(1000.0, 1.41, 0.0)];
        bands[0].on = false;
        bands[0].range_db = -8.0;
        let graph_rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(520.0, 176.0));
        let center = pos2(hz_to_x(graph_rect, 1000.0), db_to_y(graph_rect, 0.0));
        let tip_y = range_handle_tip_y(graph_rect, center.y, 0.0, -8.0, 1.0, GainLimits::default());
        let tip = pos2(center.x, tip_y);

        let ctx = egui::Context::default();
        let mut sel = 0;
        let mut run_frame = |t: f64, events: Vec<egui::Event>, b: &[DynEqBandView]| {
            let mut got = None;
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(520.0, 260.0))),
                time: Some(t),
                events,
                ..Default::default()
            };
            let _ = ctx.run(raw, |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        got = show_dyneq_graph_live(
                            ui,
                            egui::Id::new("dyneq_range_handle_test"),
                            Color32::from_rgb(95, 210, 175),
                            b,
                            1.0,
                            GainLimits::default(),
                            &mut sel,
                            176.0,
                            None,
                        );
                    });
            });
            got
        };

        let press = |pos: Pos2| {
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Default::default(),
                },
            ]
        };
        let release = |pos: Pos2| {
            vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Default::default(),
            }]
        };

        let _ = run_frame(0.0, vec![], &bands);
        let _ = run_frame(0.05, vec![], &bands);

        // Drag downward -> deeper negative dynamic cut.
        let _ = run_frame(0.10, press(tip), &bands);
        let down_edit = run_frame(
            0.13,
            vec![egui::Event::PointerMoved(pos2(tip.x, tip.y + 24.0))],
            &bands,
        );
        match down_edit {
            Some(DynEqGraphEdit::SetRange { band: 0, range_db }) => {
                assert!(range_db < -10.0, "dragging down must deepen cut, got {range_db}");
            }
            other => panic!("expected SetRange down, got {other:?}"),
        }

        // Drag upward above center -> positive dynamic boost.
        let up_dest = pos2(tip.x, center.y - 36.0);
        let up_edit = run_frame(0.16, vec![egui::Event::PointerMoved(up_dest)], &bands);
        match up_edit {
            Some(DynEqGraphEdit::SetRange { band: 0, range_db }) => {
                assert!(range_db > 5.0, "dragging up must give positive boost, got {range_db}");
            }
            other => panic!("expected SetRange up, got {other:?}"),
        }
        let _ = run_frame(0.19, release(up_dest), &bands);

        // Double-click diamond handle resets range to 0.0 dB.
        let _ = run_frame(0.50, vec![], &bands);
        let _ = run_frame(0.55, press(tip), &bands);
        let _ = run_frame(0.57, release(tip), &bands);
        let _ = run_frame(0.62, press(tip), &bands);
        let reset_edit = run_frame(0.64, release(tip), &bands);
        match reset_edit {
            Some(DynEqGraphEdit::SetRange { band: 0, range_db }) => {
                assert!(range_db.abs() < 1e-4, "expected reset to 0.0, got {range_db}");
            }
            other => panic!("expected SetRange reset on double-click, got {other:?}"),
        }

        // Zero-range band: dragging upward 8 px from diamond must go POSITIVE (no -3.25 dB jump!).
        bands[0].range_db = 0.0;
        let zero_tip_y =
            range_handle_tip_y(graph_rect, center.y, 0.0, 0.0, 1.0, GainLimits::default());
        let zero_tip = pos2(center.x, zero_tip_y);
        let _ = run_frame(1.05, vec![], &bands);
        let _ = run_frame(1.08, press(zero_tip), &bands);
        let small_up = run_frame(
            1.11,
            vec![egui::Event::PointerMoved(pos2(zero_tip.x, zero_tip.y - 8.0))],
            &bands,
        );
        match small_up {
            Some(DynEqGraphEdit::SetRange { band: 0, range_db }) => {
                assert!(
                    range_db > 1.0,
                    "dragging 8 px up from range=0 diamond must give positive boost, got {range_db}"
                );
            }
            other => panic!("expected positive SetRange from range=0, got {other:?}"),
        }
        let _ = run_frame(1.13, release(pos2(zero_tip.x, zero_tip.y - 8.0)), &bands);

        // Zero-range band still has clearance from center node so center drag emits Move.
        let _ = run_frame(1.20, vec![], &bands);
        let _ = run_frame(1.25, press(center), &bands);
        let move_edit = run_frame(
            1.28,
            vec![egui::Event::PointerMoved(pos2(center.x + 18.0, center.y - 16.0))],
            &bands,
        );
        assert!(
            matches!(move_edit, Some(DynEqGraphEdit::Move { band: 0, .. })),
            "center drag must emit Move even at range=0, got {move_edit:?}"
        );
    }
}
