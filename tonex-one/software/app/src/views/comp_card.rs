//! The Compressor block's card: model picker, its four knobs and live meters (Firmware v1.3.8+):
//! a two-way Gain meter (turned down / lifted, against bypass) and In / Out levels
//! (`openrig_core::meters`, core 1.14.0).
//! Model names, knobs and readouts come from `pod_midi::tonex_comp`.

use super::tonex::{fx_slider, model_picker};
use super::unsaved;
use crate::intent::Intent;
use crate::theme;
use crate::tonex::TonexIntent;
use eframe::egui::{self, RichText};
use openrig_core::{adaptive, meters, rig};
use pod_midi::tonex::TonexFxToneCfg;
use pod_midi::tonex_comp::{comp_model, comp_readout, CompMeter, COMP_MODELS};

/// Full scale of the Gain meter each way, dB.
const GAIN_SCALE_DB: f32 = 24.0;

pub fn show(
    ui: &mut egui::Ui,
    blk: usize,
    eff_blk: usize,
    sub: u8,
    p: [u8; 4],
    meter: CompMeter,
    enabled: bool,
    fx_tone: TonexFxToneCfg,
    hiss_guard_supported: bool,
    out: &mut Vec<Intent>,
) {
    let names: Vec<&str> = COMP_MODELS.iter().map(|m| m.name).collect();
    model_picker(ui, blk, eff_blk, "Circuit:", sub, &names, out);
    let model = comp_model(sub);
    ui.label(RichText::new(model.blurb).size(11.0).italics().color(theme::MUTED));
    ui.add_space(2.0);
    for (pidx, &label) in model.knobs.iter().enumerate() {
        fx_slider(ui, blk, pidx, label, p[pidx], |v| comp_readout(sub, pidx, v), out);
    }
    ui.add_space(2.0);
    adaptive::row(ui, |ui| {
        if ui.available_width() >= 430.0 {
            ui.add_space(132.0);
        }
        let mut hg = fx_tone.comp_hiss_guard();
        let saved_hg = unsaved::saved_fx_tone(ui.ctx())
            .map(|t| t.comp_hiss_guard())
            .filter(|&s| s != hg);
        let hg_text = match saved_hg {
            Some(_) => RichText::new("Hiss Guard").color(rig::unsaved::UNSAVED),
            None => RichText::new("Hiss Guard"),
        };
        let hg_hover = "Withdraws makeup boost below -60 dBFS so background hiss does not rise between notes. Turn off to preserve full low-level sustain.";
        let hg_resp = ui.add_enabled(hiss_guard_supported, egui::Checkbox::new(&mut hg, hg_text));
        let hg_resp = if !hiss_guard_supported {
            openrig_core::widgets::disabled_hint(
                ui,
                hg_resp,
                "Firmware older than v1.3.77 keeps Hiss Guard always on.",
                None,
            )
        } else {
            hg_resp.on_hover_text(match saved_hg {
                Some(s) => format!("{hg_hover}\n\nSaved: {}", if s { "on" } else { "off" }),
                None => hg_hover.to_string(),
            })
        };
        if hg_resp.changed() {
            let mut next_tone = fx_tone;
            next_tone.set_comp_hiss_guard(hg);
            out.push(Intent::Tonex(TonexIntent::SetFxTone(next_tone)));
        }
        if !hiss_guard_supported {
            ui.label(
                RichText::new("Firmware older than v1.3.77 keeps Hiss Guard always on.")
                    .size(11.0)
                    .color(theme::MUTED),
            );
        }
    });
    ui.add_space(4.0);
    let m = if enabled { meter } else { CompMeter::default() };
    meters::gain_meter(ui, "Gain", enabled.then_some(m.gain_db), GAIN_SCALE_DB);
    let lvl = |d: Option<f32>| if enabled { d } else { None };
    meters::level_row_range(
        ui,
        "In",
        lvl(m.in_db),
        -96.0,
        "Level going into the compressor (peak, -96..0 dBFS on FW v1.4.29+).",
    );
    meters::level_row_range(
        ui,
        "Out",
        lvl(m.out_db),
        -96.0,
        "Level coming out of the compressor (peak, -96..0 dBFS on FW v1.4.29+): even picking shows as a steady Out.",
    );
    if enabled && (m.gain_db != 0.0 || m.in_db.is_some() || m.out_db.is_some()) {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(40));
    }
}
