//! Drawing a control from its definition and its live state. Play mode, the editor and the layout
//! previews all draw through here, so what you edit is what you play.

use super::kit::{self, mix, rgb, text_on};
use crate::engine::CtlState;
use crate::midi;
use crate::model::{Control, Kind, PadAction, PadMode, TextSize, TiltAxis};
use eframe::egui::{self, pos2, vec2, Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Shape, StrokeKind};
use openrig_core::theme;
use std::f32::consts::PI;
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
pub struct Opts {
    /// Captions with what the control sends.
    pub show_midi: bool,
    pub now: Instant,
    /// A small preview (layout cards): no captions, thinner strokes.
    pub mini: bool,
}

fn radius(r: Rect) -> CornerRadius {
    CornerRadius::same((r.width().min(r.height()) * 0.12).clamp(4.0, 22.0) as u8)
}

fn label_size(r: Rect, mini: bool) -> f32 {
    if mini {
        (r.width().min(r.height()) * 0.28).clamp(5.0, 14.0)
    } else {
        (r.width().min(r.height()) * 0.24).clamp(13.0, 56.0)
    }
}

fn caption(p: &Painter, r: Rect, text: &str, color: Color32) {
    if text.is_empty() || r.height() < 70.0 {
        return;
    }
    let size = (r.height() * 0.085).clamp(11.0, 15.0);
    let g = kit::fit_text(p, text, size, 9.0, r.width() - 12.0, color);
    p.galley(pos2(r.center().x - g.size().x / 2.0, r.bottom() - g.size().y - (r.height() * 0.06).clamp(6.0, 14.0)), g, color);
}

pub fn control(p: &Painter, r: Rect, c: &Control, st: &CtlState, o: Opts) {
    let color = rgb(c.color);
    match &c.kind {
        Kind::Pad { mode, action } => pad(p, r, c, color, *mode, action, st, o),
        Kind::Fader { target, range, .. } => {
            let caption_text = if o.show_midi { midi::describe_continuous(target) } else { String::new() };
            fader(p, r, &c.label, color, st.v[0], &midi::format_value(target, range, st.raw[0]), &caption_text, st, o)
        }
        Kind::Knob { target, range } => {
            let caption_text = if o.show_midi { midi::describe_continuous(target) } else { String::new() };
            knob(p, r, &c.label, color, st.v[0], &midi::format_value(target, range, st.raw[0]), &caption_text, st, o)
        }
        Kind::Xy { x, y, .. } => xy(p, r, c, color, st, o, (midi::describe_continuous(x), midi::describe_continuous(y))),
        Kind::Text { size, filled } => text(p, r, &c.label, color, *size, *filled, o),
        Kind::Tilt { axis, target, range, .. } => tilt(p, r, c, color, *axis, st, o, &midi::format_value(target, range, st.raw[0]), target),
    }
}

#[allow(clippy::too_many_arguments)]
fn pad(p: &Painter, r: Rect, c: &Control, color: Color32, mode: PadMode, action: &PadAction, st: &CtlState, o: Opts) {
    let lit = st.on || st.held > 0;
    let cr = radius(r);
    let fill = if lit { mix(color, Color32::BLACK, 0.08) } else { mix(theme::CARD, color, 0.14) };
    let stroke = if lit { color } else { mix(theme::LINE, color, 0.55) };
    // The glow of a lit pad.
    if lit && !o.mini {
        for (grow, a) in [(10.0, 0.10), (5.0, 0.18)] {
            p.rect_filled(r.expand(grow), CornerRadius::same(cr.nw.saturating_add(grow as u8)), color.gamma_multiply(a));
        }
    }
    p.rect(r, cr, fill, kit::line(if o.mini { 1.0 } else { 2.0 }, stroke), StrokeKind::Inside);
    // The strike flash: white, fading in 260 ms.
    if let Some(t) = st.struck {
        let age = o.now.saturating_duration_since(t).as_secs_f32();
        if age < 0.26 {
            p.rect_filled(r, cr, Color32::WHITE.gamma_multiply(0.38 * (1.0 - age / 0.26)));
        }
    }
    let fg = if lit { text_on(fill) } else { theme::TEXT };
    let size = label_size(r, o.mini);
    if !c.label.is_empty() {
        let g = kit::fit_text(p, &c.label, size, if o.mini { 4.0 } else { 11.0 }, r.width() - 14.0, fg);
        let dy = if o.show_midi && !o.mini && r.height() >= 70.0 { -r.height() * 0.04 } else { 0.0 };
        p.galley(r.center() - g.size() / 2.0 + vec2(0.0, dy), g, fg);
    }
    if !o.mini {
        if o.show_midi {
            caption(p, r, &midi::describe_pad(action), if lit { fg.gamma_multiply(0.7) } else { theme::MUTED });
        }
        // A latched pad shows its light in the corner.
        if mode == PadMode::Toggle && !matches!(action, PadAction::Program { .. } | PadAction::Page { .. }) {
            let d = (r.width().min(r.height()) * 0.07).clamp(5.0, 9.0);
            let at = pos2(r.right() - d * 2.2, r.top() + d * 2.2);
            p.circle(at, d, if st.on { fg } else { Color32::TRANSPARENT }, kit::line(1.5, if st.on { fg } else { theme::MUTED }));
        }
        if let Some(t) = st.from_host {
            let age = o.now.saturating_duration_since(t);
            if age < Duration::from_millis(400) {
                p.rect_stroke(r.expand(3.0), cr, kit::line(2.0, Color32::WHITE.gamma_multiply(0.5 * (1.0 - age.as_secs_f32() / 0.4))), StrokeKind::Outside);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn fader(p: &Painter, r: Rect, label: &str, color: Color32, v: f32, value: &str, caption_text: &str, st: &CtlState, o: Opts) {
    let cr = radius(r);
    p.rect(r, cr, theme::CARD, kit::line(1.0, if st.held > 0 { color } else { theme::LINE }), StrokeKind::Inside);
    let vertical = r.height() >= r.width();
    let pad = (r.width().min(r.height()) * 0.25).min(0.12 * if vertical { r.height() } else { r.width() });
    // Text above (vertical) or to the left (horizontal) stays out of the track.
    let (track, text_rect) = if vertical {
        let head = if o.mini { 0.0 } else { (r.height() * 0.14).clamp(0.0, 46.0) };
        (Rect::from_min_max(pos2(r.left() + r.width() * 0.22, r.top() + pad.max(head)), pos2(r.right() - r.width() * 0.22, r.bottom() - pad)), r)
    } else {
        (Rect::from_min_max(pos2(r.left() + pad, r.top() + r.height() * 0.25), pos2(r.right() - pad, r.bottom() - r.height() * 0.25)), r)
    };
    let tr = CornerRadius::same((track.width().min(track.height()) * 0.3).clamp(2.0, 14.0) as u8);
    p.rect_filled(track, tr, theme::BG);
    let filled = if vertical {
        Rect::from_min_max(pos2(track.left(), egui::lerp(track.bottom()..=track.top(), v)), track.max)
    } else {
        Rect::from_min_max(track.min, pos2(egui::lerp(track.left()..=track.right(), v), track.bottom()))
    };
    p.rect_filled(filled, tr, mix(color, theme::BG, 0.25));
    // The thumb line.
    let thumb = if vertical {
        let y = filled.top();
        Rect::from_center_size(pos2(track.center().x, y), vec2(track.width() + 10.0, (r.height() * 0.018).clamp(3.0, 7.0)))
    } else {
        let x = filled.right();
        Rect::from_center_size(pos2(x, track.center().y), vec2((r.width() * 0.018).clamp(3.0, 7.0), track.height() + 10.0))
    };
    p.rect_filled(thumb, CornerRadius::same(3), if st.held > 0 { Color32::WHITE } else { color });
    if o.mini {
        return;
    }
    let size = (r.width().min(r.height()) * 0.2).clamp(12.0, 22.0);
    if vertical {
        let g = kit::fit_text(p, label, size, 10.0, r.width() - 8.0, theme::TEXT);
        p.galley(pos2(r.center().x - g.size().x / 2.0, r.top() + 6.0), g, theme::TEXT);
        p.text(pos2(r.center().x, track.bottom() + pad * 0.5), Align2::CENTER_CENTER, value, FontId::proportional((size * 0.75).max(11.0)), theme::MUTED);
    } else {
        p.text(pos2(text_rect.left() + 10.0, r.top() + r.height() * 0.13), Align2::LEFT_CENTER, label, FontId::proportional(size.min(r.height() * 0.2)), theme::TEXT);
        p.text(pos2(r.right() - 10.0, r.top() + r.height() * 0.13), Align2::RIGHT_CENTER, value, FontId::proportional((size * 0.75).max(11.0)), theme::MUTED);
    }
    if !caption_text.is_empty() && !vertical {
        p.text(pos2(r.center().x, r.bottom() - r.height() * 0.12), Align2::CENTER_CENTER, caption_text, FontId::proportional(12.0), theme::MUTED);
    }
}

fn arc(center: Pos2, rad: f32, from: f32, to: f32) -> Vec<Pos2> {
    let n = ((to - from).abs() / (PI / 40.0)).ceil().max(2.0) as usize;
    (0..=n).map(|i| {
        let a = from + (to - from) * i as f32 / n as f32;
        center + vec2(a.cos(), a.sin()) * rad
    }).collect()
}

#[allow(clippy::too_many_arguments)]
fn knob(p: &Painter, r: Rect, label: &str, color: Color32, v: f32, value: &str, caption_text: &str, st: &CtlState, o: Opts) {
    let cr = radius(r);
    p.rect(r, cr, theme::CARD, kit::line(1.0, if st.held > 0 { color } else { theme::LINE }), StrokeKind::Inside);
    let label_h = if o.mini { 0.0 } else { (r.height() * 0.2).clamp(18.0, 36.0) };
    let area = Rect::from_min_max(r.min + vec2(6.0, 6.0), pos2(r.right() - 6.0, r.bottom() - label_h - 4.0));
    let rad = (area.width().min(area.height()) / 2.0 - 4.0).max(4.0);
    let c = area.center();
    let w = (rad * 0.16).clamp(2.0, 12.0);
    let (a0, a1) = (0.75 * PI, 2.25 * PI);
    p.add(Shape::line(arc(c, rad - w / 2.0, a0, a1), kit::line(w, theme::BG)));
    let av = a0 + (a1 - a0) * v;
    if v > 0.001 {
        p.add(Shape::line(arc(c, rad - w / 2.0, a0, av), kit::line(w, color)));
    }
    let inner = rad - w * 1.6;
    p.circle_filled(c, inner, mix(theme::PANEL, color, if st.held > 0 { 0.18 } else { 0.06 }));
    let tip = c + vec2(av.cos(), av.sin()) * (inner - 2.0);
    let base = c + vec2(av.cos(), av.sin()) * (inner * 0.35);
    p.line_segment([base, tip], kit::line((w * 0.6).max(2.0), if st.held > 0 { Color32::WHITE } else { theme::TEXT }));
    if o.mini {
        return;
    }
    let size = (label_h * 0.6).clamp(11.0, 20.0);
    let g = kit::fit_text(p, label, size, 10.0, r.width() - 10.0, theme::TEXT);
    p.galley(pos2(r.center().x - g.size().x / 2.0, r.bottom() - label_h + (label_h - g.size().y) / 2.0 - 2.0), g, theme::TEXT);
    // The value shows while turning, the message otherwise.
    let small = if st.held > 0 || caption_text.is_empty() { value.to_string() } else { caption_text.to_string() };
    // In the arc's opening at the bottom, clear of the pointer at any angle.
    let g = kit::fit_text(p, &small, (rad * 0.2).clamp(9.0, 15.0), 8.0, rad * 1.3, theme::MUTED);
    p.galley(pos2(c.x - g.size().x / 2.0, c.y + rad - g.size().y * 0.75), g, theme::MUTED);
}

fn xy(p: &Painter, r: Rect, c: &Control, color: Color32, st: &CtlState, o: Opts, names: (String, String)) {
    let cr = radius(r);
    p.rect(r, cr, theme::CARD, kit::line(1.0, if st.held > 0 { color } else { theme::LINE }), StrokeKind::Inside);
    let inner = r.shrink(if o.mini { 2.0 } else { 8.0 });
    for i in 1..4 {
        let t = i as f32 / 4.0;
        let x = egui::lerp(inner.left()..=inner.right(), t);
        let y = egui::lerp(inner.top()..=inner.bottom(), t);
        p.line_segment([pos2(x, inner.top()), pos2(x, inner.bottom())], kit::line(1.0, theme::LINE.gamma_multiply(0.5)));
        p.line_segment([pos2(inner.left(), y), pos2(inner.right(), y)], kit::line(1.0, theme::LINE.gamma_multiply(0.5)));
    }
    let dot = pos2(egui::lerp(inner.left()..=inner.right(), st.v[0]), egui::lerp(inner.bottom()..=inner.top(), st.v[1]));
    let line = kit::line(1.5, color.gamma_multiply(0.6));
    p.line_segment([pos2(dot.x, inner.top()), pos2(dot.x, inner.bottom())], line);
    p.line_segment([pos2(inner.left(), dot.y), pos2(inner.right(), dot.y)], line);
    let dr = if o.mini { 3.0 } else { (r.width().min(r.height()) * 0.06).clamp(10.0, 22.0) };
    if st.held > 0 && !o.mini {
        p.circle_filled(dot, dr * 1.9, color.gamma_multiply(0.18));
    }
    p.circle_filled(dot, dr, color);
    if o.mini {
        return;
    }
    p.text(inner.left_top() + vec2(6.0, 4.0), Align2::LEFT_TOP, &c.label, FontId::proportional(17.0), theme::TEXT);
    if o.show_midi {
        p.text(inner.left_bottom() + vec2(6.0, -4.0), Align2::LEFT_BOTTOM, format!("↔ {}   ↕ {}", names.0, names.1), FontId::proportional(12.0), theme::MUTED);
    }
}

fn text(p: &Painter, r: Rect, label: &str, color: Color32, size: TextSize, filled: bool, o: Opts) {
    let cr = radius(r);
    if filled {
        p.rect(r, cr, color.gamma_multiply(0.16), kit::line(1.0, color.gamma_multiply(0.55)), StrokeKind::Inside);
    }
    let base = match size {
        TextSize::Small => 0.18,
        TextSize::Medium => 0.3,
        TextSize::Large => 0.46,
    };
    let s = if o.mini { (r.height() * base).clamp(4.0, 12.0) } else { (r.height() * base).clamp(11.0, 72.0) };
    let g = kit::fit_text(p, label, s, if o.mini { 4.0 } else { 10.0 }, r.width() - 12.0, if filled { theme::TEXT } else { color });
    let fg = if filled { theme::TEXT } else { color };
    p.galley(r.center() - g.size() / 2.0, g, fg);
}

#[allow(clippy::too_many_arguments)]
fn tilt(p: &Painter, r: Rect, c: &Control, color: Color32, axis: TiltAxis, st: &CtlState, o: Opts, value: &str, target: &crate::model::Continuous) {
    let cr = radius(r);
    let on = st.on;
    p.rect(r, cr, if on { mix(theme::CARD, color, 0.16) } else { theme::CARD }, kit::line(if on { 2.0 } else { 1.0 }, if on { color } else { theme::LINE }), StrokeKind::Inside);
    let bar = Rect::from_min_max(pos2(r.left() + r.width() * 0.1, r.center().y + r.height() * 0.08), pos2(r.right() - r.width() * 0.1, r.center().y + r.height() * 0.08 + (r.height() * 0.1).clamp(3.0, 14.0)));
    p.rect_filled(bar, CornerRadius::same(4), theme::BG);
    let mid = bar.center().x;
    let x = egui::lerp(bar.left()..=bar.right(), st.v[0]);
    p.rect_filled(Rect::from_min_max(pos2(mid.min(x), bar.top()), pos2(mid.max(x), bar.bottom())), CornerRadius::same(4), if on { color } else { theme::MUTED });
    p.line_segment([pos2(mid, bar.top() - 4.0), pos2(mid, bar.bottom() + 4.0)], kit::line(1.0, theme::MUTED));
    if o.mini {
        return;
    }
    let size = (r.height() * 0.15).clamp(12.0, 26.0);
    let title = if c.label.is_empty() { "Tilt" } else { &c.label };
    let g = kit::fit_text(p, title, size, 10.0, r.width() - 70.0, theme::TEXT);
    p.galley(pos2(r.left() + 10.0, r.top() + 8.0), g, theme::TEXT);
    let badge = if on { "ON" } else { "OFF" };
    p.text(pos2(r.right() - 10.0, r.top() + 8.0 + size * 0.5), Align2::RIGHT_CENTER, badge, FontId::proportional((size * 0.8).max(11.0)), if on { color } else { theme::MUTED });
    let angle = st.angle - st.tilt_zero;
    let axis_name = if axis == TiltAxis::Pitch { "pitch" } else { "roll" };
    let detail = if on { format!("{angle:+.0}°  →  {value}") } else { format!("{axis_name} · {}", midi::describe_continuous(target)) };
    p.text(pos2(r.center().x, bar.bottom() + (r.bottom() - bar.bottom()) * 0.45), Align2::CENTER_CENTER, detail, FontId::proportional((size * 0.7).max(11.0)), theme::MUTED);
}

/// A layout page drawn small, for the layout list.
pub fn preview(p: &Painter, area: Rect, controls: &[Control], now: Instant) {
    p.rect_filled(area, CornerRadius::same(8), theme::BG);
    let o = Opts { show_midi: false, now, mini: true };
    for c in controls {
        let r = Rect::from_min_size(pos2(area.left() + c.rect.x * area.width(), area.top() + c.rect.y * area.height()), vec2(c.rect.w * area.width(), c.rect.h * area.height()));
        control(p, r.shrink(0.5), c, &CtlState::default(), o);
    }
}
