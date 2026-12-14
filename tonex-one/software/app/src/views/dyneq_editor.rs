//! 4-Band Dynamic EQ editor panel (Firmware v1.3.61+, #33; DSP contributed by @ikaridubwarrior-prog).
//!
//! Shows starter presets, 4 band selector cards with live per-band gain-reduction meter bars,
//! and per-band Frequency / Q / Static Gain / Dynamic Range / Threshold / Knee / Attack / Release
//! controls. Phone and desktop friendly.

use crate::intent::Intent;
use crate::theme;
use crate::tonex::{TonexIntent, TonexManager};
use eframe::egui::{self, vec2, Color32, RichText, Sense, Stroke};
use openrig_core::widgets::apply_wheel_u8;
use pod_midi::tonex::{TonexDynEqCfg, DYNEQ_BANDS, DYNEQ_STARTER_PRESETS};

const LABEL_W: f32 = 104.0;
const VALUE_W: f32 = 72.0;

const BAND_COLORS: [Color32; DYNEQ_BANDS] = [
    Color32::from_rgb(95, 195, 130),
    Color32::from_rgb(90, 175, 245),
    Color32::from_rgb(240, 165, 75),
    Color32::from_rgb(215, 125, 245),
];

fn fmt_hz(hz: f32) -> String {
    if hz >= 1000.0 {
        format!("{:.1} kHz", hz / 1000.0)
    } else {
        format!("{:.0} Hz", hz)
    }
}

fn fmt_signed_db(db: f32) -> String {
    if db.abs() < 0.05 {
        "0.0 dB".into()
    } else {
        format!("{db:+.1} dB")
    }
}

fn fmt_ms(ms: f32) -> String {
    if ms < 10.0 {
        format!("{ms:.1} ms")
    } else {
        format!("{ms:.0} ms")
    }
}

fn u8_slider_row(ui: &mut egui::Ui, label: &str, val: &mut u8, max: u8, readout: String) -> bool {
    let mut changed = false;
    openrig_core::adaptive::row(ui, |ui| {
        ui.add_sized(
            [LABEL_W, 18.0],
            egui::Label::new(RichText::new(label).size(12.0).color(theme::MUTED)),
        );
        let avail = (ui.available_width() - VALUE_W - 12.0).clamp(110.0, 260.0);
        ui.spacing_mut().slider_width = avail;
        let mut resp = ui.add(egui::Slider::new(val, 0..=max).show_value(false));
        let wheel = apply_wheel_u8(ui, &mut resp, val, 0..=max, 1);
        if resp.changed() || wheel {
            changed = true;
        }
        ui.add_sized(
            [VALUE_W, 18.0],
            egui::Label::new(RichText::new(readout).size(12.0).monospace().color(theme::TEXT)),
        );
    });
    changed
}

pub fn show(ui: &mut egui::Ui, tonex: &TonexManager, blk: usize, out: &mut Vec<Intent>) {
    if !tonex.dyneq_supported() {
        ui.label(
            RichText::new("Dynamic EQ requires ToneX One firmware v1.3.61 or later.")
                .size(11.5)
                .color(theme::WARN),
        );
        return;
    }

    let mut cfg = tonex.dyneq;
    let before = cfg;
    let sel_id = egui::Id::new(("dyneq_sel", blk));
    let mut sel: usize = ui.ctx().data(|d| d.get_temp(sel_id)).unwrap_or(0).min(DYNEQ_BANDS - 1);

    ui.add_space(4.0);
    // Starter preset chips
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Starter:").size(11.5).color(theme::MUTED));
        for &(name, macros, preset_cfg) in DYNEQ_STARTER_PRESETS {
            let active = cfg == preset_cfg;
            let btn = ui.selectable_label(active, RichText::new(name).size(11.5));
            if btn.clicked() {
                cfg = preset_cfg;
                for (pidx, &val) in macros.iter().enumerate() {
                    out.push(Intent::Tonex(TonexIntent::SetFxParam { block: blk, pidx, value: val }));
                }
            }
        }
        if ui
            .small_button("Reset")
            .on_hover_text("Reset all 4 Dynamic EQ bands to built-in defaults")
            .clicked()
        {
            cfg = TonexDynEqCfg::default();
        }
    });

    ui.add_space(6.0);
    // 4-band selector tabs with live GR meter bar
    ui.horizontal_wrapped(|ui| {
        for i in 0..DYNEQ_BANDS {
            let band = cfg.bands[i];
            let on = band.enabled();
            let is_sel = sel == i;
            let accent = BAND_COLORS[i];
            let gr_db = tonex.dyneq_band_db[i];

            let fill = if is_sel {
                Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 34)
            } else {
                theme::BG
            };
            let stroke = if is_sel {
                Stroke::new(1.5_f32, accent)
            } else {
                Stroke::new(1.0_f32, Color32::from_rgb(52, 58, 68))
            };

            let (rect, resp) = ui.allocate_exact_size(vec2(108.0, 44.0), Sense::click());
            if resp.clicked() {
                sel = i;
            }
            let p = ui.painter();
            p.rect(rect, 5.0, fill, stroke, egui::StrokeKind::Inside);

            // Status dot + Band N + Freq
            let dot_pos = rect.left_top() + vec2(10.0, 12.0);
            let dot_col = if on { accent } else { Color32::from_rgb(72, 78, 88) };
            p.circle_filled(dot_pos, 3.5, dot_col);
            let title_col = if on { theme::TEXT } else { theme::MUTED };
            p.text(
                rect.left_top() + vec2(19.0, 12.0),
                egui::Align2::LEFT_CENTER,
                format!("B{} · {}", i + 1, fmt_hz(band.freq_hz())),
                egui::FontId::proportional(11.5),
                title_col,
            );

            // Live GR bar across bottom half of the tab
            let bar = egui::Rect::from_min_max(
                rect.left_bottom() + vec2(7.0, -14.0),
                rect.right_bottom() + vec2(-7.0, -7.0),
            );
            p.rect_filled(bar, 2.0, Color32::from_rgb(24, 28, 34));
            let center_x = bar.center().x;
            let frac = (gr_db / 18.0).clamp(-1.0, 1.0);
            if frac.abs() > 0.01 {
                let fill_rect = if frac < 0.0 {
                    egui::Rect::from_min_max(
                        egui::pos2(center_x + frac * bar.width() * 0.5, bar.top()),
                        egui::pos2(center_x, bar.bottom()),
                    )
                } else {
                    egui::Rect::from_min_max(
                        egui::pos2(center_x, bar.top()),
                        egui::pos2(center_x + frac * bar.width() * 0.5, bar.bottom()),
                    )
                };
                let bar_col = if frac < 0.0 {
                    Color32::from_rgb(240, 155, 65)
                } else {
                    Color32::from_rgb(80, 215, 130)
                };
                p.rect_filled(fill_rect, 2.0, bar_col);
            }
            // Center 0 dB tick
            p.line_segment(
                [egui::pos2(center_x, bar.top()), egui::pos2(center_x, bar.bottom())],
                Stroke::new(1.0_f32, Color32::from_rgb(100, 108, 120)),
            );

            // Compact live dB readout on hover
            resp.on_hover_text(format!(
                "Band {}: {} · Q {:.2} · Range {} · Thr {:.1} dB\nLive gain: {}",
                i + 1,
                fmt_hz(band.freq_hz()),
                band.q_val(),
                fmt_signed_db(band.range_db()),
                band.thr_db(),
                fmt_signed_db(gr_db),
            ));
        }
    });
    ui.ctx().data_mut(|d| d.insert_temp(sel_id, sel));

    ui.add_space(6.0);
    // Selected band detail controls
    let b = &mut cfg.bands[sel];
    let live_db = tonex.dyneq_band_db[sel];
    ui.horizontal_wrapped(|ui| {
        let mut on = b.enabled();
        if ui
            .checkbox(&mut on, RichText::new(format!("Band {} Active", sel + 1)).strong().color(BAND_COLORS[sel]))
            .changed()
        {
            b.set_enabled(on);
        }
        ui.add_space(8.0);
        let live_col = if live_db < -0.2 {
            Color32::from_rgb(240, 155, 65)
        } else if live_db > 0.2 {
            Color32::from_rgb(80, 215, 130)
        } else {
            theme::MUTED
        };
        ui.label(RichText::new(format!("Live: {}", fmt_signed_db(live_db))).size(11.5).monospace().color(live_col));
    });

    ui.add_space(2.0);
    let snap = *b;
    u8_slider_row(ui, "Frequency", &mut b.freq_cc, 127, fmt_hz(snap.freq_hz()));
    u8_slider_row(ui, "Q (Width)", &mut b.q_cc, 127, format!("{:.2}", snap.q_val()));
    u8_slider_row(ui, "Dynamic Range", &mut b.range_cc, 127, fmt_signed_db(snap.range_db()));
    u8_slider_row(ui, "Threshold", &mut b.thr_cc, 127, format!("{:.1} dB", snap.thr_db()));
    u8_slider_row(ui, "Static Gain", &mut b.gain_cc, 127, fmt_signed_db(snap.gain_db()));
    let mut knee = snap.knee_raw();
    let knee_txt = format!("{:.1} dB", 1.0 + 0.5 * knee as f32);
    if u8_slider_row(ui, "Knee", &mut knee, 63, knee_txt) {
        b.set_knee_raw(knee);
    }
    u8_slider_row(ui, "Attack", &mut b.att_cc, 127, fmt_ms(snap.att_ms()));
    u8_slider_row(ui, "Release", &mut b.rel_cc, 127, fmt_ms(snap.rel_ms()));

    if cfg != before {
        out.push(Intent::Tonex(TonexIntent::SetDynEq(cfg)));
    }
}
