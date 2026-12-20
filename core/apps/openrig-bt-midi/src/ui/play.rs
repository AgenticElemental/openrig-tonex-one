//! Play mode: the controller, full screen. Raw touches (every finger on its own) go straight to
//! the engine in the frame they arrive, before anything is drawn, so a pad lights in the same
//! frame its message leaves. A slim bar on top shows the link, the pages and the edit button,
//! which opens edit mode only after a one-second hold (a stray foot never does).

use super::{draw, kit, App, Screen};
use crate::engine::{Geo, TouchKey};
use crate::link::State;
use eframe::egui::{self, pos2, vec2, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, StrokeKind};
use openrig_core::theme;
use std::collections::HashSet;
use std::time::{Duration, Instant};

pub const BAR_H: f32 = 44.0;
pub const MARGIN: f32 = 8.0;
const HOLD: Duration = Duration::from_millis(1000);
const MOUSE: TouchKey = u64::MAX;

/// The controller's area inside the safe screen area (the editor letterboxes to its shape).
pub fn canvas_rect(safe: Rect) -> Rect {
    Rect::from_min_max(pos2(safe.left() + MARGIN, safe.top() + BAR_H + 2.0), pos2(safe.right() - MARGIN, safe.bottom() - MARGIN))
}

#[derive(Default)]
pub struct PlayState {
    hold: Option<(TouchKey, Instant)>,
    /// Touches the bar or a card took (not the engine's).
    captured: HashSet<TouchKey>,
    mouse_down: bool,
    card_rect: Option<Rect>,
    show_howto: bool,
}

impl PlayState {
    pub fn holding(&self) -> bool {
        self.hold.is_some()
    }
}

enum Phase {
    Start,
    Move,
    End,
}

pub fn show(app: &mut App, ctx: &egui::Context, now: Instant) {
    let safe = ctx.screen_rect();
    let canvas = canvas_rect(safe);
    let bar = Rect::from_min_size(safe.min, vec2(safe.width(), BAR_H));
    let edit_btn = Rect::from_min_size(pos2(bar.right() - BAR_H - 4.0, bar.top()), vec2(BAR_H + 4.0, BAR_H));
    let tabs = page_tabs(app, bar, edit_btn);

    // --- Input first: same-frame response ---
    let events = ctx.input(|i| i.events.clone());
    let geo = Geo { w: canvas.width(), h: canvas.height() };
    let android = cfg!(target_os = "android");
    for ev in events {
        let (key, phase, pos) = match ev {
            egui::Event::Touch { id, phase, pos, .. } => (
                id.0,
                match phase {
                    egui::TouchPhase::Start => Phase::Start,
                    egui::TouchPhase::Move => Phase::Move,
                    egui::TouchPhase::End | egui::TouchPhase::Cancel => Phase::End,
                },
                pos,
            ),
            // The desktop preview plays with the mouse (on Android, egui also makes pointer
            // events from the first finger: those are ignored, the touch itself counts).
            egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, .. } if !android => {
                app.play.mouse_down = pressed;
                (MOUSE, if pressed { Phase::Start } else { Phase::End }, pos)
            }
            egui::Event::PointerMoved(pos) if !android && app.play.mouse_down => (MOUSE, Phase::Move, pos),
            _ => continue,
        };
        let norm = |p: Pos2| ((p.x - canvas.left()) / canvas.width(), (p.y - canvas.top()) / canvas.height());
        match phase {
            Phase::Start => {
                if edit_btn.contains(pos) {
                    app.play.hold = Some((key, now));
                    app.play.captured.insert(key);
                } else if let Some((_, p)) = tabs.iter().find(|(r, _)| r.contains(pos)) {
                    app.set_page(*p);
                    app.play.captured.insert(key);
                } else if app.play.card_rect.is_some_and(|r| r.contains(pos)) || bar.contains(pos) {
                    app.play.captured.insert(key);
                } else {
                    let (x, y) = norm(pos);
                    let outs = app.engine.begin(&app.layouts[app.active], app.page, key, x, y, geo, now);
                    app.run(outs);
                }
            }
            Phase::Move => {
                if app.play.captured.contains(&key) {
                    if app.play.hold.is_some_and(|(k, _)| k == key) && !edit_btn.expand(16.0).contains(pos) {
                        app.play.hold = None;
                    }
                } else {
                    let (x, y) = norm(pos);
                    let outs = app.engine.drag(&app.layouts[app.active], key, x, y, geo);
                    app.run(outs);
                }
            }
            Phase::End => {
                if app.play.captured.remove(&key) {
                    if app.play.hold.is_some_and(|(k, _)| k == key) {
                        app.play.hold = None;
                    }
                } else {
                    let outs = app.engine.end(&app.layouts[app.active], key, now);
                    app.run(outs);
                }
            }
        }
    }
    if let Some((_, since)) = app.play.hold {
        if now.duration_since(since) >= HOLD {
            app.play.hold = None;
            app.play.captured.clear();
            let outs = app.engine.release_all(&app.layouts[app.active], now);
            app.run(outs);
            openrig_core::platform::haptic(openrig_core::platform::Haptic::Click);
            app.screen = Screen::Edit;
            ctx.request_repaint();
            return;
        }
    }

    // --- Draw ---
    egui::CentralPanel::default().frame(egui::Frame::new().fill(theme::BG)).show(ctx, |ui| {
        let p = ui.painter().clone();
        let layout = &app.layouts[app.active];
        let opts = draw::Opts { show_midi: app.settings.show_midi, now, mini: false };
        if let Some(page) = layout.pages.get(app.page) {
            for c in &page.controls {
                let r = Rect::from_min_size(pos2(canvas.left() + c.rect.x * canvas.width(), canvas.top() + c.rect.y * canvas.height()), vec2(c.rect.w * canvas.width(), c.rect.h * canvas.height()));
                draw::control(&p, r.shrink(2.0), c, &app.engine.state(c.id), opts);
            }
            if page.controls.is_empty() {
                p.text(canvas.center(), Align2::CENTER_CENTER, "Empty page: hold the pencil (top right) to add controls", FontId::proportional(18.0), theme::MUTED);
            }
        }
        bar_ui(app, ui, bar, edit_btn, &tabs, now);
    });
    connect_card(app, ctx, canvas);
}

/// Page tabs in the bar's middle, when there's more than one page.
fn page_tabs(app: &App, bar: Rect, edit_btn: Rect) -> Vec<(Rect, usize)> {
    let pages = &app.layout().pages;
    if pages.len() < 2 {
        return Vec::new();
    }
    let room = Rect::from_min_max(pos2(bar.left() + bar.width() * 0.34, bar.top() + 4.0), pos2(edit_btn.left() - 8.0, bar.bottom() - 4.0));
    let w = (room.width() / pages.len() as f32).min(150.0);
    let start = room.center().x - w * pages.len() as f32 / 2.0;
    (0..pages.len()).map(|i| (Rect::from_min_size(pos2(start + w * i as f32, room.top()), vec2(w - 4.0, room.height())), i)).collect()
}

pub(super) fn status_text(app: &App) -> (Color32, String) {
    let (dot, text) = link_text(app);
    if app.link.echo() {
        (dot, format!("{text} · Echo on"))
    } else {
        (dot, text)
    }
}

fn link_text(app: &App) -> (Color32, String) {
    match app.link.state() {
        State::Desktop => (theme::MUTED, "Desktop preview (no Bluetooth)".into()),
        State::NeedsPermission => (theme::WARN, "Allow Nearby devices".into()),
        State::BluetoothOff => (theme::WARN, "Bluetooth is off".into()),
        State::NoBluetooth => (theme::ERR, "No Bluetooth".into()),
        State::CantAdvertise => (theme::ERR, "Can't act as a Bluetooth device".into()),
        State::Starting => (theme::MUTED, "Starting Bluetooth…".into()),
        State::Waiting => (theme::CYAN, "Waiting for a host".into()),
        State::Connected { hosts, listening } => {
            let names = hosts.join(", ");
            if *listening > 0 {
                (theme::OK, names)
            } else {
                (theme::WARN, format!("{names} (connecting…)"))
            }
        }
        State::Failed(e) => (theme::ERR, e.clone()),
    }
}

fn bar_ui(app: &mut App, ui: &mut egui::Ui, bar: Rect, edit_btn: Rect, tabs: &[(Rect, usize)], now: Instant) {
    let p = ui.painter();
    let (dot, text) = status_text(app);
    let left = pos2(bar.left() + MARGIN + 6.0, bar.center().y);
    p.circle_filled(left, 6.0, dot);
    let max_w = tabs.first().map_or(edit_btn.left() - left.x - 160.0, |(r, _)| r.left() - left.x - 24.0).max(60.0);
    let g = kit::fit_text(p, &text, 15.0, 11.0, max_w, theme::TEXT);
    p.galley(pos2(left.x + 14.0, bar.center().y - g.size().y / 2.0), g, theme::TEXT);

    for (r, i) in tabs {
        let on = *i == app.page;
        p.rect(*r, CornerRadius::same(8), if on { theme::CARD_HOVER } else { theme::PANEL }, kit::line(1.0, if on { theme::CYAN } else { theme::LINE }), StrokeKind::Inside);
        let name = app.layout().pages[*i].name.clone();
        let name = if name.is_empty() { format!("{}", i + 1) } else { name };
        let g = kit::fit_text(p, &name, 14.0, 10.0, r.width() - 8.0, if on { theme::CYAN } else { theme::TEXT });
        p.galley(r.center() - g.size() / 2.0, g, if on { theme::CYAN } else { theme::TEXT });
    }

    if app.settings.latency_readout {
        let s = app.link.stats();
        let t = format!("notify {:.2} ms · max queue {:.1} ms · {} pkts", s.last_notify_us as f32 / 1000.0, s.max_queue_wait_us as f32 / 1000.0, s.packets);
        p.text(pos2(edit_btn.left() - 10.0, bar.center().y), Align2::RIGHT_CENTER, t, FontId::proportional(12.0), theme::MUTED);
    }

    // The edit button: a pencil in a ring that fills while held.
    let c = edit_btn.center();
    let holding = app.play.hold.map(|(_, t)| (now.duration_since(t).as_secs_f32() / HOLD.as_secs_f32()).min(1.0));
    p.circle(c, 17.0, if holding.is_some() { theme::CARD_HOVER } else { theme::PANEL }, kit::line(1.0, theme::LINE));
    if let Some(t) = holding {
        kit::ring(p, c, 17.0, t, theme::CYAN, 3.0);
    }
    pencil(p, c, 9.0, if holding.is_some() { theme::CYAN } else { theme::MUTED });
    let _ = ui.interact(edit_btn, ui.id().with("edit-hold"), Sense::hover()).on_hover_text("Hold for a second to edit");
}

/// A pencil drawn with lines (no font glyph needed).
pub fn pencil(p: &egui::Painter, c: Pos2, s: f32, color: Color32) {
    let d = vec2(1.0, -1.0).normalized();
    let n = vec2(d.y, -d.x) * -1.0;
    let a = c - d * s;
    let b = c + d * s;
    let w = s * 0.32;
    let body = vec![a + n * w, b + n * w - d * w * 0.0, b - n * w, a - n * w];
    p.add(egui::Shape::closed_line(body, kit::line(1.6, color)));
    let tip = a - d * (w * 1.8);
    p.add(egui::Shape::convex_polygon(vec![a + n * w, tip, a - n * w], color, Stroke::NONE));
    p.line_segment([b - d * (w * 0.9) + n * w, b - d * (w * 0.9) - n * w], kit::line(1.6, color));
}

/// While no host listens: what to do, and how each kind of host connects.
fn connect_card(app: &mut App, ctx: &egui::Context, canvas: Rect) {
    let state = app.link.state().clone();
    if state.connected() || app.settings.connect_help_hidden && !matches!(state, State::NeedsPermission | State::BluetoothOff) {
        app.play.card_rect = None;
        return;
    }
    let w = (canvas.width() * 0.9).min(520.0);
    let resp = egui::Area::new(egui::Id::new("connect-card"))
        .fixed_pos(pos2(canvas.center().x - w / 2.0, canvas.top() + (canvas.height() * 0.08).min(40.0)))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            ui.set_width(w);
            egui::Frame::new()
                .fill(theme::PANEL)
                .stroke(kit::line(1.0, theme::LINE))
                .corner_radius(CornerRadius::same(16))
                .inner_margin(egui::Margin::same(18))
                .shadow(egui::epaint::Shadow { offset: [0, 6], blur: 24, spread: 0, color: Color32::from_black_alpha(140) })
                .show(ui, |ui| {
                    ui.set_width(w - 36.0);
                    let name = app.link.device_name();
                    let (title, body) = match &state {
                        State::NeedsPermission => ("Allow Nearby devices", "OpenRig BT Midi needs Android's Nearby devices permission to act as a Bluetooth MIDI controller. It is never used for location.".to_string()),
                        State::BluetoothOff => ("Turn Bluetooth on", "Hosts find this controller over Bluetooth.".to_string()),
                        State::NoBluetooth | State::CantAdvertise => ("This device can't be a Bluetooth controller", "It has no Bluetooth LE peripheral mode. Most phones and tablets since 2017 have it.".to_string()),
                        State::Desktop => ("Desktop preview", "This window shows the app's screens for designing layouts. Bluetooth runs on the phone or tablet.".to_string()),
                        State::Failed(e) => ("Bluetooth stopped", e.clone()),
                        _ => ("Connect from your host", format!("This controller is visible as “{}”. Connect to it from the host's Bluetooth MIDI settings.", if name.is_empty() { "this phone" } else { &name })),
                    };
                    ui.label(egui::RichText::new(title).size(20.0).strong());
                    ui.label(egui::RichText::new(body).color(theme::MUTED));
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        match state {
                            State::NeedsPermission => {
                                if kit::button(ui, "Allow", kit::Tone::Primary, false).clicked() {
                                    app.link.request_permissions();
                                }
                            }
                            State::BluetoothOff => {
                                if kit::button(ui, "Turn on", kit::Tone::Primary, false).clicked() {
                                    app.link.request_enable();
                                }
                            }
                            State::Failed(_) => {
                                if kit::button(ui, "Try again", kit::Tone::Primary, false).clicked() {
                                    app.link.restart();
                                }
                            }
                            _ => {}
                        }
                        let howto = if app.play.show_howto { "Hide the steps" } else { "How to connect" };
                        if kit::button(ui, howto, kit::Tone::Normal, false).clicked() {
                            app.play.show_howto = !app.play.show_howto;
                        }
                        if kit::button(ui, "Hide", kit::Tone::Quiet, false).clicked() {
                            app.settings.connect_help_hidden = true;
                            app.save_settings();
                        }
                    });
                    if app.play.show_howto {
                        ui.add_space(6.0);
                        for (host, steps) in HOWTO {
                            ui.label(egui::RichText::new(*host).strong());
                            ui.label(egui::RichText::new(*steps).color(theme::MUTED).size(14.0));
                        }
                    }
                });
        });
    app.play.card_rect = Some(resp.response.rect);
}

const HOWTO: &[(&str, &str)] = &[
    ("OpenRig (Android, Windows, macOS)", "In its Bluetooth MIDI controllers section: Scan, then Use next to this device. No pairing needed."),
    ("macOS", "Audio MIDI Setup > Window > Show MIDI Studio > Bluetooth (the icon): Connect next to this device."),
    ("iPhone / iPad", "In the music app's Bluetooth MIDI page (e.g. GarageBand: Settings > Advanced > Bluetooth MIDI Devices), tap this device."),
    ("Windows", "Settings > Bluetooth & devices > Add device > Bluetooth: pick this device. Apps on Windows' newer MIDI (Windows MIDI Services) see it as a port; older apps need a bridge such as MIDIberry."),
    ("Linux", "bluetoothctl: scan on, pair and connect to it; BlueZ's MIDI plugin adds it as an ALSA MIDI port."),
];
