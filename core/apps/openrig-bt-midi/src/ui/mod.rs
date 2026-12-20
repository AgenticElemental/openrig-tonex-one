//! The app: screens, the frame loop, and what ties the layout, the engine and the Bluetooth link
//! together.
//!
//! Screens: Play (the controller, full screen), Edit (the same canvas with handles and an
//! inspector), Layouts (with templates, import and export), Settings. Play is what opens. The app
//! is a [`RigModule`] in openrig-core's shell: core runs it on Android (`run_app_android`) and in
//! the desktop preview, and gives it About & Support, the updater, Back, insets and the Android
//! window calls.

mod draw;
mod edit;
mod kit;
mod play;
mod screens;

use crate::engine::{Engine, Out};
use crate::link::Link;
use crate::model::{Layout, LayoutFile, Orientation};
use crate::store::{Settings, Store};
use eframe::egui;
use openrig_core::files::{self, FileKind, FileOutcome, FileRequest};
use openrig_core::meta::{AppMeta, CreditEntry};
use openrig_core::platform::{self, motion, prompt, window};
use openrig_core::shell::{CoreShell, RigModule};
use openrig_core::updater::UpdateStatus;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub use edit::EditState;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Play,
    Edit,
    Layouts,
    Templates,
    Settings,
}

/// What a screen asked core's shell for this frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoreAsk {
    /// The updater window.
    Updates,
    /// About & Support.
    About,
}

/// What a pending text prompt is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ask {
    ControlLabel(u32),
    PageName(usize),
    RenameLayout(String),
    /// The Bluetooth name hosts list this device under.
    DeviceName,
}

impl Ask {
    /// The prompt's tag (`platform::prompt`).
    fn tag(&self) -> String {
        match self {
            Ask::ControlLabel(id) => format!("label:{id}"),
            Ask::PageName(i) => format!("page:{i}"),
            Ask::RenameLayout(id) => format!("rename:{id}"),
            Ask::DeviceName => "device-name".into(),
        }
    }

    fn from_tag(tag: &str) -> Option<Ask> {
        if let Some(n) = tag.strip_prefix("label:") {
            n.parse().ok().map(Ask::ControlLabel)
        } else if let Some(n) = tag.strip_prefix("page:") {
            n.parse().ok().map(Ask::PageName)
        } else if tag == "device-name" {
            Some(Ask::DeviceName)
        } else {
            tag.strip_prefix("rename:").map(|s| Ask::RenameLayout(s.to_string()))
        }
    }
}

/// A text prompt drawn by egui (where there's no native one: the desktop preview).
struct InlineAsk {
    ask: Ask,
    title: String,
    text: String,
}

pub struct App {
    store: Store,
    settings: Settings,
    layouts: Vec<Layout>,
    active: usize,
    engine: Engine,
    link: Link,
    page: usize,
    screen: Screen,
    edit: EditState,
    play: play::PlayState,
    /// For core's shell after this frame's screens.
    core_ask: Option<CoreAsk>,
    /// "Update v…" for the status bar, when core's updater found one.
    update_label: Option<String>,
    /// The layout file waiting for the save dialog's answer.
    export_json: Option<String>,
    toast: Option<(String, Instant)>,
    inline_ask: Option<InlineAsk>,
    confirm_delete: Option<String>,
    /// What the system was last told (so it's told only on change).
    applied: Applied,
    tilt_on: bool,
    tilt_seen: u64,
    /// The active layout changed and isn't saved yet.
    layout_dirty: Option<Instant>,
    focused: bool,
    /// Keep repainting until then (system bars moving).
    settle: Option<Instant>,
}

#[derive(Default, PartialEq)]
struct Applied {
    orientation: Option<Orientation>,
    play_mode: Option<bool>,
}

fn waker(ctx: &egui::Context) -> impl Fn() + Send + Sync + 'static {
    let ctx = ctx.clone();
    move || ctx.request_repaint()
}

/// The 128 px launcher icon, RGBA.
const ICON_RGBA: &[u8] = include_bytes!("../../android/icon-128.rgba");

impl RigModule for App {
    fn meta() -> AppMeta {
        let mut m = AppMeta::generic(env!("CARGO_PKG_VERSION"));
        m.product_name = "OpenRig BT Midi".into();
        m.target_subtitle = "BT Midi".into();
        m.github_repo = crate::UPDATE_REPO.into();
        m.exe_prefix = "OpenRig-BT-Midi-v".into();
        m.user_agent = format!("OpenRig-BT-Midi/{} (+https://askit.fun)", crate::version());
        m.single_instance_mutex = "Local\\OpenRigBtMidi_SingleInstance_v1".into();
        m.window_title_match = "OpenRig BT Midi".into();
        m.data_dir_name = "openrig-bt-midi".into();
        m.window_state_file = "bt_midi_window_state.json".into();
        m.min_window_size = [360.0, 360.0];
        m.default_window_size = [892.0, 412.0];
        m.credits = vec![
            CreditEntry::new("egui / eframe", "https://github.com/emilk/egui", "The interface (MIT / Apache-2.0)"),
            CreditEntry::new("BLE-MIDI 1.0", "https://midi.org/midi-over-bluetooth-low-energy-ble-midi", "The MIDI Association's Bluetooth LE MIDI specification"),
        ];
        m.credits_footer = "OpenRig BT Midi by askit.fun: free and open source (MIT). No account, no analytics: layouts stay on this device unless you export them; the app goes online only to check GitHub for updates and when you open a link.".into();
        m
    }

    fn icon() -> Option<egui::IconData> {
        Some(egui::IconData { rgba: ICON_RGBA.to_vec(), width: 128, height: 128 })
    }

    fn init(cc: &eframe::CreationContext<'_>, shell: &mut CoreShell) -> Self {
        log::info!("OpenRig BT Midi {}", crate::build_label());
        App::new(cc, shell.meta.data_dir())
    }

    fn update(&mut self, ctx: &egui::Context, shell: &mut CoreShell) {
        self.update_label = match shell.updater.status() {
            UpdateStatus::Available(info) => {
                #[cfg(target_os = "android")]
                let v = shell.updater.status_label(&info);
                #[cfg(not(target_os = "android"))]
                let v = format!("v{}", info.tag.trim_start_matches(['v', 'V']));
                Some(format!("Update {v}"))
            }
            _ => None,
        };
        self.frame(ctx);
        match self.core_ask.take() {
            Some(CoreAsk::Updates) => shell.open_updater(ctx),
            Some(CoreAsk::About) => shell.open_support(ctx),
            None => {}
        }
    }

    /// Back steps back inside the app (a dialog, the selection, a screen); on the controller it's
    /// unused, and core sends the app to the background (Bluetooth stays up).
    fn on_back(&mut self, _ctx: &egui::Context, _shell: &mut CoreShell) -> bool {
        let used = self.screen != Screen::Play || self.inline_ask.is_some() || self.confirm_delete.is_some();
        if used {
            self.back();
        }
        used
    }

    fn on_exit(&mut self, _shell: &mut CoreShell) {
        let outs = self.engine.release_all(&self.layouts[self.active], Instant::now());
        self.run(outs);
        if self.layout_dirty.take().is_some() {
            self.store.save_layout(&self.layouts[self.active]);
        }
        self.store.flush(Duration::from_millis(400));
    }
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, data_dir: PathBuf) -> Self {
        let ctx = cc.egui_ctx.clone();
        kit::style(&ctx);
        let (store, mut settings, mut layouts) = Store::open(data_dir);
        if layouts.is_empty() {
            // First start: the default footswitch, plus a few templates to try.
            for t in crate::templates::ALL.iter().take(3) {
                layouts.push((t.build)());
            }
            for l in &layouts {
                store.save_layout(l);
            }
            settings.active = layouts[0].id.clone();
        }
        let active = layouts.iter().position(|l| l.id == settings.active).unwrap_or(0);
        settings.active = layouts[active].id.clone();
        settings.order = layouts.iter().map(|l| l.id.clone()).collect();
        store.save_settings(&settings);
        let engine = Engine::new(&layouts[active]);
        let link = Link::start(waker(&ctx), settings.low_latency);
        App {
            store,
            settings,
            layouts,
            active,
            engine,
            link,
            page: 0,
            screen: Screen::Play,
            edit: EditState::default(),
            play: play::PlayState::default(),
            core_ask: None,
            update_label: None,
            export_json: None,
            toast: None,
            inline_ask: None,
            confirm_delete: None,
            applied: Applied::default(),
            tilt_on: false,
            tilt_seen: 0,
            layout_dirty: None,
            focused: true,
            settle: None,
        }
    }

    fn layout(&self) -> &Layout {
        &self.layouts[self.active]
    }

    pub fn toast(&mut self, text: impl Into<String>) {
        self.toast = Some((text.into(), Instant::now()));
    }

    /// Does what the engine asked: send, buzz, change page.
    fn run(&mut self, outs: Vec<Out>) {
        let mut buzz = false;
        for o in outs {
            match o {
                Out::Send { msg, coalesce } => self.link.send(&msg, coalesce),
                Out::Haptic => buzz = true,
                Out::Page(p) => self.set_page(p),
            }
        }
        // After the MIDI is out: the buzz never delays a message.
        if buzz && self.settings.haptics {
            platform::haptic(platform::Haptic::Tick);
        }
    }

    fn set_page(&mut self, p: usize) {
        let p = p.min(self.layout().pages.len().saturating_sub(1));
        if p != self.page {
            let now = Instant::now();
            let outs = self.engine.release_all(&self.layouts[self.active], now);
            self.run(outs);
            self.page = p;
        }
    }

    /// Makes layout `i` the one on screen.
    fn activate(&mut self, i: usize) {
        let now = Instant::now();
        let outs = self.engine.release_all(&self.layouts[self.active], now);
        self.run(outs);
        self.active = i.min(self.layouts.len() - 1);
        self.page = 0;
        self.engine.reset(&self.layouts[self.active]);
        self.edit = EditState::default();
        self.settings.active = self.layouts[self.active].id.clone();
        self.store.save_settings(&self.settings);
    }

    /// The active layout changed: save soon, keep the engine in step.
    fn layout_changed(&mut self) {
        self.engine.sync(&self.layouts[self.active]);
        self.page = self.page.min(self.layout().pages.len() - 1);
        self.layout_dirty.get_or_insert_with(Instant::now);
    }

    fn save_settings(&mut self) {
        self.settings.order = self.layouts.iter().map(|l| l.id.clone()).collect();
        self.store.save_settings(&self.settings);
    }

    fn add_layout(&mut self, mut l: Layout, go_edit: bool) {
        l.id = crate::model::new_layout_id();
        l.name = self.unique_name(&l.name);
        self.store.save_layout(&l);
        self.layouts.push(l);
        let i = self.layouts.len() - 1;
        self.activate(i);
        self.save_settings();
        self.screen = if go_edit { Screen::Edit } else { Screen::Play };
    }

    fn unique_name(&self, base: &str) -> String {
        let base = base.trim();
        if !self.layouts.iter().any(|l| l.name == base) {
            return base.to_string();
        }
        (2..).map(|n| format!("{base} {n}")).find(|n| !self.layouts.iter().any(|l| &l.name == n)).unwrap_or_default()
    }

    fn import_path(&mut self, path: &Path) {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        match std::fs::read(path) {
            Ok(bytes) => self.import_bytes(&name, &bytes),
            Err(e) => self.toast(format!("Couldn't read {name}: {e}")),
        }
    }

    fn import_bytes(&mut self, name: &str, bytes: &[u8]) {
        match std::str::from_utf8(bytes).map_err(|_| "Not a text file".to_string()).and_then(LayoutFile::parse) {
            Ok(l) => {
                let shown = l.name.clone();
                self.add_layout(l, false);
                self.toast(format!("Imported “{shown}”"));
            }
            Err(e) => self.toast(format!("Couldn't import {name}: {e}")),
        }
    }

    /// Asks for text: Android's own prompt, or an egui one in the desktop preview.
    fn ask(&mut self, ask: Ask, title: &str, initial: &str, hint: &str) {
        let p = prompt::TextPrompt { hint: hint.into(), max_len: 60, ..prompt::TextPrompt::new(ask.tag(), title, initial) };
        if prompt::request(p).is_err() {
            self.inline_ask = Some(InlineAsk { ask, title: title.into(), text: initial.into() });
        }
    }

    fn answer(&mut self, ask: Ask, text: String) {
        let text = text.trim().to_string();
        match ask {
            Ask::ControlLabel(id) => {
                self.edit.checkpoint(&self.layouts[self.active], "label");
                if let Some(c) = self.layouts[self.active].find_mut(id) {
                    c.label = text;
                }
                self.layout_changed();
            }
            Ask::PageName(i) => {
                self.edit.checkpoint(&self.layouts[self.active], "page-name");
                if let Some(p) = self.layouts[self.active].pages.get_mut(i) {
                    p.name = text;
                }
                self.layout_changed();
            }
            Ask::RenameLayout(id) => {
                if text.is_empty() {
                    return;
                }
                let name = self.unique_name(&text);
                if let Some(l) = self.layouts.iter_mut().find(|l| l.id == id) {
                    l.name = name;
                    self.store.save_layout(l);
                }
            }
            Ask::DeviceName => {
                if text.is_empty() || text == self.link.device_name() {
                    return;
                }
                if text.len() > crate::link::NAME_MAX_BYTES {
                    self.toast(format!("Too long: hosts see at most {} letters (fewer with accents or emoji)", crate::link::NAME_MAX_BYTES));
                    return;
                }
                match self.link.set_device_name(&text) {
                    Ok(()) => self.toast(format!("Hosts now see “{text}”")),
                    Err(e) => self.toast(e),
                }
            }
        }
    }

    /// Answers from Android: typed text, file dialogs, files opened with the app.
    fn poll_platform(&mut self) {
        for a in prompt::take_answers() {
            if let (Some(ask), Some(text)) = (Ask::from_tag(&a.tag), a.text) {
                self.answer(ask, text);
            }
        }
        for r in files::take_results() {
            match (r.tag.as_str(), r.outcome) {
                ("import", FileOutcome::Picked(paths)) => {
                    for p in paths {
                        self.import_path(&p);
                    }
                }
                ("export", FileOutcome::Picked(paths)) => {
                    let (Some(path), Some(json)) = (paths.first(), self.export_json.take()) else { continue };
                    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    match std::fs::write(path, json).map_err(|e| e.to_string()).and_then(|()| files::finish_save(path)) {
                        Ok(()) => self.toast(format!("Saved {name}")),
                        Err(e) => self.toast(format!("Couldn't save {name}: {e}")),
                    }
                }
                ("export", FileOutcome::Cancelled) => self.export_json = None,
                (_, FileOutcome::Failed(e)) => self.toast(e),
                _ => {}
            }
        }
        for opened in files::take_opened() {
            match opened {
                Ok(path) => self.import_path(&path),
                Err(e) => self.toast(e),
            }
        }
    }

    fn import(&mut self) {
        files::request(FileRequest {
            tag: "import".into(),
            kind: FileKind::Open { multiple: true },
            title: "Import layouts".into(),
            filters: vec![("OpenRig BT Midi layout".into(), vec!["json".into()])],
            start_dir: None,
        });
    }

    fn export(&mut self, i: usize) {
        let l = &self.layouts[i];
        let name = format!("{}{}", openrig_core::store::safe_file_name(&l.name), crate::model::FILE_EXT);
        self.export_json = Some(LayoutFile::new(l).to_json());
        files::request(FileRequest {
            tag: "export".into(),
            kind: FileKind::Save { default_name: name },
            title: "Export layout".into(),
            filters: vec![("OpenRig BT Midi layout".into(), vec!["json".into()])],
            start_dir: None,
        });
    }

    /// Tells the system what this screen wants: orientation, keep-screen-on, hidden bars.
    fn apply_system(&mut self) {
        let o = self.layout().orientation;
        if self.applied.orientation != Some(o) {
            window::set_orientation(match o {
                Orientation::Landscape => window::Orientation::Landscape,
                Orientation::Portrait => window::Orientation::Portrait,
            });
            self.applied.orientation = Some(o);
        }
        let playing = self.screen == Screen::Play;
        if self.applied.play_mode != Some(playing) {
            window::set_keep_screen_on(playing);
            window::set_immersive(playing);
            self.applied.play_mode = Some(playing);
            // The bars slide in or out over a few hundred ms: keep drawing until they're done.
            self.settle = Some(Instant::now() + Duration::from_millis(900));
        }
    }

    fn tick_tilt(&mut self) {
        let want = self.screen == Screen::Play && self.focused && self.layout().uses_tilt();
        if want != self.tilt_on {
            self.tilt_on = want;
            if want {
                motion::start();
            } else {
                motion::stop();
            }
        }
        if want {
            if let Some(t) = motion::latest() {
                if t.nanos != self.tilt_seen {
                    self.tilt_seen = t.nanos;
                    let outs = self.engine.tilt(&self.layouts[self.active], t.pitch, t.roll);
                    self.run(outs);
                }
            }
        }
    }
}

impl App {
    /// One frame of the app's own screens (core's shell draws its windows over them).
    fn frame(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        let focused = ctx.input(|i| i.focused);
        if self.focused && !focused {
            // Leaving the app: nothing stays held on the host.
            let outs = self.engine.release_all(&self.layouts[self.active], now);
            self.run(outs);
            self.store.flush(Duration::from_millis(300));
        }
        self.focused = focused;

        self.poll_platform();
        self.link.set_trace(self.settings.latency_readout);
        self.link.tick(false);
        for msg in self.link.take_incoming() {
            self.engine.from_host(&self.layouts[self.active], &msg, now);
        }
        self.tick_tilt();
        self.apply_system();
        if self.layout_dirty.is_some_and(|t| t.elapsed() > Duration::from_millis(400)) && !self.edit.dragging() {
            self.store.save_layout(&self.layouts[self.active]);
            self.layout_dirty = None;
        }

        // Core keeps egui's screen inside the system bars, cutout and keyboard.
        match self.screen {
            Screen::Play => play::show(self, ctx, now),
            Screen::Edit => edit::show(self, ctx, now),
            Screen::Layouts => screens::layouts(self, ctx, now),
            Screen::Templates => screens::templates(self, ctx, now),
            Screen::Settings => screens::settings(self, ctx),
        }
        self.overlays(ctx);

        // Escape in the desktop preview (Android's Back reaches on_back through core).
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.back();
        }

        if self.settle.is_some_and(|t| now >= t) {
            self.settle = None;
        }
        let animating = self.settle.is_some() || self.engine.animating(now) || self.play.holding() || self.toast.is_some() || self.layout_dirty.is_some();
        if animating {
            ctx.request_repaint_after(Duration::from_millis(16));
        } else {
            ctx.request_repaint_after(Duration::from_millis(1000));
        }
    }

}

impl App {
    fn back(&mut self) {
        if self.inline_ask.take().is_some() || self.confirm_delete.take().is_some() {
            return;
        }
        self.screen = match self.screen {
            Screen::Play => Screen::Play,
            Screen::Edit => {
                if self.edit.selected.is_some() {
                    self.edit.selected = None;
                    Screen::Edit
                } else {
                    Screen::Play
                }
            }
            Screen::Templates => Screen::Layouts,
            Screen::Layouts | Screen::Settings => Screen::Play,
        };
    }

    fn overlays(&mut self, ctx: &egui::Context) {
        if let Some((text, at)) = &self.toast {
            let age = at.elapsed().as_secs_f32();
            if age > 3.0 {
                self.toast = None;
            } else {
                let alpha = (3.0 - age).min(1.0);
                egui::Area::new(egui::Id::new("toast"))
                    .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -60.0))
                    .interactable(false)
                    .show(ctx, |ui| {
                        egui::Frame::new()
                            .fill(openrig_core::theme::CARD_HOVER.gamma_multiply(alpha))
                            .corner_radius(egui::CornerRadius::same(22))
                            .inner_margin(egui::Margin::symmetric(20, 12))
                            .show(ui, |ui| ui.label(egui::RichText::new(text.as_str()).color(openrig_core::theme::TEXT.gamma_multiply(alpha))));
                    });
            }
        }
        if let Some(mut ia) = self.inline_ask.take() {
            let mut done: Option<bool> = None;
            egui::Modal::new(egui::Id::new("inline-ask")).show(ctx, |ui| {
                ui.set_width(360.0);
                ui.heading(&ia.title);
                let r = ui.add(egui::TextEdit::singleline(&mut ia.text).desired_width(f32::INFINITY));
                r.request_focus();
                if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    done = Some(true);
                }
                ui.horizontal(|ui| {
                    if kit::button(ui, "OK", kit::Tone::Primary, false).clicked() {
                        done = Some(true);
                    }
                    if kit::button(ui, "Cancel", kit::Tone::Normal, false).clicked() {
                        done = Some(false);
                    }
                });
            });
            match done {
                Some(true) => self.answer(ia.ask, ia.text),
                Some(false) => {}
                None => self.inline_ask = Some(ia),
            }
        }
        if let Some(id) = self.confirm_delete.clone() {
            let name = self.layouts.iter().find(|l| l.id == id).map(|l| l.name.clone()).unwrap_or_default();
            let mut close = false;
            egui::Modal::new(egui::Id::new("confirm-delete")).show(ctx, |ui| {
                ui.set_width(340.0);
                ui.heading(format!("Delete “{name}”?"));
                ui.label("Its controls and pages go with it. Export it first to keep a copy.");
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if kit::button(ui, "Delete", kit::Tone::Danger, false).clicked() {
                        if let Some(i) = self.layouts.iter().position(|l| l.id == id) {
                            self.store.delete_layout(&id);
                            self.layouts.remove(i);
                            if self.layouts.is_empty() {
                                let l = crate::templates::footswitch();
                                self.store.save_layout(&l);
                                self.layouts.push(l);
                            }
                            let keep = if self.active >= self.layouts.len() || self.active == i { 0 } else if self.active > i { self.active - 1 } else { self.active };
                            self.active = keep.min(self.layouts.len() - 1);
                            self.activate(self.active);
                            self.save_settings();
                        }
                        close = true;
                    }
                    if kit::button(ui, "Keep it", kit::Tone::Normal, false).clicked() {
                        close = true;
                    }
                });
            });
            if close {
                self.confirm_delete = None;
            }
        }
    }
}

