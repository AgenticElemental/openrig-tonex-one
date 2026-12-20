//! The probe's one screen: what it's doing, a Run / Stop button, the microphone permission, and
//! the results in plain words as they come. Built for a tablet nobody can reach over adb while
//! the device under test holds its USB port: it starts on its own and says when to plug back.

use crate::config::Config;
use crate::suite::Suite;
use eframe::egui::{self, Color32, RichText, Stroke};
use openrig_core::theme;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

pub struct ProbeApp {
    suite: Suite,
    cfg: Config,
    cfg_source: String,
    dir: Option<PathBuf>,
    permission: Arc<AtomicBool>,
    autostarted: bool,
}

impl ProbeApp {
    pub fn new(cc: &eframe::CreationContext<'_>, dir: Option<PathBuf>) -> Self {
        theme::apply(&cc.egui_ctx);
        let (cfg, cfg_source) = Config::load(dir.as_deref());
        let permission = Arc::new(AtomicBool::new(false));
        // The permission prompt at launch (Android shows it over the app), and a watcher so the
        // UI never makes a JNI call itself.
        let watch = permission.clone();
        let ctx = cc.egui_ctx.clone();
        let _ = std::thread::Builder::new().name("probe-permission".into()).spawn(move || {
            crate::request_permission();
            loop {
                let now = crate::permission_granted();
                if now != watch.swap(now, Ordering::AcqRel) {
                    ctx.request_repaint();
                }
                std::thread::sleep(Duration::from_millis(700));
            }
        });
        Self { suite: Suite::new(), cfg, cfg_source, dir, permission, autostarted: false }
    }

    fn reload(&mut self) {
        let (cfg, src) = Config::load(self.dir.as_deref());
        self.cfg = cfg;
        self.cfg_source = src;
    }
}

fn card(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(theme::CARD)
        .stroke(Stroke::new(1.0_f32, theme::LINE))
        .corner_radius(8.0)
        .inner_margin(16.0)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        });
}

impl eframe::App for ProbeApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let st = self.suite.snapshot();
        let granted = self.permission.load(Ordering::Acquire);
        if self.cfg.autostart && granted && !self.autostarted && !st.running && !st.done {
            self.autostarted = true;
            self.suite.start(self.cfg.clone(), self.dir.clone());
        }
        if st.running {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
        crate::system_bar_insets(ctx);

        egui::TopBottomPanel::top("bar")
            .exact_height(52.0)
            .frame(egui::Frame::new().fill(theme::PANEL).inner_margin(egui::Margin::symmetric(18, 0)))
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(RichText::new("OpenRig audio probe").size(21.0).strong().color(theme::TEXT));
                    ui.label(RichText::new(format!("v{}", crate::version())).size(13.0).color(theme::MUTED));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new("by askit.fun").size(13.0).color(theme::CYAN));
                    });
                });
            });

        egui::CentralPanel::default().frame(egui::Frame::new().fill(theme::BG).inner_margin(20.0)).show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                card(ui, |ui| {
                    let (color, phase) = if st.error.is_some() {
                        (theme::WARN, format!("{} — {}", st.phase, st.error.clone().unwrap_or_default()))
                    } else if st.done {
                        (theme::OK, st.phase.clone())
                    } else if st.running {
                        (theme::CYAN, st.phase.clone())
                    } else {
                        (theme::MUTED, "Ready".to_string())
                    };
                    ui.label(RichText::new(phase).size(26.0).strong().color(color));
                    if !st.detail.is_empty() {
                        ui.label(RichText::new(&st.detail).size(16.0).color(theme::TEXT));
                    }
                    if st.running {
                        ui.add_space(8.0);
                        ui.add(egui::ProgressBar::new(st.progress).show_percentage());
                    }
                    if st.done {
                        ui.add_space(6.0);
                        if let Some(p) = &st.saved_to {
                            ui.label(RichText::new(format!("Saved: {p}")).size(14.0).color(theme::MUTED));
                        }
                        ui.label(RichText::new("You can plug the tablet back into the computer now.").size(16.0).color(theme::TEXT));
                    }
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        let big = |t: &str| egui::Button::new(RichText::new(t).size(18.0)).min_size(egui::vec2(170.0, 44.0));
                        if st.running {
                            if ui.add(big("Stop")).clicked() {
                                self.suite.stop.store(true, Ordering::Release);
                            }
                        } else if ui.add_enabled(granted, big(if st.done { "Run again" } else { "Run tests" })).clicked() {
                            self.reload();
                            self.suite.start(self.cfg.clone(), self.dir.clone());
                        }
                        if !granted && ui.add(big("Allow microphone")).clicked() {
                            std::thread::spawn(crate::request_permission);
                        }
                        if !st.running && ui.add(big("Reload probe.json")).clicked() {
                            self.reload();
                        }
                    });
                    if !granted {
                        ui.label(RichText::new("Recording needs Android's Microphone permission, also from a USB device.").size(14.0).color(theme::WARN));
                    }
                });
                ui.add_space(12.0);
                card(ui, |ui| {
                    let c = &self.cfg;
                    let lp = if c.loop_device.is_empty() { "the default device".to_string() } else { c.loop_device.clone() };
                    let midi = if c.midi_port.is_empty() || c.setup.is_empty() {
                        "no MIDI messages".to_string()
                    } else {
                        format!("{} setup / {} teardown messages to {}", c.setup.len(), c.teardown.len(), c.midi_port)
                    };
                    let modes: Vec<&str> = c.modes.iter().map(|m| m.label()).collect();
                    let lines = [
                        format!("Settings: {} · loop through {lp} · {midi}", self.cfg_source),
                        format!("Round trip: {} × {} runs, {} clicks each", modes.join(", "), c.latency_runs, c.clicks_per_run),
                        format!(
                            "Glitch run: {} min ({}) · monitor route to {:?} for {} s · {}",
                            c.glitch_minutes,
                            c.glitch_mode.label(),
                            c.monitor_output,
                            c.monitor_seconds,
                            if c.autostart { "starts on its own when the device is plugged in" } else { "press Run tests" }
                        ),
                    ];
                    for l in lines {
                        ui.label(RichText::new(l).size(14.0).color(theme::MUTED));
                    }
                });
                if !st.lines.is_empty() {
                    ui.add_space(12.0);
                    card(ui, |ui| {
                        ui.label(RichText::new("RESULTS").size(12.0).color(theme::MUTED));
                        for l in &st.lines {
                            ui.add_space(4.0);
                            ui.label(RichText::new(l).size(15.0).color(Color32::from_gray(230)));
                        }
                    });
                }
            });
        });
    }
}
