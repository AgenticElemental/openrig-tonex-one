//! Edit mode: the play canvas (letterboxed to the play area's shape) with selection, drag to
//! move, corner handles to resize, snap to grid; a toolbar (add, undo / redo, snap, pages, menu);
//! an inspector for the selected control, or for the layout and page when nothing is selected.

use super::{draw, kit, play, App, Ask, Screen};
use crate::midi;
use crate::model::*;
use eframe::egui::{self, pos2, vec2, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, StrokeKind, Ui};
use openrig_core::theme;
use std::time::{Duration, Instant};

/// Touch radius of a resize handle, points.
const HANDLE: f32 = 22.0;
const HISTORY_MAX: usize = 80;

#[derive(Clone, Copy, PartialEq)]
enum DragKind {
    Move,
    /// Corner: 0 top-left, 1 top-right, 2 bottom-right, 3 bottom-left.
    Resize(u8),
}

#[derive(Clone, Copy)]
struct Drag {
    id: u32,
    kind: DragKind,
    start: NRect,
}

#[derive(Default)]
pub struct EditState {
    pub selected: Option<u32>,
    drag: Option<Drag>,
    undo: Vec<Layout>,
    redo: Vec<Layout>,
    last: Option<(Instant, &'static str)>,
}

impl EditState {
    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// Remembers `layout` before a change. Changes of one kind within a moment merge into one
    /// undo step (a stepper held down, a run of colour taps).
    pub fn checkpoint(&mut self, layout: &Layout, key: &'static str) {
        let now = Instant::now();
        if self.last.is_some_and(|(t, k)| k == key && now.duration_since(t) < Duration::from_millis(900)) {
            self.last = Some((now, key));
            return;
        }
        self.last = Some((now, key));
        self.undo.push(layout.clone());
        if self.undo.len() > HISTORY_MAX {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    fn undo(&mut self, layout: &mut Layout) -> bool {
        let Some(prev) = self.undo.pop() else { return false };
        self.redo.push(std::mem::replace(layout, prev));
        self.last = None;
        true
    }

    fn redo(&mut self, layout: &mut Layout) -> bool {
        let Some(next) = self.redo.pop() else { return false };
        self.undo.push(std::mem::replace(layout, next));
        self.last = None;
        true
    }
}

/// The play canvas's shape (width / height) for this screen, as play mode will show it.
fn play_aspect(ctx: &egui::Context) -> f32 {
    let c = play::canvas_rect(ctx.screen_rect());
    (c.width() / c.height().max(1.0)).max(0.1)
}

fn to_screen(canvas: Rect, r: &NRect) -> Rect {
    Rect::from_min_size(pos2(canvas.left() + r.x * canvas.width(), canvas.top() + r.y * canvas.height()), vec2(r.w * canvas.width(), r.h * canvas.height()))
}

fn corners(r: Rect) -> [Pos2; 4] {
    [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()]
}

/// Grid steps across and down (cells come out square on screen).
fn grid(layout: &Layout, aspect: f32) -> (f32, f32) {
    let cols = f32::from(layout.grid.max(4));
    let rows = (cols / aspect).round().max(2.0);
    (1.0 / cols, 1.0 / rows)
}

fn snap(v: f32, step: f32) -> f32 {
    (v / step).round() * step
}

pub fn show(app: &mut App, ctx: &egui::Context, now: Instant) {
    let portrait = ctx.screen_rect().height() > ctx.screen_rect().width();
    egui::TopBottomPanel::top("edit-toolbar")
        .exact_height(58.0)
        .frame(egui::Frame::new().fill(theme::PANEL).inner_margin(egui::Margin::symmetric(8, 6)))
        .show(ctx, |ui| toolbar(app, ui, ctx));

    let inspector_frame = egui::Frame::new().fill(theme::PANEL).inner_margin(egui::Margin::symmetric(14, 10));
    if portrait {
        egui::TopBottomPanel::bottom("inspector")
            .exact_height((ctx.screen_rect().height() * 0.44).max(260.0))
            .frame(inspector_frame)
            .show(ctx, |ui| inspector(app, ui));
    } else {
        egui::SidePanel::right("inspector")
            .exact_width((ctx.screen_rect().width() * 0.36).clamp(300.0, 430.0))
            .resizable(false)
            .frame(inspector_frame)
            .show(ctx, |ui| inspector(app, ui));
    }
    egui::CentralPanel::default().frame(egui::Frame::new().fill(theme::BG)).show(ctx, |ui| canvas(app, ui, ctx, now));
}

fn toolbar(app: &mut App, ui: &mut Ui, ctx: &egui::Context) {
    // A phone held upright: short labels, and Snap moves into the ☰ menu.
    let narrow = ui.available_width() < 560.0;
    ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = if narrow { 4.0 } else { 6.0 };
        if kit::button(ui, "Done", kit::Tone::Primary, false).clicked() {
            app.edit.selected = None;
            app.screen = Screen::Play;
        }
        let add = kit::button(ui, if narrow { "+" } else { "+ Add" }, kit::Tone::Normal, false).on_hover_text("Add a control");
        let popup = ui.make_persistent_id("add-menu");
        if add.clicked() {
            ui.memory_mut(|m| m.toggle_popup(popup));
        }
        egui::popup_below_widget(ui, popup, &add, egui::PopupCloseBehavior::CloseOnClick, |ui| {
            ui.set_min_width(200.0);
            for (name, make) in ADDERS {
                if kit::button(ui, name, kit::Tone::Quiet, true).clicked() {
                    let aspect = play_aspect(ctx);
                    add_control(app, *make, aspect);
                }
            }
        });
        let can_undo = !app.edit.undo.is_empty();
        let can_redo = !app.edit.redo.is_empty();
        if openrig_core::icons::icon_button(ui, openrig_core::icons::Icon::Undo, can_undo).on_hover_text("Undo").clicked() && can_undo {
            app.edit.undo(&mut app.layouts[app.active]);
            app.layout_changed();
        }
        if openrig_core::icons::icon_button(ui, openrig_core::icons::Icon::Redo, can_redo).on_hover_text("Redo").clicked() && can_redo {
            app.edit.redo(&mut app.layouts[app.active]);
            app.layout_changed();
        }
        let snap_label = if app.settings.snap { "Snap: on" } else { "Snap: off" };
        if !narrow && kit::button(ui, snap_label, if app.settings.snap { kit::Tone::Normal } else { kit::Tone::Quiet }, false).clicked() {
            app.settings.snap = !app.settings.snap;
            app.save_settings();
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let more = kit::button(ui, "☰", kit::Tone::Normal, false);
            let mp = ui.make_persistent_id("more-menu");
            if more.clicked() {
                ui.memory_mut(|m| m.toggle_popup(mp));
            }
            egui::popup_below_widget(ui, mp, &more, egui::PopupCloseBehavior::CloseOnClick, |ui| {
                ui.set_min_width(210.0);
                if narrow && kit::button(ui, snap_label, kit::Tone::Quiet, true).clicked() {
                    app.settings.snap = !app.settings.snap;
                    app.save_settings();
                }
                for (label, to) in [("Layouts", Some(Screen::Layouts)), ("Settings", Some(Screen::Settings)), ("About", None)] {
                    if kit::button(ui, label, kit::Tone::Quiet, true).clicked() {
                        app.edit.selected = None;
                        match to {
                            Some(s) => app.screen = s,
                            None => app.core_ask = Some(super::CoreAsk::About),
                        }
                    }
                }
            });
            pages_menu(app, ui, narrow);
        });
    });
}

type Maker = fn(&Layout, f32) -> (Kind, NRect, String);

const ADDERS: &[(&str, Maker)] = &[
    ("Pad", |l, a| {
        let cc = free_cc(l, 20);
        (Kind::Pad { mode: PadMode::Momentary, action: PadAction::Cc { channel: 1, cc, on: 127, off: 0 } }, NRect::new(0.0, 0.0, 0.2, (0.2 * a).min(0.45)), format!("CC {cc}"))
    }),
    ("Fader", |l, _| {
        let cc = free_cc(l, 11);
        (Kind::Fader { target: Continuous::Cc { channel: 1, cc, hires: false }, range: Range::new(0, 127), spring: Spring::Off }, NRect::new(0.0, 0.0, 0.1, 0.6), "Fader".into())
    }),
    ("Knob", |l, a| {
        let cc = free_cc(l, 70);
        (Kind::Knob { target: Continuous::Cc { channel: 1, cc, hires: false }, range: Range::new(0, 127) }, NRect::new(0.0, 0.0, 0.16, (0.16 * a * 1.15).min(0.5)), "Knob".into())
    }),
    ("XY pad", |l, a| {
        let x = free_cc(l, 1);
        let y = free_cc(l, 74);
        (
            Kind::Xy { x: Continuous::Cc { channel: 1, cc: x, hires: false }, x_range: Range::new(0, 127), y: Continuous::Cc { channel: 1, cc: y, hires: false }, y_range: Range::new(0, 127), spring: Spring::Off },
            NRect::new(0.0, 0.0, 0.34, (0.34 * a).min(0.7)),
            "XY".into(),
        )
    }),
    ("Text", |_, _| (Kind::Text { size: TextSize::Medium, filled: true }, NRect::new(0.0, 0.0, 0.3, 0.12), "Text".into())),
    ("Tilt", |l, a| {
        let cc = free_cc(l, 11);
        (
            Kind::Tilt { axis: TiltAxis::Pitch, target: Continuous::Cc { channel: 1, cc, hires: false }, range: Range::new(0, 127), span_deg: 50.0 },
            NRect::new(0.0, 0.0, 0.26, (0.16 * a).clamp(0.16, 0.4)),
            "Tilt".into(),
        )
    }),
];

/// The first CC from `from` up that nothing in the layout sends yet.
fn free_cc(l: &Layout, from: u8) -> u8 {
    let used: std::collections::HashSet<u8> = l
        .controls()
        .flat_map(|c| match &c.kind {
            Kind::Pad { action: PadAction::Cc { cc, .. }, .. } => vec![*cc],
            Kind::Fader { target: Continuous::Cc { cc, .. }, .. } | Kind::Knob { target: Continuous::Cc { cc, .. }, .. } | Kind::Tilt { target: Continuous::Cc { cc, .. }, .. } => vec![*cc],
            Kind::Xy { x, y, .. } => [x, y].iter().filter_map(|t| if let Continuous::Cc { cc, .. } = t { Some(*cc) } else { None }).collect(),
            _ => vec![],
        })
        .collect();
    (from..120).chain(0..from).find(|c| !used.contains(c)).unwrap_or(from)
}

/// Where a new control of size `w x h` fits on the page without covering another (scanning the
/// grid), or the middle.
fn free_spot(page: &Page, w: f32, h: f32, step: (f32, f32)) -> (f32, f32) {
    let overlaps = |x: f32, y: f32| page.controls.iter().any(|c| x < c.rect.x + c.rect.w && x + w > c.rect.x && y < c.rect.y + c.rect.h && y + h > c.rect.y);
    let mut y = step.1;
    while y + h <= 1.0 - step.1 * 0.5 {
        let mut x = step.0;
        while x + w <= 1.0 - step.0 * 0.5 {
            if !overlaps(x, y) {
                return (x, y);
            }
            x += step.0;
        }
        y += step.1;
    }
    ((1.0 - w) / 2.0, (1.0 - h) / 2.0)
}

fn add_control(app: &mut App, make: Maker, aspect: f32) {
    let page_i = app.page;
    let l = &app.layouts[app.active];
    app.edit.checkpoint(l, "add");
    let (kind, mut rect, label) = make(l, aspect);
    let step = grid(l, aspect);
    // Sizes snap to the grid too.
    rect.w = snap(rect.w, step.0).max(step.0);
    rect.h = snap(rect.h, step.1).max(step.1);
    let (x, y) = free_spot(&l.pages[page_i], rect.w, rect.h, step);
    rect.x = x;
    rect.y = y;
    let id = l.next_control_id();
    let n = l.controls().count();
    let color = palette::ALL[n % palette::ALL.len()].0;
    let layout = &mut app.layouts[app.active];
    layout.pages[page_i].controls.push(Control { id, rect: rect.clamped(), label, color, kind });
    app.edit.selected = Some(id);
    app.layout_changed();
}

fn pages_menu(app: &mut App, ui: &mut Ui, narrow: bool) {
    let n = app.layout().pages.len();
    let label = if narrow { format!("{}/{n} ▾", app.page + 1) } else { format!("Page {}/{n} ▾", app.page + 1) };
    let b = kit::button(ui, &label, kit::Tone::Normal, false);
    let id = ui.make_persistent_id("pages-menu");
    if b.clicked() {
        ui.memory_mut(|m| m.toggle_popup(id));
    }
    egui::popup_below_widget(ui, id, &b, egui::PopupCloseBehavior::CloseOnClick, |ui| {
        ui.set_min_width(230.0);
        for i in 0..n {
            let name = app.layout().pages[i].name.clone();
            let text = if name.is_empty() { format!("Page {}", i + 1) } else { format!("{} · {name}", i + 1) };
            let tone = if i == app.page { kit::Tone::Normal } else { kit::Tone::Quiet };
            if kit::button(ui, &text, tone, true).clicked() {
                app.page = i;
                app.edit.selected = None;
            }
        }
        ui.separator();
        if kit::button(ui, "+ New page", kit::Tone::Quiet, true).clicked() {
            app.edit.checkpoint(&app.layouts[app.active], "page");
            app.layouts[app.active].pages.push(Page { name: String::new(), controls: Vec::new() });
            app.page = app.layouts[app.active].pages.len() - 1;
            app.edit.selected = None;
            app.layout_changed();
        }
        if kit::button(ui, "Duplicate this page", kit::Tone::Quiet, true).clicked() {
            app.edit.checkpoint(&app.layouts[app.active], "page");
            let l = &mut app.layouts[app.active];
            let mut copy = l.pages[app.page].clone();
            for (c, id) in copy.controls.iter_mut().zip(l.next_control_id()..) {
                c.id = id;
            }
            l.pages.insert(app.page + 1, copy);
            app.page += 1;
            app.layout_changed();
        }
        if kit::button(ui, "Rename this page", kit::Tone::Quiet, true).clicked() {
            let cur = app.layout().pages[app.page].name.clone();
            app.ask(Ask::PageName(app.page), "Page name", &cur, "e.g. Verse, Solo");
        }
        if n > 1 {
            if app.page > 0 && kit::button(ui, "Move page left", kit::Tone::Quiet, true).clicked() {
                app.edit.checkpoint(&app.layouts[app.active], "page");
                app.layouts[app.active].pages.swap(app.page, app.page - 1);
                app.page -= 1;
                app.layout_changed();
            }
            if app.page + 1 < n && kit::button(ui, "Move page right", kit::Tone::Quiet, true).clicked() {
                app.edit.checkpoint(&app.layouts[app.active], "page");
                app.layouts[app.active].pages.swap(app.page, app.page + 1);
                app.page += 1;
                app.layout_changed();
            }
            if kit::button(ui, "Delete this page", kit::Tone::Danger, true).clicked() {
                app.edit.checkpoint(&app.layouts[app.active], "page");
                app.layouts[app.active].pages.remove(app.page);
                app.page = app.page.saturating_sub(1);
                app.edit.selected = None;
                app.layout_changed();
            }
        }
    });
}

fn canvas(app: &mut App, ui: &mut Ui, ctx: &egui::Context, now: Instant) {
    let avail = ui.max_rect().shrink(14.0);
    let aspect = play_aspect(ctx);
    let (w, h) = if avail.width() / avail.height() > aspect { (avail.height() * aspect, avail.height()) } else { (avail.width(), avail.width() / aspect) };
    let canvas = Rect::from_center_size(avail.center(), vec2(w, h));
    let p = ui.painter().clone();
    p.rect(canvas.expand(4.0), CornerRadius::same(10), theme::PANEL, kit::line(1.0, theme::LINE), StrokeKind::Outside);
    let step = grid(app.layout(), aspect);
    if app.settings.snap {
        let (cols, rows) = ((1.0 / step.0).round() as i32, (1.0 / step.1).round() as i32);
        for i in 1..cols {
            for j in 1..rows {
                p.circle_filled(pos2(canvas.left() + canvas.width() * i as f32 * step.0, canvas.top() + canvas.height() * j as f32 * step.1), 1.0, theme::LINE);
            }
        }
    }

    let resp = ui.interact(canvas.expand(HANDLE), ui.id().with("edit-canvas"), Sense::click_and_drag());
    let to_norm = |pt: Pos2| ((pt.x - canvas.left()) / canvas.width(), (pt.y - canvas.top()) / canvas.height());
    let page_i = app.page;

    // Start of a drag: a handle of the selection, else a control (selecting it), else nothing.
    if resp.drag_started() {
        if let Some(origin) = ctx.input(|i| i.pointer.press_origin()) {
            let layout = app.layout();
            let mut drag = None;
            if let Some(sel) = app.edit.selected.and_then(|id| layout.pages[page_i].controls.iter().find(|c| c.id == id)) {
                let r = to_screen(canvas, &sel.rect);
                if let Some(k) = corners(r).iter().position(|c| c.distance(origin) <= HANDLE) {
                    drag = Some(Drag { id: sel.id, kind: DragKind::Resize(k as u8), start: sel.rect });
                }
            }
            if drag.is_none() {
                let (x, y) = to_norm(origin);
                if let Some(c) = layout.pages[page_i].controls.iter().rev().find(|c| c.rect.contains(x, y)) {
                    drag = Some(Drag { id: c.id, kind: DragKind::Move, start: c.rect });
                }
            }
            if let Some(d) = drag {
                app.edit.selected = Some(d.id);
                app.edit.checkpoint(&app.layouts[app.active], "drag");
                app.edit.last = None;
            }
            app.edit.drag = drag;
        }
    }
    if let (Some(d), true) = (app.edit.drag, resp.dragged()) {
        if let (Some(origin), Some(now_pt)) = (ctx.input(|i| i.pointer.press_origin()), resp.interact_pointer_pos()) {
            let (dx, dy) = ((now_pt.x - origin.x) / canvas.width(), (now_pt.y - origin.y) / canvas.height());
            let snap_on = app.settings.snap;
            let s = |v: f32, st: f32| if snap_on { snap(v, st) } else { v };
            let r0 = d.start;
            let mut r = r0;
            match d.kind {
                DragKind::Move => {
                    r.x = s(r0.x + dx, step.0).clamp(0.0, 1.0 - r0.w);
                    r.y = s(r0.y + dy, step.1).clamp(0.0, 1.0 - r0.h);
                }
                DragKind::Resize(k) => {
                    let (mut l, mut t, mut rr, mut b) = (r0.x, r0.y, r0.x + r0.w, r0.y + r0.h);
                    let minw = MIN_SIZE.max(if snap_on { step.0 } else { 0.0 });
                    let minh = MIN_SIZE.max(if snap_on { step.1 } else { 0.0 });
                    match k {
                        0 => {
                            l = s(l + dx, step.0).clamp(0.0, rr - minw);
                            t = s(t + dy, step.1).clamp(0.0, b - minh);
                        }
                        1 => {
                            rr = s(rr + dx, step.0).clamp(l + minw, 1.0);
                            t = s(t + dy, step.1).clamp(0.0, b - minh);
                        }
                        2 => {
                            rr = s(rr + dx, step.0).clamp(l + minw, 1.0);
                            b = s(b + dy, step.1).clamp(t + minh, 1.0);
                        }
                        _ => {
                            l = s(l + dx, step.0).clamp(0.0, rr - minw);
                            b = s(b + dy, step.1).clamp(t + minh, 1.0);
                        }
                    }
                    r = NRect::new(l, t, rr - l, b - t);
                }
            }
            if let Some(c) = app.layouts[app.active].find_mut(d.id) {
                c.rect = r;
            }
        }
    }
    if resp.drag_stopped() && app.edit.drag.take().is_some() {
        app.layout_changed();
    }
    if resp.clicked() {
        if let Some(pt) = resp.interact_pointer_pos() {
            let (x, y) = to_norm(pt);
            app.edit.selected = app.layout().pages[page_i].controls.iter().rev().find(|c| c.rect.contains(x, y)).map(|c| c.id);
        }
    }

    let layout = &app.layouts[app.active];
    let opts = draw::Opts { show_midi: app.settings.show_midi, now, mini: false };
    for c in &layout.pages[page_i].controls {
        let r = to_screen(canvas, &c.rect);
        draw::control(&p, r.shrink(2.0), c, &app.engine.state(c.id), opts);
    }
    if layout.pages[page_i].controls.is_empty() {
        p.text(canvas.center(), Align2::CENTER_CENTER, "Tap + Add to put a control here", FontId::proportional(18.0), theme::MUTED);
    }
    if let Some(sel) = app.edit.selected.and_then(|id| layout.pages[page_i].controls.iter().find(|c| c.id == id)) {
        let r = to_screen(canvas, &sel.rect);
        p.rect_stroke(r.expand(1.0), CornerRadius::same(6), kit::line(2.0, Color32::WHITE), StrokeKind::Outside);
        for c in corners(r) {
            p.circle(c, 9.0, theme::CYAN, kit::line(2.0, theme::BG));
        }
        let tag = format!("{} · {}×{}", sel.kind.name(), (sel.rect.w / step.0).round(), (sel.rect.h / step.1).round());
        let at = pos2(r.left(), (r.top() - 8.0).max(canvas.top() + 12.0));
        let g = p.layout_no_wrap(tag, FontId::proportional(12.0), theme::BG);
        let bg = Rect::from_min_size(at - vec2(0.0, g.size().y + 4.0), g.size() + vec2(10.0, 4.0));
        p.rect_filled(bg, CornerRadius::same(4), Color32::WHITE);
        p.galley(bg.min + vec2(5.0, 2.0), g, theme::BG);
    }
}

// --- Inspector ---------------------------------------------------------------------------------

fn inspector(app: &mut App, ui: &mut Ui) {
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let sel = app.edit.selected.and_then(|id| app.layout().find(id).map(|(_, c)| c.clone()));
        match sel {
            Some(c) => control_inspector(app, ui, c),
            None => layout_inspector(app, ui),
        }
        ui.add_space(20.0);
    });
}

fn layout_inspector(app: &mut App, ui: &mut Ui) {
    kit::heading(ui, "Layout");
    let name = app.layout().name.clone();
    if kit::button(ui, &format!("✏ {name}"), kit::Tone::Normal, true).on_hover_text("Rename").clicked() {
        let id = app.layout().id.clone();
        app.ask(Ask::RenameLayout(id), "Layout name", &name, "e.g. Live set");
    }
    let mut o = app.layout().orientation;
    if kit::segmented(ui, &mut o, &[(Orientation::Landscape, "Landscape"), (Orientation::Portrait, "Portrait")]) {
        app.edit.checkpoint(&app.layouts[app.active], "orientation");
        app.layouts[app.active].orientation = o;
        app.layout_changed();
    }
    let mut g = i32::from(app.layout().grid);
    kit::row(ui, "Grid", |ui| {
        if kit::stepper(ui, "grid", &mut g, 6, 48, |v| format!("{v} columns")) {
            app.edit.checkpoint(&app.layouts[app.active], "grid");
            app.layouts[app.active].grid = g as u8;
            app.layout_changed();
        }
    });
    kit::heading(ui, "Page");
    let pname = app.layout().pages[app.page].name.clone();
    let shown = if pname.is_empty() { format!("Page {} (no name)", app.page + 1) } else { pname.clone() };
    if kit::button(ui, &format!("✏ {shown}"), kit::Tone::Normal, true).clicked() {
        app.ask(Ask::PageName(app.page), "Page name", &pname, "e.g. Verse, Solo");
    }
    ui.add_space(8.0);
    ui.label(egui::RichText::new("Tap a control to set it up. Drag it to move it; drag its corners to resize. + Add puts a new one in the first free spot. Pages: the Page menu above.").color(theme::MUTED));
}

fn control_inspector(app: &mut App, ui: &mut Ui, original: Control) {
    let mut c = original.clone();
    let mut action: Option<&'static str> = None;
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(c.kind.name()).size(20.0).strong());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if kit::button(ui, "Delete", kit::Tone::Danger, false).clicked() {
                action = Some("delete");
            }
            if kit::button(ui, "Copy", kit::Tone::Normal, false).clicked() {
                action = Some("copy");
            }
        });
    });
    ui.horizontal(|ui| {
        if kit::button(ui, "To front", kit::Tone::Quiet, false).clicked() {
            action = Some("front");
        }
        if kit::button(ui, "To back", kit::Tone::Quiet, false).clicked() {
            action = Some("back");
        }
    });
    kit::heading(ui, "Label");
    let shown = if c.label.is_empty() { "(no label)".to_string() } else { c.label.clone() };
    if kit::button(ui, &format!("✏ {shown}"), kit::Tone::Normal, true).clicked() {
        app.ask(Ask::ControlLabel(c.id), "Label", &c.label, "Shown on the control");
    }
    kit::heading(ui, "Colour");
    kit::palette(ui, &mut c.color);

    let id = c.id;
    match &mut c.kind {
        Kind::Pad { mode, action: pa } => pad_ui(ui, id, mode, pa, app.layout().pages.len()),
        Kind::Fader { target, range, spring } => {
            continuous_ui(ui, (id, "f"), "Sends", target, range);
            kit::heading(ui, "On release");
            kit::segmented(ui, spring, &[(Spring::Off, "Stays"), (Spring::ToMin, "Back to start"), (Spring::ToCenter, "Back to middle")]);
        }
        Kind::Knob { target, range } => {
            continuous_ui(ui, (id, "k"), "Sends", target, range);
            ui.label(egui::RichText::new("Turn it by dragging up and down.").color(theme::MUTED));
        }
        Kind::Xy { x, x_range, y, y_range, spring } => {
            continuous_ui(ui, (id, "x"), "Across (X) sends", x, x_range);
            continuous_ui(ui, (id, "y"), "Up / down (Y) sends", y, y_range);
            kit::heading(ui, "On release");
            kit::segmented(ui, spring, &[(Spring::Off, "Stays"), (Spring::ToMin, "Back to corner"), (Spring::ToCenter, "Back to middle")]);
        }
        Kind::Text { size, filled } => {
            kit::heading(ui, "Text size");
            kit::segmented(ui, size, &[(TextSize::Small, "Small"), (TextSize::Medium, "Medium"), (TextSize::Large, "Large")]);
            kit::switch(ui, filled, "Coloured box", "Off: just the text, in the colour");
        }
        Kind::Tilt { axis, target, range, span_deg } => {
            kit::heading(ui, "Tilt");
            kit::segmented(ui, axis, &[(TiltAxis::Pitch, "Tip forward / back"), (TiltAxis::Roll, "Tip left / right")]);
            let mut span = span_deg.round() as i32;
            kit::row(ui, "Full travel", |ui| {
                if kit::stepper(ui, (id, "span"), &mut span, 10, 180, |v| format!("{v}°")) {
                    *span_deg = span as f32;
                }
            });
            ui.label(egui::RichText::new("In play mode: tap it to switch it on (the angle then is the middle), hold it to re-centre.").color(theme::MUTED));
            continuous_ui(ui, (id, "t"), "Sends", target, range);
        }
    }

    match action {
        Some("delete") => {
            app.edit.checkpoint(&app.layouts[app.active], "delete");
            for p in &mut app.layouts[app.active].pages {
                p.controls.retain(|x| x.id != id);
            }
            app.edit.selected = None;
            app.layout_changed();
            return;
        }
        Some("copy") => {
            app.edit.checkpoint(&app.layouts[app.active], "copy");
            let l = &mut app.layouts[app.active];
            let mut copy = c.clone();
            copy.id = l.next_control_id();
            let off = 1.0 / f32::from(l.grid.max(4));
            copy.rect.x = if copy.rect.x + copy.rect.w * 2.0 <= 1.0 { copy.rect.x + copy.rect.w } else { copy.rect.x + off };
            copy.rect.y += if copy.rect.x == c.rect.x + off { off } else { 0.0 };
            copy.rect = copy.rect.clamped();
            if let Some(page) = l.pages.iter_mut().find(|p| p.controls.iter().any(|x| x.id == id)) {
                page.controls.push(copy.clone());
            }
            app.edit.selected = Some(copy.id);
            app.layout_changed();
            return;
        }
        Some(dir @ ("front" | "back")) => {
            app.edit.checkpoint(&app.layouts[app.active], "order");
            if let Some(page) = app.layouts[app.active].pages.iter_mut().find(|p| p.controls.iter().any(|x| x.id == id)) {
                if let Some(i) = page.controls.iter().position(|x| x.id == id) {
                    let ctl = page.controls.remove(i);
                    if dir == "front" {
                        page.controls.push(ctl);
                    } else {
                        page.controls.insert(0, ctl);
                    }
                }
            }
            app.layout_changed();
            return;
        }
        _ => {}
    }
    if c != original {
        app.edit.checkpoint(&app.layouts[app.active], "inspector");
        if let Some(slot) = app.layouts[app.active].find_mut(id) {
            *slot = c;
        }
        app.layout_changed();
    }
}

#[derive(Clone, Copy, PartialEq)]
enum PadSend {
    Cc,
    Note,
    Program,
    Page,
    Nothing,
}

fn pad_ui(ui: &mut Ui, id: u32, mode: &mut PadMode, a: &mut PadAction, pages: usize) {
    kit::heading(ui, "Sends");
    let mut kind = match a {
        PadAction::Cc { .. } => PadSend::Cc,
        PadAction::Note { .. } => PadSend::Note,
        PadAction::Program { .. } => PadSend::Program,
        PadAction::Page { .. } => PadSend::Page,
        PadAction::Nothing => PadSend::Nothing,
    };
    let channel = match *a {
        PadAction::Cc { channel, .. } | PadAction::Note { channel, .. } | PadAction::Program { channel, .. } => channel,
        _ => 1,
    };
    if kit::segmented(ui, &mut kind, &[(PadSend::Cc, "CC"), (PadSend::Note, "Note"), (PadSend::Program, "Program"), (PadSend::Page, "Page"), (PadSend::Nothing, "None")]) {
        *a = match kind {
            PadSend::Cc => PadAction::Cc { channel, cc: 20, on: 127, off: 0 },
            PadSend::Note => PadAction::Note { channel, note: 60, velocity: 100 },
            PadSend::Program => PadAction::Program { channel, program: 0, bank: None },
            PadSend::Page => PadAction::Page { target: PageTarget::Next },
            PadSend::Nothing => PadAction::Nothing,
        };
    }
    match a {
        PadAction::Cc { channel, cc, on, off } => {
            channel_row(ui, (id, "ch"), channel);
            kit::row(ui, "Controller", |ui| {
                kit::stepper_u8(ui, (id, "cc"), cc, 0, 127, |v| match midi::cc_name(v) {
                    Some(n) => format!("{v} · {n}"),
                    None => format!("{v}"),
                });
            });
            kit::row(ui, "On value", |ui| {
                kit::stepper_u8(ui, (id, "on"), on, 0, 127, |v| v.to_string());
            });
            kit::row(ui, "Off value", |ui| {
                kit::stepper_u8(ui, (id, "off"), off, 0, 127, |v| v.to_string());
            });
        }
        PadAction::Note { channel, note, velocity } => {
            channel_row(ui, (id, "ch"), channel);
            kit::row(ui, "Note", |ui| {
                kit::stepper_u8(ui, (id, "note"), note, 0, 127, midi::note_name);
            });
            kit::row(ui, "Velocity", |ui| {
                kit::stepper_u8(ui, (id, "vel"), velocity, 1, 127, |v| v.to_string());
            });
        }
        PadAction::Program { channel, program, bank } => {
            channel_row(ui, (id, "ch"), channel);
            kit::row(ui, "Program", |ui| {
                kit::stepper_u8(ui, (id, "pc"), program, 0, 127, |v| format!("{}", u16::from(v) + 1));
            });
            let mut with_bank = bank.is_some();
            if kit::switch(ui, &mut with_bank, "Bank select first", "Sends CC 0 / CC 32 before the program") {
                *bank = with_bank.then_some(0);
            }
            if let Some(b) = bank {
                let mut v = i32::from(*b);
                kit::row(ui, "Bank", |ui| {
                    if kit::stepper(ui, (id, "bank"), &mut v, 0, 16383, |x| x.to_string()) {
                        *b = v as u16;
                    }
                });
            }
            ui.label(egui::RichText::new("Lights while it's the host's program.").color(theme::MUTED));
        }
        PadAction::Page { target } => {
            let mut which = match target {
                PageTarget::Next => 0,
                PageTarget::Previous => 1,
                PageTarget::Page { .. } => 2,
            };
            if kit::segmented(ui, &mut which, &[(0, "Next"), (1, "Previous"), (2, "Page…")]) {
                *target = match which {
                    0 => PageTarget::Next,
                    1 => PageTarget::Previous,
                    _ => PageTarget::Page { index: 0 },
                };
            }
            if let PageTarget::Page { index } = target {
                let mut v = *index as i32 + 1;
                kit::row(ui, "Page", |ui| {
                    if kit::stepper(ui, (id, "page"), &mut v, 1, pages.max(1) as i32, |x| x.to_string()) {
                        *index = (v - 1) as usize;
                    }
                });
            }
        }
        PadAction::Nothing => {
            ui.label(egui::RichText::new("Sends nothing: a light only.").color(theme::MUTED));
        }
    }
    if matches!(a, PadAction::Cc { .. } | PadAction::Note { .. } | PadAction::Nothing) {
        kit::heading(ui, "Behaviour");
        kit::segmented(ui, mode, &[(PadMode::Momentary, "Momentary"), (PadMode::Toggle, "Toggle")]);
        let hint = if *mode == PadMode::Momentary { "On while held, off on release." } else { "Each press switches it on or off." };
        ui.label(egui::RichText::new(hint).color(theme::MUTED));
    }
    ui.label(egui::RichText::new("The host can light it by sending the same message back.").color(theme::MUTED).size(13.0));
}

fn channel_row(ui: &mut Ui, id: impl std::hash::Hash, channel: &mut u8) {
    kit::row(ui, "Channel", |ui| {
        kit::stepper_u8(ui, id, channel, 1, 16, |v| v.to_string());
    });
}

#[derive(Clone, Copy, PartialEq)]
enum ContSend {
    Cc,
    PitchBend,
    Pressure,
}

fn continuous_ui(ui: &mut Ui, id: impl std::hash::Hash + Copy, title: &str, t: &mut Continuous, range: &mut Range) {
    kit::heading(ui, title);
    let mut kind = match t {
        Continuous::Cc { .. } => ContSend::Cc,
        Continuous::PitchBend { .. } => ContSend::PitchBend,
        Continuous::Pressure { .. } => ContSend::Pressure,
    };
    let channel = t.channel();
    let before = *t;
    if kit::segmented(ui, &mut kind, &[(ContSend::Cc, "CC"), (ContSend::PitchBend, "Pitch bend"), (ContSend::Pressure, "Pressure")]) {
        *t = match kind {
            ContSend::Cc => Continuous::Cc { channel, cc: 11, hires: false },
            ContSend::PitchBend => Continuous::PitchBend { channel },
            ContSend::Pressure => Continuous::Pressure { channel },
        };
    }
    match t {
        Continuous::Cc { channel, cc, hires } => {
            channel_row(ui, (id, "ch"), channel);
            kit::row(ui, "Controller", |ui| {
                kit::stepper_u8(ui, (id, "cc"), cc, 0, 127, |v| match midi::cc_name(v) {
                    Some(n) => format!("{v} · {n}"),
                    None => format!("{v}"),
                });
            });
            if *cc < 32 {
                kit::switch(ui, hires, "14-bit (fine)", &format!("MSB on CC {cc}, LSB on CC {}: 16384 steps for hosts that read it", *cc + 32));
            } else {
                *hires = false;
            }
        }
        Continuous::PitchBend { channel } | Continuous::Pressure { channel } => channel_row(ui, (id, "ch"), channel),
    }
    // A new kind or resolution: the range becomes the whole of it.
    if t.max_raw() != before.max_raw() || std::mem::discriminant(t) != std::mem::discriminant(&before) {
        *range = Range::full(t);
    }
    let max = i32::from(t.max_raw());
    let (mut lo, mut hi) = (i32::from(range.min), i32::from(range.max));
    kit::row(ui, "From", |ui| {
        if kit::stepper(ui, (id, "min"), &mut lo, 0, max, |v| v.to_string()) {
            range.min = lo as u16;
        }
    });
    kit::row(ui, "To", |ui| {
        if kit::stepper(ui, (id, "max"), &mut hi, 0, max, |v| v.to_string()) {
            range.max = hi as u16;
        }
    });
    if kit::button(ui, "⇅ Reverse", kit::Tone::Quiet, false).clicked() {
        std::mem::swap(&mut range.min, &mut range.max);
    }
}
