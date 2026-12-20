//! Finger-sized widgets on the OpenRig theme: big buttons, segmented choices, steppers with
//! press-and-hold repeat, switches, the colour palette, section headings, the status bar.

use crate::model::Rgb;
use eframe::egui::{self, pos2, vec2, Align2, Color32, CornerRadius, FontId, Rect, Response, Sense, Stroke, StrokeKind, Ui};
use openrig_core::theme;
use std::time::{Duration, Instant};

/// The height of every touch target.
pub const TOUCH: f32 = 46.0;
pub const RADIUS: u8 = 10;

pub fn rgb(c: Rgb) -> Color32 {
    Color32::from_rgb(c.0, c.1, c.2)
}

/// `a` mixed toward `b` by `t` (0 = a).
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let m = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color32::from_rgba_unmultiplied(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()), m(a.a(), b.a()))
}

/// Dark or light text, whichever reads on `bg`.
pub fn text_on(bg: Color32) -> Color32 {
    let l = 0.2126 * f32::from(bg.r()) + 0.7152 * f32::from(bg.g()) + 0.0722 * f32::from(bg.b());
    if l > 150.0 {
        theme::BG
    } else {
        theme::TEXT
    }
}

/// Applies the theme with touch sizes.
pub fn style(ctx: &egui::Context) {
    theme::apply(ctx);
    ctx.style_mut(|s| {
        s.spacing.interact_size = vec2(TOUCH, TOUCH);
        s.spacing.button_padding = vec2(16.0, 10.0);
        s.spacing.item_spacing = vec2(10.0, 10.0);
        s.spacing.scroll.bar_width = 6.0;
        s.spacing.scroll.floating = true;
        s.text_styles.insert(egui::TextStyle::Button, FontId::proportional(17.0));
        s.text_styles.insert(egui::TextStyle::Body, FontId::proportional(16.0));
        s.text_styles.insert(egui::TextStyle::Small, FontId::proportional(13.0));
        s.text_styles.insert(egui::TextStyle::Heading, FontId::proportional(22.0));
        s.interaction.tooltip_delay = 0.6;
        // Touch: no hover-only affordances.
        s.visuals.widgets.inactive.corner_radius = CornerRadius::same(RADIUS);
        s.visuals.widgets.hovered.corner_radius = CornerRadius::same(RADIUS);
        s.visuals.widgets.active.corner_radius = CornerRadius::same(RADIUS);
    });
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Normal,
    Primary,
    Danger,
    Quiet,
}

/// A stroke `w` points wide (an `f32`, so float literals need no suffix).
pub fn line(w: f32, color: Color32) -> Stroke {
    Stroke::new(w, color)
}

/// A big button; `wide` fills the available width.
pub fn button(ui: &mut Ui, text: &str, tone: Tone, wide: bool) -> Response {
    let font = FontId::proportional(17.0);
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, theme::TEXT);
    let w = if wide { ui.available_width() } else { (galley.size().x + 32.0).max(TOUCH) };
    let (rect, resp) = ui.allocate_exact_size(vec2(w, TOUCH), Sense::click());
    let pressed = resp.is_pointer_button_down_on();
    let (fill, stroke, fg) = match tone {
        Tone::Primary => (theme::CYAN, theme::CYAN, theme::BG),
        Tone::Danger => (mix(theme::ERR, theme::PANEL, 0.75), theme::ERR, theme::ERR),
        Tone::Quiet => (Color32::TRANSPARENT, Color32::TRANSPARENT, theme::TEXT),
        Tone::Normal => (theme::CARD, theme::LINE, theme::TEXT),
    };
    let fill = if pressed { mix(fill, Color32::WHITE, 0.18) } else { fill };
    let fill = if pressed && tone == Tone::Quiet { theme::CARD } else { fill };
    ui.painter().rect(rect, CornerRadius::same(RADIUS), fill, line(1.0, stroke), StrokeKind::Inside);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, fg);
    resp
}

/// A row of mutually exclusive choices filling the width. Returns true when it changed.
pub fn segmented<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, options: &[(T, &str)]) -> bool {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, TOUCH - 4.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(RADIUS), theme::BG);
    let n = options.len().max(1) as f32;
    let cell = rect.width() / n;
    let mut changed = false;
    for (i, (v, label)) in options.iter().enumerate() {
        let r = Rect::from_min_size(pos2(rect.left() + cell * i as f32, rect.top()), vec2(cell, rect.height())).shrink(3.0);
        let resp = ui.interact(r, ui.id().with(("seg", i, label)), Sense::click());
        let on = *value == *v;
        if on {
            ui.painter().rect(r, CornerRadius::same(RADIUS - 2), theme::CARD_HOVER, line(1.0, theme::CYAN), StrokeKind::Inside);
        }
        let font = FontId::proportional(if label.chars().count() > 12 { 13.5 } else { 15.5 });
        ui.painter().text(r.center(), Align2::CENTER_CENTER, *label, font, if on { theme::CYAN } else { theme::TEXT });
        if resp.clicked() && !on {
            *value = *v;
            changed = true;
        }
    }
    changed
}

/// A label on the left, content on the right, one touch row high.
pub fn row(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.set_min_height(TOUCH);
        let lw = (ui.available_width() * 0.36).clamp(90.0, 150.0);
        let (r, _) = ui.allocate_exact_size(vec2(lw, TOUCH), Sense::hover());
        ui.painter().text(pos2(r.left(), r.center().y), Align2::LEFT_CENTER, label, FontId::proportional(15.0), theme::MUTED);
        add(ui);
    });
}

/// `[−] value [+]`: tap to step, hold to repeat (faster after a second), drag the value
/// sideways for big moves. `show` formats the value. True when it changed.
pub fn stepper(ui: &mut Ui, id: impl std::hash::Hash, value: &mut i32, min: i32, max: i32, show: impl Fn(i32) -> String) -> bool {
    let before = *value;
    let id = ui.id().with(id);
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, TOUCH), Sense::hover());
    let minus = Rect::from_min_size(rect.min, vec2(TOUCH, TOUCH));
    let plus = Rect::from_min_size(pos2(rect.right() - TOUCH, rect.top()), vec2(TOUCH, TOUCH));
    let mid = Rect::from_min_max(pos2(minus.right() + 4.0, rect.top()), pos2(plus.left() - 4.0, rect.bottom()));
    let now = Instant::now();
    for (r, dir, glyph) in [(minus, -1, "−"), (plus, 1, "+")] {
        let resp = ui.interact(r, id.with(dir), Sense::click_and_drag());
        let down = resp.is_pointer_button_down_on();
        let enabled = if dir < 0 { *value > min } else { *value < max };
        let fill = if down && enabled { theme::CARD_HOVER } else { theme::CARD };
        ui.painter().rect(r, CornerRadius::same(RADIUS), fill, line(1.0, theme::LINE), StrokeKind::Inside);
        ui.painter().text(r.center(), Align2::CENTER_CENTER, glyph, FontId::proportional(24.0), if enabled { theme::TEXT } else { theme::LINE });
        let key = id.with(("rep", dir));
        if down && ui.data(|d| d.get_temp::<u64>(key)).is_none() {
            ui.data_mut(|d| {
                d.insert_temp(key, 1u64);
                d.insert_temp(key.with("t"), now);
            });
            *value = (*value + dir).clamp(min, max);
        } else if down {
            let since: Instant = ui.data(|d| d.get_temp(key.with("t"))).unwrap_or(now);
            let held = now.duration_since(since);
            if held > Duration::from_millis(420) {
                let last: Instant = ui.data(|d| d.get_temp(key.with("l"))).unwrap_or(since);
                let every = if held > Duration::from_millis(1600) { 25 } else { 70 };
                if now.duration_since(last) >= Duration::from_millis(every) {
                    let step = if held > Duration::from_millis(2600) && (max - min) > 200 { 10 } else { 1 };
                    *value = (*value + dir * step).clamp(min, max);
                    ui.data_mut(|d| d.insert_temp(key.with("l"), now));
                }
            }
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
        if !down {
            ui.data_mut(|d| {
                d.remove::<u64>(key);
                d.remove::<Instant>(key.with("l"));
            });
        }
    }
    // The value: drag sideways to change it quickly.
    let resp = ui.interact(mid, id.with("mid"), Sense::drag());
    let span = (max - min).max(1) as f32;
    if resp.drag_started() {
        ui.data_mut(|d| d.insert_temp(id.with("start"), (*value, 0.0f32)));
    }
    if resp.dragged() {
        let (start, acc): (i32, f32) = ui.data(|d| d.get_temp(id.with("start"))).unwrap_or((*value, 0.0));
        let acc = acc + resp.drag_delta().x;
        let per_pt = (span / 260.0).max(1.0 / 12.0);
        *value = (start + (acc * per_pt).round() as i32).clamp(min, max);
        ui.data_mut(|d| d.insert_temp(id.with("start"), (start, acc)));
    }
    let fill = if resp.dragged() { theme::CARD_HOVER } else { theme::BG };
    ui.painter().rect_filled(mid, CornerRadius::same(RADIUS), fill);
    ui.painter().text(mid.center(), Align2::CENTER_CENTER, show(*value), FontId::proportional(17.0), theme::TEXT);
    *value != before
}

/// [`stepper`] for a `u8`.
pub fn stepper_u8(ui: &mut Ui, id: impl std::hash::Hash, value: &mut u8, min: u8, max: u8, show: impl Fn(u8) -> String) -> bool {
    let mut v = i32::from(*value);
    let changed = stepper(ui, id, &mut v, i32::from(min), i32::from(max), |x| show(x as u8));
    *value = v.clamp(0, 255) as u8;
    changed
}

/// An on / off switch with its label, a whole touch row. True when flipped.
pub fn switch(ui: &mut Ui, on: &mut bool, label: &str, hint: &str) -> bool {
    let w = ui.available_width();
    let knob_w = 52.0;
    // The hint wraps beside the switch; the row grows to hold it.
    let text_w = (w - knob_w - 16.0).max(40.0);
    let hint = (!hint.is_empty()).then(|| ui.painter().layout(hint.to_string(), FontId::proportional(13.0), theme::MUTED, text_w));
    let h = hint.as_ref().map_or(TOUCH, |g| (24.0 + 4.0 + g.size().y + 8.0).max(TOUCH + 16.0));
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
    let track = Rect::from_center_size(pos2(rect.right() - knob_w / 2.0 - 2.0, rect.center().y), vec2(knob_w, 30.0));
    let text_x = rect.left();
    match hint {
        None => {
            ui.painter().text(pos2(text_x, rect.center().y), Align2::LEFT_CENTER, label, FontId::proportional(16.0), theme::TEXT);
        }
        Some(g) => {
            let top = rect.top() + 4.0;
            ui.painter().text(pos2(text_x, top), Align2::LEFT_TOP, label, FontId::proportional(16.0), theme::TEXT);
            ui.painter().galley(pos2(text_x, top + 24.0), g, theme::MUTED);
        }
    }
    if resp.clicked() {
        *on = !*on;
    }
    let t = ui.ctx().animate_bool(resp.id, *on);
    ui.painter().rect_filled(track, CornerRadius::same(15), mix(theme::LINE, theme::CYAN, t));
    let cx = egui::lerp(track.left() + 15.0..=track.right() - 15.0, t);
    ui.painter().circle_filled(pos2(cx, track.center().y), 11.0, if *on { theme::BG } else { theme::TEXT });
    resp.clicked()
}

/// The colour swatches (two rows of six), plus egui's picker for anything else.
pub fn palette(ui: &mut Ui, color: &mut Rgb) -> bool {
    let mut changed = false;
    let w = ui.available_width();
    let per_row = 6;
    let gap = 8.0;
    let size = ((w - gap * (per_row as f32 - 1.0)) / per_row as f32).min(TOUCH + 6.0);
    for row in crate::model::palette::ALL.chunks(per_row) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (c, name) in row {
                let (r, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
                let on = *color == *c;
                ui.painter().rect_filled(r.shrink(if on { 0.0 } else { 3.0 }), CornerRadius::same(RADIUS), rgb(*c));
                if on {
                    ui.painter().rect_stroke(r.shrink(3.0), CornerRadius::same(RADIUS - 2), line(3.0, theme::BG), StrokeKind::Inside);
                }
                if resp.on_hover_text(*name).clicked() {
                    *color = *c;
                    changed = true;
                }
            }
        });
    }
    ui.horizontal(|ui| {
        let mut c = rgb(*color);
        ui.label(egui::RichText::new("Any colour").color(theme::MUTED));
        if ui.color_edit_button_srgba(&mut c).changed() {
            *color = Rgb(c.r(), c.g(), c.b());
            changed = true;
        }
    });
    changed
}

/// A section heading inside a panel.
pub fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(6.0);
    ui.label(egui::RichText::new(text.to_uppercase()).size(12.5).color(theme::MUTED).strong());
}

/// A card: a rounded panel around its content.
pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::new()
        .fill(theme::CARD)
        .stroke(line(1.0, theme::LINE))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(egui::Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// A round progress ring (0..1) around `center`.
pub fn ring(painter: &egui::Painter, center: egui::Pos2, radius: f32, t: f32, color: Color32, width: f32) {
    let n = 48;
    let end = (t.clamp(0.0, 1.0) * n as f32).round() as usize;
    if end < 1 {
        return;
    }
    let pts: Vec<egui::Pos2> = (0..=end)
        .map(|i| {
            let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * i as f32 / n as f32;
            center + vec2(a.cos(), a.sin()) * radius
        })
        .collect();
    painter.add(egui::Shape::line(pts, line(width, color)));
}

/// Text that fits `max_w` at most `size` points (shrinking down to `min`), as a galley.
pub fn fit_text(painter: &egui::Painter, text: &str, size: f32, min: f32, max_w: f32, color: Color32) -> std::sync::Arc<egui::Galley> {
    let mut s = size;
    loop {
        let g = painter.layout_no_wrap(text.to_string(), FontId::proportional(s), color);
        if g.size().x <= max_w || s <= min {
            return g;
        }
        s = (s * 0.88).max(min);
    }
}
