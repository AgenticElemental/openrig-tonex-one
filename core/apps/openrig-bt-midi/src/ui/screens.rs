//! The screens around the controller: layouts (with import / export), templates, settings. Each
//! has a top bar with a back button and the askit.fun status bar at the bottom. About & Support
//! and the updater are core's windows.

use super::{draw, kit, play, App, Ask, CoreAsk, Screen};
use crate::link::State as LinkState;
use crate::model::{LayoutFile, Orientation};
use eframe::egui::{self, vec2, Align2, CornerRadius, FontId, RichText, Sense, Ui};
use openrig_core::{platform, theme};
use std::time::Instant;

const SITE: &str = "https://askit.fun";
/// Widest a column of content gets on a tablet.
const COLUMN: f32 = 720.0;


/// Top bar, status bar and a scrolling centred column for `body`.
fn page(app: &mut App, ctx: &egui::Context, title: &str, actions: impl FnOnce(&mut App, &mut Ui), body: impl FnOnce(&mut App, &mut Ui)) {
    let side = egui::Margin::symmetric(12, 0);
    egui::TopBottomPanel::top("screen-top")
        .exact_height(58.0)
        .frame(egui::Frame::new().fill(theme::PANEL).inner_margin(side))
        .show(ctx, |ui| {
            ui.horizontal_centered(|ui| {
                let (r, resp) = ui.allocate_exact_size(vec2(kit::TOUCH, kit::TOUCH), Sense::click());
                if resp.is_pointer_button_down_on() {
                    ui.painter().circle_filled(r.center(), 22.0, theme::CARD_HOVER);
                }
                ui.painter().text(r.center(), Align2::CENTER_CENTER, "←", FontId::proportional(24.0), theme::TEXT);
                if resp.on_hover_text("Back").clicked() {
                    app.back();
                }
                ui.label(RichText::new(title).size(20.0).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| actions(app, ui));
            });
        });
    egui::TopBottomPanel::bottom("screen-status")
        .exact_height(34.0)
        .frame(egui::Frame::new().fill(theme::PANEL).inner_margin(side))
        .show(ctx, |ui| status_bar(app, ui));
    egui::CentralPanel::default().frame(egui::Frame::new().fill(theme::BG)).show(ctx, |ui| {
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            let full = ui.available_width();
            let w = (full - 24.0).min(COLUMN);
            let pad = ((full - w) / 2.0).max(12.0);
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                ui.add_space(pad);
                ui.vertical(|ui| {
                    ui.set_width(w);
                    body(app, ui);
                    ui.add_space(24.0);
                });
            });
        });
    });
}

/// `Updates | by askit.fun`, bottom right; "Updates" turns into "Update vX" when one is out.
fn status_bar(app: &mut App, ui: &mut Ui) {
    ui.horizontal_centered(|ui| {
        let label = format!("OpenRig BT Midi v{}", crate::version());
        ui.label(RichText::new(label).size(13.0).color(theme::MUTED));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if link(ui, "by askit.fun", theme::CYAN).clicked() {
                platform::open_url(SITE);
            }
            ui.label(RichText::new("|").size(13.0).color(theme::LINE));
            let (text, color) = match &app.update_label {
                Some(l) => (l.clone(), theme::OK),
                None => ("Updates".to_string(), theme::MUTED),
            };
            if link(ui, &text, color).clicked() {
                app.core_ask = Some(CoreAsk::Updates);
            }
        });
    });
}

/// Small text that opens something; its touch area is a full row high.
fn link(ui: &mut Ui, text: &str, color: egui::Color32) -> egui::Response {
    let g = ui.painter().layout_no_wrap(text.to_string(), FontId::proportional(13.5), color);
    let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 8.0, 30.0), Sense::click());
    let c = if resp.is_pointer_button_down_on() { theme::TEXT } else { color };
    ui.painter().galley(r.center() - g.size() / 2.0, g, c);
    resp
}

// --- Layouts -----------------------------------------------------------------------------------

pub fn layouts(app: &mut App, ctx: &egui::Context, now: Instant) {
    page(
        app,
        ctx,
        "Layouts",
        |app, ui| {
            if kit::button(ui, "+ New", kit::Tone::Primary, false).clicked() {
                app.screen = Screen::Templates;
            }
            if kit::button(ui, "Import", kit::Tone::Normal, false).clicked() {
                app.import();
            }
        },
        |app, ui| {
            let cols = if ui.available_width() > 560.0 { 2 } else { 1 };
            let gap = 12.0;
            let w = (ui.available_width() - gap * (cols as f32 - 1.0)) / cols as f32;
            let n = app.layouts.len();
            let mut i = 0;
            while i < n {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for k in i..(i + cols).min(n) {
                        ui.vertical(|ui| {
                            ui.set_width(w);
                            layout_card(app, ui, k, now);
                        });
                    }
                });
                ui.add_space(gap - ui.spacing().item_spacing.y);
                i += cols;
            }
            ui.add_space(6.0);
            ui.label(RichText::new(format!("Layouts are files ({}): export one to keep it or send it, import one to add it. Opening such a file on the phone adds it too.", crate::model::FILE_EXT)).color(theme::MUTED));
        },
    );
}

fn layout_card(app: &mut App, ui: &mut Ui, i: usize, now: Instant) {
    let active = i == app.active;
    let frame = egui::Frame::new()
        .fill(theme::CARD)
        .stroke(kit::line(if active { 2.0 } else { 1.0 }, if active { theme::CYAN } else { theme::LINE }))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(egui::Margin::same(12));
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        let l = &app.layouts[i];
        let aspect = match l.orientation {
            Orientation::Landscape => 16.0 / 9.0,
            Orientation::Portrait => 9.0 / 16.0,
        };
        let pw = ui.available_width();
        // Capped, so the name and buttons stay in view on a phone held sideways.
        let ph = (pw / aspect).min(if aspect < 1.0 { 240.0 } else { 200.0 });
        let (area, resp) = ui.allocate_exact_size(vec2(pw, ph), Sense::click());
        let prev = egui::Rect::from_center_size(area.center(), vec2((ph * aspect).min(pw), ph));
        draw::preview(ui.painter(), prev, &l.pages[0].controls, now);
        let controls = l.controls().count();
        let pages = l.pages.len();
        let name = l.name.clone();
        let id = l.id.clone();
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(&name).size(18.0).strong());
            if active {
                ui.label(RichText::new("ON SCREEN").size(11.0).color(theme::CYAN).strong());
            }
        });
        let o = if l.orientation == Orientation::Landscape { "Landscape" } else { "Portrait" };
        let info = if pages > 1 { format!("{o} · {controls} controls · {pages} pages") } else { format!("{o} · {controls} controls") };
        ui.label(RichText::new(info).color(theme::MUTED).size(14.0));
        let mut play = resp.clicked();
        ui.horizontal(|ui| {
            play |= kit::button(ui, "Play", kit::Tone::Primary, false).clicked();
            if kit::button(ui, "Edit", kit::Tone::Normal, false).clicked() {
                app.activate(i);
                app.screen = Screen::Edit;
            }
            let more = kit::button(ui, "⋯", kit::Tone::Normal, false);
            let pid = ui.make_persistent_id(("layout-menu", &id));
            if more.clicked() {
                ui.memory_mut(|m| m.toggle_popup(pid));
            }
            egui::popup_below_widget(ui, pid, &more, egui::PopupCloseBehavior::CloseOnClick, |ui| {
                ui.set_min_width(220.0);
                if kit::button(ui, "Rename", kit::Tone::Quiet, true).clicked() {
                    app.ask(Ask::RenameLayout(id.clone()), "Layout name", &name, "e.g. Live set");
                }
                if kit::button(ui, "Duplicate", kit::Tone::Quiet, true).clicked() {
                    let copy = app.layouts[i].clone();
                    app.add_layout(copy, false);
                    // Stay on this screen, with the copy listed.
                    app.screen = Screen::Layouts;
                }
                if kit::button(ui, "Export to a file", kit::Tone::Quiet, true).clicked() {
                    app.export(i);
                }
                if kit::button(ui, "Share…", kit::Tone::Quiet, true).clicked() {
                    let json = LayoutFile::new(&app.layouts[i]).to_json();
                    if !platform::share_text(&name, &json) {
                        app.toast("Sharing works on the phone");
                    }
                }
                if i > 0 && kit::button(ui, "Move up", kit::Tone::Quiet, true).clicked() {
                    app.layouts.swap(i, i - 1);
                    if app.active == i {
                        app.active -= 1;
                    } else if app.active == i - 1 {
                        app.active += 1;
                    }
                    app.save_settings();
                }
                if kit::button(ui, "Delete…", kit::Tone::Danger, true).clicked() {
                    app.confirm_delete = Some(id.clone());
                }
            });
        });
        if play {
            app.activate(i);
            app.screen = Screen::Play;
        }
    });
}

// --- Templates ---------------------------------------------------------------------------------

pub fn templates(app: &mut App, ctx: &egui::Context, now: Instant) {
    page(
        app,
        ctx,
        "New layout",
        |_, _| {},
        |app, ui| {
            ui.label(RichText::new("Start from one of these. Everything in it can be changed: tap a control in the editor to set what it sends.").color(theme::MUTED));
            ui.add_space(6.0);
            for t in crate::templates::ALL {
                let l = (t.build)();
                let resp = kit::card(ui, |ui| {
                    ui.horizontal(|ui| {
                        let aspect: f32 = if l.orientation == Orientation::Landscape { 16.0 / 9.0 } else { 9.0 / 16.0 };
                        let h = 96.0;
                        let (r, _) = ui.allocate_exact_size(vec2(h * aspect.max(0.75), h), Sense::hover());
                        let pr = egui::Rect::from_center_size(r.center(), vec2(h * aspect, h));
                        draw::preview(ui.painter(), pr, &l.pages[0].controls, now);
                        ui.vertical(|ui| {
                            ui.label(RichText::new(t.name).size(18.0).strong());
                            ui.label(RichText::new(t.about).color(theme::MUTED));
                        });
                    });
                    ui.interact(ui.min_rect(), ui.id().with(("tpl", t.name)), Sense::click())
                });
                if resp.clicked() {
                    app.add_layout(l, true);
                }
                ui.add_space(2.0);
            }
        },
    );
}

// --- Settings ----------------------------------------------------------------------------------

pub fn settings(app: &mut App, ctx: &egui::Context) {
    page(app, ctx, "Settings", |_, _| {}, |app, ui| {
        kit::heading(ui, "Bluetooth");
        kit::card(ui, |ui| bluetooth(app, ui));
        kit::heading(ui, "Playing");
        kit::card(ui, |ui| {
            let s = &mut app.settings;
            let mut changed = false;
            changed |= kit::switch(ui, &mut s.haptics, "Vibrate on press", "A short tick when a pad or switch fires (after its message is sent)");
            changed |= kit::switch(ui, &mut s.show_midi, "Show what controls send", "A small caption on each control, e.g. CC 20 · ch 1");
            changed |= kit::switch(ui, &mut s.latency_readout, "Send-time readout", "Bluetooth timing in the play bar, and each send in the log (for latency tests)");
            changed |= kit::switch(ui, &mut s.snap, "Snap to grid while editing", "");
            if changed {
                app.save_settings();
            }
        });
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            if kit::button(ui, "Updates…", kit::Tone::Normal, false).clicked() {
                app.core_ask = Some(CoreAsk::Updates);
            }
            if kit::button(ui, "About & support", kit::Tone::Normal, false).clicked() {
                app.core_ask = Some(CoreAsk::About);
            }
        });
    });
}

fn bluetooth(app: &mut App, ui: &mut Ui) {
    let (dot, text) = play::status_text(app);
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(14.0, 22.0), Sense::hover());
        ui.painter().circle_filled(r.center(), 6.0, dot);
        ui.label(RichText::new(text).size(17.0));
    });
    let state = app.link.state().clone();
    match state {
        LinkState::NeedsPermission => {
            if kit::button(ui, "Allow Nearby devices", kit::Tone::Primary, true).clicked() {
                app.link.request_permissions();
            }
        }
        LinkState::BluetoothOff => {
            if kit::button(ui, "Turn Bluetooth on", kit::Tone::Primary, true).clicked() {
                app.link.request_enable();
            }
        }
        LinkState::Desktop => {
            ui.label(RichText::new("The desktop preview has no Bluetooth: it's for designing layouts.").color(theme::MUTED));
        }
        _ => {}
    }
    if !matches!(state, LinkState::Desktop | LinkState::NoBluetooth | LinkState::CantAdvertise) {
        let name = app.link.device_name();
        if !name.is_empty() {
            ui.label(RichText::new(format!("Hosts list this controller as “{name}” and find it again by that name. It's this phone's Bluetooth name, for every Bluetooth device.")).color(theme::MUTED));
        }
        if app.link.name_hidden() {
            ui.label(RichText::new(format!("That name is too long for hosts to see (at most {} letters): they list this phone without a name. Rename it shorter.", crate::link::NAME_MAX_BYTES)).color(theme::WARN));
        }
        if !name.is_empty() && kit::button(ui, "Rename…", kit::Tone::Normal, true).clicked() {
            app.ask(super::Ask::DeviceName, "Bluetooth name", &name, "Renames this phone for every Bluetooth device");
        }
    }
    let hosts = app.link.hosts();
    for h in &hosts {
        ui.add_space(4.0);
        egui::Frame::new().fill(theme::BG).corner_radius(CornerRadius::same(10)).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let name = if h.name.is_empty() { h.address.clone() } else { h.name.clone() };
            ui.label(RichText::new(name).strong());
            let secs = h.connected_for.as_secs();
            let state = if h.subscribed { "receiving" } else { "connected, not listening yet" };
            ui.label(RichText::new(format!("{state} · packet {} bytes · {}:{:02}", h.mtu.saturating_sub(3), secs / 60, secs % 60)).color(theme::MUTED).size(14.0));
        });
    }
    let mut low = app.settings.low_latency;
    if kit::switch(ui, &mut low, "Low latency", "Asks the host for the shortest connection interval (7.5 ms). Off saves a little battery.") {
        app.settings.low_latency = low;
        app.link.set_low_latency(low);
        app.save_settings();
    }
    if !matches!(state, LinkState::Desktop | LinkState::NoBluetooth | LinkState::CantAdvertise) {
        let mut echo = app.link.echo();
        if kit::switch(ui, &mut echo, "Echo (latency test)", "Sends every message a host writes straight back, so the host can time the round trip. Off at every start; don't use it with a host that echoes too.") {
            app.link.set_echo(echo);
        }
        let s = app.link.stats();
        if s.packets > 0 {
            ui.label(
                RichText::new(format!("{} packets sent · last hand-off to Bluetooth {:.2} ms · longest wait in queue {:.1} ms", s.packets, s.last_notify_us as f32 / 1000.0, s.max_queue_wait_us as f32 / 1000.0))
                    .color(theme::MUTED)
                    .size(13.0),
            );
        }
        if kit::button(ui, "Restart Bluetooth", kit::Tone::Normal, true).clicked() {
            app.link.restart();
            app.toast("Bluetooth restarted");
        }
    }
}
