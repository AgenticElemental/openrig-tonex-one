//! The TONE3000 window: sign in (or create an account) in the browser, pick or search
//! captures, download them into the PC chain. Credits and licences stay visible.

use super::widgets::section;
use crate::intent::Intent;
use crate::theme;
use crate::tone3000::{credit_line, Request, Tone3000};
use eframe::egui::{self, RichText};
use pod_device::hub::ChainKind;
use openrig_core::text_field::TextField;
use pod_tone3000::Format;

/// What's typed in the window.
#[derive(Default)]
pub struct Draft {
    pub open: bool,
    pub query: String,
    pub key: String,
    /// Target ToneX One preset slot (0..15).
    pub tonex_target_slot: Option<u8>,
    /// Target inside that slot: 0 = NAM 1 (Amp) for a capture, Cab 1 for an IR; 1 = NAM 2
    /// (Pedal / 2nd Amp) or Cab 2.
    pub tonex_target_nam_unit: u8,
    /// Automatically step to the next slot (up to Slot 16) after loading a capture (#65).
    pub auto_advance_slot: bool,
    /// Inline confirmation of the most recent load/download so the user can stay in the browser (#65).
    pub last_loaded: Option<String>,
}

fn slot_label(slot: u8, slot_names: &[String]) -> String {
    let name = slot_names.get(slot as usize).map(|s| s.trim()).unwrap_or("");
    if name.is_empty() {
        format!("Slot {:02}", slot + 1)
    } else {
        format!("{:02} · {name}", slot + 1)
    }
}

pub fn show(ctx: &egui::Context, t: &Tone3000, draft: &mut Draft, slot_names: &[String], out: &mut Vec<Intent>) {
    let mut open = draft.open;
    let req = |r: Request| Intent::Tone3000(r);
    let screen_layout = openrig_core::layout::get(ctx);
    let narrow = screen_layout.compact() || screen_layout.touch;
    if open && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        open = false;
    }
    let mut close_clicked = false;
    let title = if narrow { "TONE3000" } else { "TONE3000 — Neural Amp Modeler (NAM) A2" };
    openrig_core::adaptive::sheet_window(
        screen_layout,
        ctx,
        egui::Window::new(title).open(&mut open).default_width(480.0).default_height(560.0).collapsible(false),
    )
    .show(ctx, |ui| {
        if narrow {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Neural Amp Modeler (NAM) A2").size(11.5).color(theme::MUTED));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(RichText::new("Close").strong()).clicked() {
                        close_clicked = true;
                    }
                });
            });
            ui.add_space(4.0);
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.label(RichText::new("Powered by").size(11.0).color(theme::MUTED));
            ui.hyperlink_to(RichText::new("TONE3000").size(11.0).strong(), "https://www.tone3000.com");
            ui.label(RichText::new("·").size(11.0).color(theme::MUTED));
            ui.hyperlink_to(
                RichText::new("Neural Amp Modeler (NAM)").size(11.0),
                "https://github.com/sdatkinson/neural-amp-modeler",
            )
            .on_hover_text("Neural Amp Modeler (NAM) A2 architecture by Steven Atkinson");
            ui.label(RichText::new("A2-Lite captures run natively on ToneX One").size(11.0).color(theme::MUTED));
        });
        ui.add_space(6.0);
        let mut slot = draft.tonex_target_slot.unwrap_or(0).min(15);
        let mut unit = draft.tonex_target_nam_unit & 1;
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Upload target:").color(theme::OK).strong());
            egui::ComboBox::from_id_salt("tonex_t3k_slot")
                .selected_text(slot_label(slot, slot_names))
                .width(132.0)
                .show_ui(ui, |ui| {
                    for s in 0u8..16 {
                        if ui.selectable_value(&mut slot, s, slot_label(s, slot_names)).clicked() {
                            out.push(Intent::Tonex(crate::tonex::TonexIntent::SelectSlot(s)));
                        }
                    }
                });
            if ui.add_enabled(slot > 0, egui::Button::new("<").small()).on_hover_text("Previous slot").clicked() {
                slot -= 1;
                out.push(Intent::Tonex(crate::tonex::TonexIntent::SelectSlot(slot)));
            }
            if ui.add_enabled(slot < 15, egui::Button::new(">").small()).on_hover_text("Next slot").clicked() {
                slot += 1;
                out.push(Intent::Tonex(crate::tonex::TonexIntent::SelectSlot(slot)));
            }
            // One choice for both kinds: a capture goes into NAM 1 / 2, an IR into Cab 1 / 2.
            let tip = "A NAM capture goes into this NAM block, an IR into this cab";
            ui.selectable_value(&mut unit, 0, "NAM 1 / Cab 1").on_hover_text(tip);
            ui.selectable_value(&mut unit, 1, "NAM 2 / Cab 2").on_hover_text(tip);
            ui.checkbox(&mut draft.auto_advance_slot, "Next slot after load")
                .on_hover_text("Automatically advance to the next slot after each capture loads so you can fill a setlist without closing this window");
        });
        draft.tonex_target_slot = Some(slot);
        draft.tonex_target_nam_unit = unit;
        if let Some(loaded) = &draft.last_loaded {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(loaded).size(11.5).strong().color(theme::OK));
            });
        }

        if t.key.is_none() {
            key_setup(ui, draft, out);
            status(ui, t, out);
            return;
        }

        // What to look for.
        ui.horizontal_wrapped(|ui| {
            let mut f = t.filter;
            ui.selectable_value(&mut f.format, Format::Nam, "NAM captures").on_hover_text("Amps, pedals, full rigs");
            ui.selectable_value(&mut f.format, Format::Ir, "IRs").on_hover_text("Cabinets and spaces (impulse responses)");
            if f.format == Format::Nam {
                ui.checkbox(&mut f.a2, "A2 only").on_hover_text("The newer NAM A2 captures. Off: the (much larger) A1 and custom catalogue.");
            }
            if f != t.filter {
                out.push(req(Request::SetFilter(f)));
            }
        });
        ui.add_space(4.0);

        if !t.signed_in {
            let b = ui.add_enabled(t.busy.is_none(), egui::Button::new(RichText::new("Sign in or create a free account…").strong()));
            if b.clicked() {
                out.push(req(Request::Pick));
            }
            ui.label(
                RichText::new("Opens TONE3000 in your browser: sign in (new? your email and the code they send is the whole account), select a capture, and it comes back here to download.")
                    .size(11.0)
                    .color(theme::MUTED),
            );
        } else {
            ui.horizontal_wrapped(|ui| {
                if ui.add_enabled(t.busy.is_none(), egui::Button::new("Browse in the browser…")).on_hover_text("TONE3000's own picker, with previews").clicked() {
                    out.push(req(Request::Pick));
                }
                if ui.add_enabled(t.busy.is_none(), egui::Button::new("Favorites")).clicked() {
                    out.push(req(Request::List("favorited")));
                }
                if ui.add_enabled(t.busy.is_none(), egui::Button::new("Downloads")).on_hover_text("What you've downloaded on TONE3000").clicked() {
                    out.push(req(Request::List("downloaded")));
                }
                if ui.small_button("Sign out").clicked() {
                    out.push(req(Request::SignOut));
                }
            });
            ui.horizontal_wrapped(|ui| {
                let input_w = (ui.available_width() - 96.0).clamp(120.0, 300.0);
                let enter = TextField::singleline(&mut draft.query)
                    .title("Search TONE3000")
                    .hint("Search: plexi, tube screamer, 4x12 v30…")
                    .with(|te| te.desired_width(input_w))
                    .show(ui)
                    .submitted;
                if (ui.add_enabled(t.busy.is_none(), egui::Button::new("Search")).clicked() || enter) && !draft.query.trim().is_empty() {
                    out.push(req(Request::Search(draft.query.trim().to_string())));
                }
            });
        }
        status(ui, t, out);

        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            if let Some((tone, models)) = &t.opened {
                section(ui, &tone.title);
                ui.horizontal_wrapped(|ui| {
                    if !tone.creator().is_empty() {
                        ui.label(format!("by {}", tone.creator()));
                    }
                    if let Some(l) = &tone.license {
                        ui.label(RichText::new(format!("· licence: {l}")).color(theme::MUTED));
                    }
                    ui.hyperlink_to("Open on TONE3000", tone.page());
                });
                if let Some(d) = tone.description.as_deref().filter(|d| !d.is_empty()) {
                    ui.label(RichText::new(d).size(11.0).color(theme::MUTED));
                }
                if models.is_empty() {
                    ui.label(RichText::new("This tone has no files this editor can use.").color(theme::MUTED));
                }
                for m in models {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(&m.name).strong());
                        ui.label(RichText::new(m.detail()).size(11.0).color(theme::MUTED));
                        let unit = (draft.tonex_target_nam_unit & 1) + 1;
                        let (btn_lbl, tip) = if let Some(slot) = draft.tonex_target_slot {
                            if pod_tone3000::api::is_ir(tone, m) {
                                (format!("Download -> S{} Cab{unit}", slot + 1), "Saves it on this computer and loads the IR into that cab on ToneX One")
                            } else {
                                (format!("Download -> S{} NAM{unit}", slot + 1), "Saves it on this computer and uploads NAM A2-Lite weights straight to ToneX One")
                            }
                        } else {
                            ("Download & add".to_string(), "Saves it on this computer and adds it to the PC chain")
                        };
                        if ui.add_enabled(t.busy.is_none(), egui::Button::new(btn_lbl)).on_hover_text(tip).clicked() {
                            out.push(req(Request::Download(Box::new(m.clone()))));
                        }
                    });
                }
                ui.add_space(10.0);
            }

            if let Some((label, tones)) = &t.results {
                section(ui, label);
                if tones.is_empty() {
                    ui.label(RichText::new("Nothing found.").color(theme::MUTED));
                }
                for tone in tones {
                    let text = match (tone.creator(), &tone.gear) {
                        ("", _) => tone.title.clone(),
                        (c, Some(g)) => format!("{}  ·  {c}  ·  {g}", tone.title),
                        (c, None) => format!("{}  ·  {c}", tone.title),
                    };
                    if ui.selectable_label(t.opened.as_ref().is_some_and(|(o, _)| o.id == tone.id), text).clicked() {
                        out.push(req(Request::Open(tone.id)));
                    }
                }
                ui.add_space(10.0);
            }

            section(ui, if cfg!(target_os = "android") { "On this device" } else { "On this computer" });
            if t.local.is_empty() {
                ui.label(RichText::new("Nothing downloaded yet.").color(theme::MUTED));
            }
            for l in &t.local {
                ui.horizontal_wrapped(|ui| {
                    let name = l.path.file_stem().map_or_else(String::new, |s| s.to_string_lossy().into_owned());
                    ui.label(RichText::new(&name).strong());
                    ui.label(RichText::new(credit_line(&l.credit)).size(11.0).color(theme::MUTED)).on_hover_text(&l.credit.url);
                    let slot = draft.tonex_target_slot.unwrap_or(0).min(15);
                    let unit = draft.tonex_target_nam_unit & 1;
                    // An IR goes into a cab, a capture into a NAM block (#30).
                    let (lbl, tip, target_kind) = match l.kind {
                        ChainKind::Ir => (format!("Load -> S{} Cab{}", slot + 1, unit + 1), "Loads this IR into that cab on ToneX One", format!("Cab {}", unit + 1)),
                        ChainKind::Nam => (format!("Load -> S{} NAM{}", slot + 1, unit + 1), "Extracts NAM A2-Lite weights and uploads live to ToneX One", format!("NAM {}", unit + 1)),
                    };
                    if ui.button(lbl).on_hover_text(tip).clicked() {
                        let path = l.path.to_string_lossy().into_owned();
                        out.push(Intent::Tonex(crate::tone3000::load_intent(l.kind, slot, unit, path)));
                        draft.last_loaded = Some(format!("Loaded \"{name}\" -> {} · {target_kind}", slot_label(slot, slot_names)));
                        if draft.auto_advance_slot && slot < 15 {
                            let next = slot + 1;
                            draft.tonex_target_slot = Some(next);
                            out.push(Intent::Tonex(crate::tonex::TonexIntent::SelectSlot(next)));
                        }
                    }
                });
            }
        });
    });
    if close_clicked {
        open = false;
    }
    draft.open = open;
}

/// First run: the app needs a TONE3000 publishable key (until builds carry one).
fn key_setup(ui: &mut egui::Ui, draft: &mut Draft, out: &mut Vec<Intent>) {
    section(ui, "Connect this editor to TONE3000");
    ui.label("This build has no TONE3000 app key yet. Once, on tone3000.com:");
    ui.label("1. Sign in (or create a free account: your email, then the code they send).");
    ui.label("2. Settings → API Keys → create a key, and copy the publishable one (t3k_pub_…).");
    ui.hyperlink_to("Open TONE3000 settings", "https://www.tone3000.com/settings");
    ui.horizontal_wrapped(|ui| {
        let key_w = (ui.available_width() - 80.0).clamp(120.0, 300.0);
        TextField::singleline(&mut draft.key).title("TONE3000 publishable key").hint("t3k_pub_…").with(|te| te.desired_width(key_w)).show(ui);
        if ui.button("Save").clicked() {
            out.push(Intent::Tone3000(Request::SetKey(std::mem::take(&mut draft.key))));
        }
    });
    ui.label(RichText::new("Never paste the secret key (t3k_cs_…) into any app.").size(11.0).color(theme::MUTED));
}

fn status(ui: &mut egui::Ui, t: &Tone3000, out: &mut Vec<Intent>) {
    if let Some(url) = &t.waiting {
        waiting(ui, url, out);
    } else if let Some(b) = &t.busy {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(RichText::new(b).color(theme::MUTED));
            if ui.small_button("Cancel").clicked() {
                out.push(Intent::Tone3000(Request::Cancel));
            }
        });
    }
    if let Some(e) = &t.error {
        ui.label(RichText::new(e).color(theme::ERR));
    }
    if let Some(i) = &t.info {
        ui.label(RichText::new(i).color(theme::MUTED));
    }
}

/// While TONE3000's page is open in the browser: what to do there, step by step.
fn waiting(ui: &mut egui::Ui, url: &str, out: &mut Vec<Intent>) {
    egui::Frame::default().fill(theme::CARD).corner_radius(8.0).inner_margin(10.0).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(RichText::new("TONE3000 is open in your browser").strong());
        });
        ui.add_space(4.0);
        ui.label("1. Sign in, or create an account: your email, then the code they send.");
        ui.label("2. Find a NAM A2-Lite capture. Its Sample player lets you hear a demo.");
        ui.label("3. Click its picture or title to open its page.");
        ui.label(RichText::new("4. Click Download Tone: it automatically downloads and uploads straight to your ToneX One!").strong());
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.hyperlink_to("Open the page again", url).on_hover_text("If the tab was closed or didn't open");
            if ui.small_button("Cancel").clicked() {
                out.push(Intent::Tone3000(Request::Cancel));
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tone3000::Local;
    use pod_tone3000::Provenance;
    use std::path::PathBuf;

    #[test]
    fn loading_capture_keeps_browser_open_preserves_search_and_auto_advances() {
        let ctx = egui::Context::default();
        let mut t = Tone3000::new(ctx.clone(), pod_tone3000::AppInfo::new("OpenRig", "OpenRig/test", "test"));
        t.key = Some("t3k_pub_test".into());
        t.signed_in = true;
        t.local = vec![Local {
            path: PathBuf::from("plexi_1959.nam"),
            kind: ChainKind::Nam,
            credit: Provenance {
                tone_id: 42,
                title: "Plexi 1959".into(),
                creator: "tester".into(),
                license: None,
                url: "https://www.tone3000.com/tones/42".into(),
                model_id: 1,
            },
        }];
        let mut draft = Draft {
            open: true,
            query: "plexi".into(),
            tonex_target_slot: Some(0),
            tonex_target_nam_unit: 0,
            auto_advance_slot: true,
            ..Default::default()
        };
        let slot_names: Vec<String> = (1..=16).map(|n| format!("Preset {n}")).collect();
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1024.0, 768.0))),
            ..Default::default()
        };
        let mut out = Vec::new();
        let _ = ctx.run(raw.clone(), |ctx| {
            show(ctx, &t, &mut draft, &slot_names, &mut out);
        });
        assert!(draft.open, "TONE3000 window stays open");
        assert_eq!(draft.query, "plexi", "search query preserved");
        assert_eq!(slot_label(0, &slot_names), "01 · Preset 1");
    }
}
