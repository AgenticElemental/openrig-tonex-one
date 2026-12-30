//! Live meter rows for dynamics blocks (core 1.14.0): a two-way Gain meter (what the block does to
//! the level against bypass) and In / Out level bars. Each row is a label column, a bar and a
//! readout, so it lines up with the inspector's slider rows. The app passes the values; nothing
//! here knows about a device.

use crate::theme;
use eframe::egui::{self, pos2, vec2, Color32, CornerRadius, RichText, Sense, Stroke};

/// Width of the label column (matches the inspector's setting labels).
pub const LABEL_W: f32 = 128.0;
/// Room for the readout right of a bar.
const VALUE_W: f32 = 72.0;

fn row_label(ui: &mut egui::Ui, text: &str) {
    let (lab, _) = ui.allocate_exact_size(vec2(LABEL_W, 16.0), Sense::hover());
    ui.painter().text(
        pos2(lab.left(), lab.center().y),
        egui::Align2::LEFT_CENTER,
        text,
        egui::FontId::proportional(12.0),
        theme::MUTED,
    );
}

fn bar_rect(ui: &mut egui::Ui, h: f32) -> (egui::Rect, egui::Response) {
    let w = (ui.available_width() - VALUE_W).max(80.0);
    ui.allocate_exact_size(vec2(w, h), Sense::hover())
}

fn track(p: &egui::Painter, rect: egui::Rect) {
    p.rect_filled(rect, CornerRadius::same(3), Color32::from_rgb(28, 30, 36));
}

fn frame(p: &egui::Painter, rect: egui::Rect) {
    p.rect_stroke(
        rect,
        CornerRadius::same(3),
        Stroke::new(1.0_f32, Color32::from_rgb(55, 58, 66)),
        egui::StrokeKind::Inside,
    );
}

/// Two-way Gain row: what a dynamics block does to the level right now, against bypass. 0 dB in
/// the middle; orange to the left when it turns the signal down, green to the right when it lifts
/// it (a compressor's sustain on a fading note). Marks every 6 dB up to `scale_db` each way.
/// `gain_db` is `None` when the block is off.
pub fn gain_meter(
    ui: &mut egui::Ui,
    label: &str,
    gain_db: Option<f32>,
    scale_db: f32,
) -> egui::Response {
    ui.horizontal(|ui| {
        row_label(ui, label);
        let (rect, resp) = bar_rect(ui, 12.0);
        let p = ui.painter();
        track(p, rect);
        let cx = rect.center().x;
        let half = rect.width() * 0.5;
        if let Some(g) = gain_db {
            let frac = (g / scale_db).clamp(-1.0, 1.0);
            if frac.abs() > 0.004 {
                let x = cx + half * frac;
                let fill = egui::Rect::from_min_max(pos2(cx.min(x), rect.top() + 1.0), pos2(cx.max(x), rect.bottom() - 1.0));
                p.rect_filled(fill, CornerRadius::same(2), if g < 0.0 { theme::WARN } else { theme::OK });
            }
        }
        let mut mark = 6.0_f32;
        while mark < scale_db - 0.1 {
            for sgn in [-1.0_f32, 1.0] {
                let x = cx + sgn * half * mark / scale_db;
                p.line_segment([pos2(x, rect.top() + 3.0), pos2(x, rect.bottom() - 3.0)], Stroke::new(1.0_f32, Color32::from_rgb(70, 74, 84)));
            }
            mark += 6.0;
        }
        p.line_segment([pos2(cx, rect.top()), pos2(cx, rect.bottom())], Stroke::new(1.5_f32, Color32::from_rgb(120, 124, 136)));
        frame(p, rect);
        let (txt, col) = match gain_db {
            None => ("off".to_string(), theme::MUTED),
            Some(g) if g.abs() < 0.25 => ("0 dB".to_string(), theme::MUTED),
            Some(g) => (format!("{g:+.1} dB"), if g < 0.0 { theme::WARN } else { theme::OK }),
        };
        ui.label(RichText::new(txt).monospace().size(11.5).color(col));
        resp.on_hover_text(format!(
            "What it does to your level right now, compared with bypass.\n\
             Orange (left): turning the signal down, e.g. a hard pick. Green (right): lifting it, e.g. a fading note (sustain).\n\
             Marks every 6 dB, up to {scale_db:.0} dB each way."
        ))
    })
    .inner
}

/// Level row: peak level `db` in dBFS on a -60..0 dB bar (`None` = silent or off), green / orange
/// above -12 / red above -3.
pub fn level_row(ui: &mut egui::Ui, label: &str, db: Option<f32>, hint: &str) -> egui::Response {
    level_row_range(ui, label, db, -60.0, hint)
}

/// Level row with a custom floor in dBFS (`floor_db..0 dB`, e.g. `-96.0`), green / orange above
/// -12 / red above -3 (`None` or non-finite = silent or off).
pub fn level_row_range(
    ui: &mut egui::Ui,
    label: &str,
    db: Option<f32>,
    floor_db: f32,
    hint: &str,
) -> egui::Response {
    let db = db.filter(|d| d.is_finite());
    let floor_db = if floor_db.is_finite() { floor_db.min(-1.0) } else { -60.0 };
    let span = -floor_db;
    ui.horizontal(|ui| {
        row_label(ui, label);
        let (rect, resp) = bar_rect(ui, 6.0);
        let p = ui.painter();
        track(p, rect);
        if let Some(d) = db {
            let frac = ((d - floor_db) / span).clamp(0.0, 1.0);
            if frac > 0.004 {
                let mut fill = rect;
                fill.max.x = rect.min.x + rect.width() * frac;
                let col = if d > -3.0 {
                    theme::ERR
                } else if d > -12.0 {
                    theme::WARN
                } else {
                    theme::OK
                };
                p.rect_filled(fill, CornerRadius::same(2), col);
            }
        }
        frame(p, rect);
        let txt = db.map_or("-".to_string(), |d| format!("{d:.0} dB"));
        ui.label(
            RichText::new(txt)
                .monospace()
                .size(11.5)
                .color(theme::MUTED),
        );
        resp.on_hover_text(hint)
    })
    .inner
}

/// Live Noise Gate / Expander meter rows: attenuation (`-32..0 dB`, filled from right to left)
/// and key input level (`-96..0 dB`) with a vertical threshold marker at `thresh_db`.
pub fn gate_meter(
    ui: &mut egui::Ui,
    gain_db: Option<f32>,
    in_db: Option<f32>,
    thresh_db: f32,
) {
    let gain_db = gain_db.filter(|g| g.is_finite());
    let in_db = in_db.filter(|d| d.is_finite());
    let avail = ui.available_width();
    let label_w = if avail < 310.0 { 64.0 } else { LABEL_W };
    let stacked = avail - label_w - VALUE_W < 48.0;
    let draw_label = |ui: &mut egui::Ui, text: &str, w: f32| {
        let (lab, _) = ui.allocate_exact_size(vec2(w, 16.0), Sense::hover());
        ui.painter().text(
            pos2(lab.left(), lab.center().y),
            egui::Align2::LEFT_CENTER,
            text,
            egui::FontId::proportional(12.0),
            theme::MUTED,
        );
    };
    let gate_bar_rect = |ui: &mut egui::Ui, h: f32| -> (egui::Rect, egui::Response) {
        let w = (ui.available_width() - VALUE_W).max(0.0);
        ui.allocate_exact_size(vec2(w, h), Sense::hover())
    };
    let draw_gate_row = |ui: &mut egui::Ui| {
        let (rect, resp) = gate_bar_rect(ui, 12.0);
        let p = ui.painter();
        if rect.width() > 2.0 {
            track(p, rect);
            if let Some(g) = gain_db {
                let frac = ((-g) / 32.0).clamp(0.0, 1.0);
                if frac > 0.004 {
                    let mut fill = rect;
                    fill.min.x = rect.max.x - rect.width() * frac;
                    fill = fill.shrink2(vec2(0.0, 1.0));
                    p.rect_filled(fill, CornerRadius::same(2), theme::WARN);
                }
            }
            frame(p, rect);
        }
        let (txt, col) = match gain_db {
            None => ("off".to_string(), theme::MUTED),
            Some(g) if g > -0.5 => ("OPEN".to_string(), theme::OK),
            Some(g) if g <= -31.5 => ("CLOSED".to_string(), theme::MUTED),
            Some(g) => (format!("{g:.1} dB"), theme::WARN),
        };
        ui.label(RichText::new(txt).monospace().size(11.5).color(col));
        resp.on_hover_text(
            "Gate / expander gain reduction (-32..0 dB). Orange bar grows left from 0 dB while attenuating.",
        );
    };
    let draw_key_row = |ui: &mut egui::Ui| {
        let (rect, resp) = gate_bar_rect(ui, 6.0);
        let p = ui.painter();
        if rect.width() > 2.0 {
            track(p, rect);
            if let Some(d) = in_db {
                let frac = ((d + 96.0) / 96.0).clamp(0.0, 1.0);
                if frac > 0.004 {
                    let mut fill = rect;
                    fill.max.x = rect.min.x + rect.width() * frac;
                    let col = if d > -6.0 {
                        theme::ERR
                    } else if d > -18.0 {
                        theme::WARN
                    } else {
                        theme::OK
                    };
                    p.rect_filled(fill, CornerRadius::same(2), col);
                }
            }
            if thresh_db.is_finite() {
                let thr_frac = ((thresh_db + 96.0) / 96.0).clamp(0.0, 1.0);
                let tx = rect.min.x + rect.width() * thr_frac;
                p.line_segment(
                    [pos2(tx, rect.top() - 2.0), pos2(tx, rect.bottom() + 2.0)],
                    Stroke::new(1.5_f32, theme::CYAN),
                );
            }
            frame(p, rect);
        }
        let txt = match in_db {
            None => "-".to_string(),
            Some(d) if d < -95.5 => "-".to_string(),
            Some(d) => format!("{d:.0} dB"),
        };
        ui.label(
            RichText::new(txt)
                .monospace()
                .size(11.5)
                .color(theme::MUTED),
        );
        resp.on_hover_text(
            "Key input detector level (-96..0 dB). The cyan vertical line marks the current Threshold.",
        );
    };

    if stacked {
        draw_label(ui, "Gate", avail.max(0.0));
        ui.horizontal(draw_gate_row);
        draw_label(ui, "Key In", avail.max(0.0));
        ui.horizontal(draw_key_row);
    } else {
        ui.horizontal(|ui| {
            draw_label(ui, "Gate", label_w);
            draw_gate_row(ui);
        });
        ui.horizontal(|ui| {
            draw_label(ui, "Key In", label_w);
            draw_key_row(ui);
        });
    }
}

/// Live envelope / trigger meter rows: trigger output (`0..100%`) and key input level
/// (`-60..0 dB`) with a vertical threshold marker at `thresh_db`.
pub fn env_trig_meter(
    ui: &mut egui::Ui,
    out_frac: Option<f32>,
    key_db: Option<f32>,
    thresh_db: f32,
) {
    let out_frac = out_frac.filter(|f| f.is_finite()).map(|f| f.clamp(0.0, 1.0));
    let key_db = key_db.filter(|d| d.is_finite());
    let avail = ui.available_width();
    let label_w = if avail < 310.0 { 64.0 } else { LABEL_W };
    let stacked = avail - label_w - VALUE_W < 48.0;
    let draw_label = |ui: &mut egui::Ui, text: &str, w: f32| {
        let (lab, _) = ui.allocate_exact_size(vec2(w, 16.0), Sense::hover());
        ui.painter().text(
            pos2(lab.left(), lab.center().y),
            egui::Align2::LEFT_CENTER,
            text,
            egui::FontId::proportional(12.0),
            theme::MUTED,
        );
    };
    let trig_bar_rect = |ui: &mut egui::Ui, h: f32| -> (egui::Rect, egui::Response) {
        let w = (ui.available_width() - VALUE_W).max(0.0);
        ui.allocate_exact_size(vec2(w, h), Sense::hover())
    };
    let draw_trig_row = |ui: &mut egui::Ui| {
        let (rect, resp) = trig_bar_rect(ui, 12.0);
        let p = ui.painter();
        if rect.width() > 2.0 {
            track(p, rect);
            if let Some(f) = out_frac {
                if f > 0.004 {
                    let mut fill = rect;
                    fill.max.x = rect.min.x + rect.width() * f;
                    fill = fill.shrink2(vec2(0.0, 1.0));
                    let col = if f >= 0.995 { theme::OK } else { theme::CYAN };
                    p.rect_filled(fill, CornerRadius::same(2), col);
                }
            }
            frame(p, rect);
        }
        let (txt, col) = match out_frac {
            None => ("OFF".to_string(), theme::MUTED),
            Some(f) if f >= 0.995 => ("ACTIVE 100%".to_string(), theme::OK),
            Some(f) => (format!("{}%", (f * 100.0).round() as u32), theme::CYAN),
        };
        ui.label(RichText::new(txt).monospace().size(11.5).color(col));
        resp.on_hover_text("Envelope trigger output level (0..100%).");
    };
    let draw_key_row = |ui: &mut egui::Ui| {
        let (rect, resp) = trig_bar_rect(ui, 6.0);
        let p = ui.painter();
        if rect.width() > 2.0 {
            track(p, rect);
            if let Some(d) = key_db {
                let frac = ((d + 60.0) / 60.0).clamp(0.0, 1.0);
                if frac > 0.004 {
                    let mut fill = rect;
                    fill.max.x = rect.min.x + rect.width() * frac;
                    let col = if d > -6.0 {
                        theme::ERR
                    } else if d > -18.0 {
                        theme::WARN
                    } else {
                        theme::OK
                    };
                    p.rect_filled(fill, CornerRadius::same(2), col);
                }
            }
            if thresh_db.is_finite() {
                let thr_frac = ((thresh_db + 60.0) / 60.0).clamp(0.0, 1.0);
                let tx = rect.min.x + rect.width() * thr_frac;
                p.line_segment(
                    [pos2(tx, rect.top() - 2.0), pos2(tx, rect.bottom() + 2.0)],
                    Stroke::new(1.5_f32, theme::CYAN),
                );
            }
            frame(p, rect);
        }
        let txt = match key_db {
            None => "-".to_string(),
            Some(d) if d < -59.5 => "-".to_string(),
            Some(d) => format!("{d:.0} dB"),
        };
        ui.label(
            RichText::new(txt)
                .monospace()
                .size(11.5)
                .color(theme::MUTED),
        );
        resp.on_hover_text(
            "Key input level (-60..0 dB). The cyan vertical line marks the current Threshold.",
        );
    };

    if stacked {
        draw_label(ui, "Trigger", avail.max(0.0));
        ui.horizontal(draw_trig_row);
        draw_label(ui, "Key In", avail.max(0.0));
        ui.horizontal(draw_key_row);
    } else {
        ui.horizontal(|ui| {
            draw_label(ui, "Trigger", label_w);
            draw_trig_row(ui);
        });
        ui.horizontal(|ui| {
            draw_label(ui, "Key In", label_w);
            draw_key_row(ui);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gate_meter_handles_non_finite_and_narrow_width() {
        let ctx = egui::Context::default();
        let cases = [
            (Some(f32::NAN), Some(f32::NAN), f32::NAN),
            (Some(f32::INFINITY), Some(f32::NEG_INFINITY), f32::INFINITY),
            (Some(f32::NEG_INFINITY), Some(f32::INFINITY), f32::NEG_INFINITY),
            (Some(-6.5), Some(-42.0), -50.0),
            (None, None, -65.0),
        ];
        for (g, i, t) in cases {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(120.0, 200.0))),
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.set_max_width(120.0);
                    gate_meter(ui, g, i, t);
                });
            });
        }
    }

    #[test]
    fn env_trig_meter_handles_non_finite_and_narrow_width() {
        let ctx = egui::Context::default();
        let cases = [
            (Some(f32::NAN), Some(f32::NAN), f32::NAN),
            (Some(f32::INFINITY), Some(f32::NEG_INFINITY), f32::INFINITY),
            (Some(f32::NEG_INFINITY), Some(f32::INFINITY), f32::NEG_INFINITY),
            (Some(1.0), Some(-12.0), -24.0),
            (Some(0.45), Some(-30.0), -28.0),
            (None, None, -36.0),
        ];
        for (o, k, t) in cases {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(120.0, 200.0))),
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.set_max_width(120.0);
                    env_trig_meter(ui, o, k, t);
                });
            });
        }
    }
}
