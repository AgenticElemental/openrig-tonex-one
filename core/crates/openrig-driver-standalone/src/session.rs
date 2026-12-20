//! Live Standalone [`openrig_device::Session`] over `openrig-fx` and optional `openrig-audio`.
//!
//! The audio engine is started lazily on `AudioCmd::Start` (never on `connect()`), so headless
//! tests and hardware pedal windows never grab the computer's audio interface.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{anyhow, Result};
use openrig_audio::{
    AudioRouteHandle, BufferPreference, ChannelMix, EndpointSelector, LatencyMode, RouteConfig,
    RoutePolicy,
};
use openrig_device::{
    AbSlot, AssetCaps, AudioCmd, AudioEngineState, AudioIoCaps, BlockId, Capabilities, ChainCaps,
    ChainTopology, ConnectionState, ControlCaps, CpuBudget, DeviceCommand, DeviceEvent, IoState,
    LiveCaps, MeterFrame, PresetBlob, PresetCaps, PresetSlot, PresetSlots, PresetTable,
    RigSnapshot, RigState, Session, SetlistSummary, StateDelta, Translation, WakeFn,
};
use openrig_fx::block::Family;
use openrig_fx::bundle::{Payload, Setlist};
use openrig_fx::catalog;
use openrig_fx::chain::{AssetRef as FxAssetRef, Chain, ChainBlock};
use openrig_fx::{ChainEngine, EngineHandle};

use crate::convert::{
    chain_to_device, from_device_lane, from_device_split, from_device_tempo, globals_to_device,
    resolve_model_id, translate_snapshot, GLOBAL_INPUT_GAIN_DB, GLOBAL_MASTER_VOLUME,
};
use crate::store;

const MAX_UNDO_STEPS: usize = 64;
const UNDO_MERGE_WINDOW: Duration = Duration::from_millis(800);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UndoMergeKey {
    FxBlockDrag(u32),
    ParamDrag { block: u32, param: u32 },
}

/// Static capabilities of the Standalone driver.
pub fn standalone_capabilities() -> Capabilities {
    Capabilities {
        presets: PresetCaps {
            slots: PresetSlots::Unlimited,
            rename: true,
            save: true,
            reorder: true,
            clear_slot: false,
            slot_colors: false,
            preset_notes: true,
            setlists: true,
            ab_compare: true,
            undo_redo: true,
            pull_all_from_device: false,
        },
        chain: ChainCaps {
            topology: ChainTopology::FreeForm { max_blocks: None },
            parallel_split: true,
            change_block_type: true,
            per_type_settings: true,
            block_copy_paste: true,
            cpu_budget: true,
        },
        assets: AssetCaps {
            nam_load: true,
            ir_load: true,
            tone3000: true,
        },
        live: LiveCaps {
            tuner: true,
            tuner_mute: true,
            io_meters: true,
            block_meters: true,
            live_eq_spectrum: true,
            stage_view: true,
            tap_tempo: true,
            tempo_sync: true,
            looper: None,
        },
        control: ControlCaps {
            host_keys: true,
            host_midi: true,
            on_device_midi_map: None,
            controller_displays: false,
            footswitch_config: false,
        },
        audio: AudioIoCaps {
            host_audio_engine: true,
            output_routing: false,
            usb_audio_format: false,
            pc_mirror_reamp: false,
        },
    }
}

fn resolve_fx(id: &str) -> Option<(Family, u8)> {
    catalog::model(id).map(|m| (m.family, m.sub))
}

struct AudioRuntime {
    route: AudioRouteHandle,
    engine: EngineHandle,
}

#[derive(Clone)]
struct PresetEntry {
    live: Chain,
    saved: Chain,
    notes: String,
    /// Per-type remembered knob settings per `(block_id, model_id)`.
    type_mem: HashMap<(BlockId, String), [u8; 4]>,
    saved_type_mem: HashMap<(BlockId, String), [u8; 4]>,
    undo: Vec<Chain>,
    redo: Vec<Chain>,
    last_undo_merge: Option<(UndoMergeKey, Instant)>,
}

impl PresetEntry {
    fn from_chain(chain: Chain) -> Self {
        Self {
            saved: chain.clone(),
            live: chain,
            notes: String::new(),
            type_mem: HashMap::new(),
            saved_type_mem: HashMap::new(),
            undo: Vec::new(),
            redo: Vec::new(),
            last_undo_merge: None,
        }
    }

    fn is_dirty(&self) -> bool {
        self.live != self.saved || self.type_mem != self.saved_type_mem
    }

    fn unsaved_types_by_block(&self) -> HashMap<BlockId, Vec<String>> {
        let mut out: HashMap<BlockId, Vec<String>> = HashMap::new();
        for ((uid, model), vals) in &self.type_mem {
            if self.saved_type_mem.get(&(*uid, model.clone())) != Some(vals) {
                out.entry(*uid).or_default().push(model.clone());
            }
        }
        for list in out.values_mut() {
            list.sort();
        }
        out
    }

    fn push_undo(&mut self) {
        self.undo.push(self.live.clone());
        if self.undo.len() > MAX_UNDO_STEPS {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.last_undo_merge = None;
    }

    fn push_undo_merged(&mut self, key: UndoMergeKey) {
        let now = Instant::now();
        if let Some((prev, at)) = self.last_undo_merge {
            if prev == key && now.saturating_duration_since(at) < UNDO_MERGE_WINDOW {
                self.last_undo_merge = Some((key, now));
                return;
            }
        }
        self.push_undo();
        self.last_undo_merge = Some((key, now));
    }
}

#[derive(Clone)]
struct SetlistBank {
    name: String,
    presets: Vec<PresetEntry>,
}

impl SetlistBank {
    fn from_setlist(sl: Setlist) -> Self {
        let mut presets: Vec<PresetEntry> = sl
            .presets
            .into_iter()
            .map(|c| {
                let notes = c.notes.clone();
                let mut e = PresetEntry::from_chain(c);
                e.notes = notes;
                e
            })
            .collect();
        if presets.is_empty() {
            presets.push(PresetEntry::from_chain(crate::starter_presets().remove(0)));
        }
        Self {
            name: if sl.name.trim().is_empty() {
                "Setlist".into()
            } else {
                sl.name
            },
            presets,
        }
    }

    fn to_setlist(&self) -> Setlist {
        let presets = self
            .presets
            .iter()
            .map(|p| {
                let mut c = p.saved.clone();
                c.notes = p.notes.clone();
                c
            })
            .collect();
        Setlist {
            name: self.name.clone(),
            presets,
            ext: Default::default(),
        }
    }
}

/// Live Standalone session backing [`crate::StandaloneDriver`].
pub struct StandaloneSession {
    caps: Capabilities,
    store_dir: Option<PathBuf>,
    setlists: Vec<SetlistBank>,
    active_setlist: usize,
    active_index: usize,
    ab_slot: AbSlot,
    ab_buffer: Option<Chain>,
    bypass: bool,
    tuner_on: bool,
    tuner_mute: bool,
    auto_level_nam: bool,
    input_gain_db: f32,
    saved_input_gain_db: f32,
    taps: Vec<Instant>,
    audio_state: AudioEngineState,
    spectrum_block: Option<u32>,
    runtime: Option<AudioRuntime>,
    state: RigState,
    events: VecDeque<DeviceEvent>,
    wake: WakeFn,
    last_meter_emit: Instant,
}

impl StandaloneSession {
    pub fn new(setlist_name: String, chains: Vec<Chain>, wake: WakeFn) -> Self {
        let primary = SetlistBank::from_setlist(Setlist {
            name: setlist_name,
            presets: chains,
            ext: Default::default(),
        });
        let showcase = SetlistBank::from_setlist(Setlist {
            name: "Showcase".into(),
            presets: store::showcase_presets(),
            ext: Default::default(),
        });
        Self::from_banks(vec![primary, showcase], 0, None, wake)
    }

    /// Open a Standalone session backed by persistent setlists on disk in `data_dir`.
    pub fn open_with_storage(data_dir: PathBuf, wake: WakeFn) -> Self {
        if let Some((loaded, active)) = store::load_library(&data_dir) {
            let banks: Vec<SetlistBank> = loaded.into_iter().map(SetlistBank::from_setlist).collect();
            return Self::from_banks(banks, active, Some(data_dir), wake);
        }
        let primary = SetlistBank::from_setlist(Setlist {
            name: "Starter Rigs".into(),
            presets: crate::starter_presets(),
            ext: Default::default(),
        });
        let showcase = SetlistBank::from_setlist(Setlist {
            name: "Showcase".into(),
            presets: store::showcase_presets(),
            ext: Default::default(),
        });
        let s = Self::from_banks(vec![primary, showcase], 0, Some(data_dir), wake);
        s.persist();
        s
    }

    fn from_banks(
        mut setlists: Vec<SetlistBank>,
        active_setlist: usize,
        store_dir: Option<PathBuf>,
        wake: WakeFn,
    ) -> Self {
        if setlists.is_empty() {
            setlists.push(SetlistBank::from_setlist(Setlist {
                name: "Starter Rigs".into(),
                presets: crate::starter_presets(),
                ext: Default::default(),
            }));
        }
        let active_sl = active_setlist.min(setlists.len() - 1);
        let mut s = Self {
            caps: standalone_capabilities(),
            store_dir,
            setlists,
            active_setlist: active_sl,
            active_index: 0,
            ab_slot: AbSlot::A,
            ab_buffer: None,
            bypass: false,
            tuner_on: false,
            tuner_mute: false,
            auto_level_nam: true,
            input_gain_db: 0.0,
            saved_input_gain_db: 0.0,
            taps: Vec::new(),
            audio_state: AudioEngineState {
                running: false,
                input_device: None,
                output_device: None,
                sample_rate_hz: 48_000,
                buffer_frames: 128,
                ..Default::default()
            },
            spectrum_block: None,
            runtime: None,
            state: RigState::default(),
            events: VecDeque::new(),
            wake,
            last_meter_emit: Instant::now(),
        };
        s.rebuild_state();
        s
    }

    fn persist(&self) {
        if let Some(dir) = &self.store_dir {
            let exported: Vec<Setlist> = self.setlists.iter().map(SetlistBank::to_setlist).collect();
            let _ = store::save_library(dir, &exported, self.active_setlist);
        }
    }

    fn active_bank(&self) -> &SetlistBank {
        &self.setlists[self.active_setlist]
    }

    fn active_bank_mut(&mut self) -> &mut SetlistBank {
        &mut self.setlists[self.active_setlist]
    }

    fn current(&self) -> &PresetEntry {
        &self.setlists[self.active_setlist].presets[self.active_index]
    }

    fn current_mut(&mut self) -> &mut PresetEntry {
        &mut self.setlists[self.active_setlist].presets[self.active_index]
    }

    fn playing_chain(&self) -> &Chain {
        if self.ab_slot == AbSlot::B {
            if let Some(ref b) = self.ab_buffer {
                return b;
            }
        }
        &self.current().live
    }

    fn apply_tempo_to_chain(chain: &mut Chain) {
        let Some(bpm) = chain.bpm else { return };
        for blk in &mut chain.blocks {
            let Some(sync_id) = blk.sync.as_deref() else { continue };
            let Some(div) = catalog::TempoDiv::by_id(sync_id) else { continue };
            let Some(spec) = catalog::model(&blk.model) else { continue };
            for (i, pspec) in spec.params.iter().enumerate() {
                if let Some(v) = pspec.synced_value(div, bpm) {
                    blk.p[i] = v;
                }
            }
        }
    }

    fn push_chain_to_engine(&self, edit: bool) {
        if let Some(rt) = &self.runtime {
            let chain = self.playing_chain();
            if edit {
                rt.engine.edit_chain(chain, &resolve_fx);
            } else {
                rt.engine.set_chain(chain, &resolve_fx);
            }
            rt.engine.volume(chain.volume);
            rt.engine.split(chain.split);
            rt.engine.bypass(self.bypass);
            rt.engine.tuner(self.tuner_on, self.tuner_mute);
            rt.engine.input_gain_db(self.input_gain_db);
        }
    }

    fn rebuild_state(&mut self) {
        let bank = &self.setlists[self.active_setlist];
        if self.active_index >= bank.presets.len() {
            self.active_index = bank.presets.len().saturating_sub(1);
        }
        let entry = &bank.presets[self.active_index];
        let playing = if self.ab_slot == AbSlot::B {
            self.ab_buffer.as_ref().unwrap_or(&entry.live)
        } else {
            &entry.live
        };
        let unsaved_types = entry.unsaved_types_by_block();

        let slots: Vec<PresetSlot> = bank
            .presets
            .iter()
            .enumerate()
            .map(|(i, p)| PresetSlot {
                index: i as u16,
                name: p.live.name.clone(),
                empty: false,
                color: None,
                notes: p.notes.clone(),
                dirty: p.is_dirty(),
            })
            .collect();

        let setlists: Vec<SetlistSummary> = self
            .setlists
            .iter()
            .map(|sl| SetlistSummary {
                name: sl.name.clone(),
                preset_count: sl.presets.len() as u16,
                on_device: false,
            })
            .collect();

        let cpu_pct = self
            .runtime
            .as_ref()
            .map(|rt| (rt.engine.telemetry.cpu_load() * 100.0).clamp(0.0, 100.0))
            .unwrap_or(0.0);

        self.state = RigState {
            connection: ConnectionState::Connected {
                firmware: Some(format!("openrig-fx {}", env!("CARGO_PKG_VERSION"))),
            },
            presets: PresetTable {
                setlist_name: Some(bank.name.clone()),
                setlists,
                active_setlist: self.active_setlist,
                device_setlist: None,
                factory_setlist_name: Some("Showcase".into()),
                active_index: self.active_index as u16,
                slots,
            },
            chain: chain_to_device(playing, &entry.saved, &unsaved_types),
            globals: globals_to_device(
                self.input_gain_db,
                self.saved_input_gain_db,
                playing.volume,
                entry.saved.volume,
            ),
            bypass: self.bypass,
            tuner_on: self.tuner_on,
            ab_slot: self.ab_slot,
            ab_active: self.ab_buffer.is_some(),
            trails: None,
            autosave: None,
            footswitch: None,
            hardware_knobs: None,
            on_device_midi: None,
            prompt: None,
            test_riff: false,
            auto_level_nam: Some(self.auto_level_nam),
            undo_label: (!entry.undo.is_empty()).then(|| "Last edit".into()),
            redo_label: (!entry.redo.is_empty()).then(|| "Next edit".into()),
            tempo_bpm: playing.bpm,
            battery_pct: None,
            cpu: Some(CpuBudget {
                total_percent: cpu_pct,
                estimated_offline: !self.audio_state.running,
                breakdown: Vec::new(),
            }),
            io: IoState {
                audio_engine: Some(self.audio_state.clone()),
                output_routing: None,
                usb_audio_format: None,
                has_test_riff: false,
                vol_follow_knob: None,
                foh_amp_split_active: playing.split.enabled
                    && playing.split.pan_a <= 20
                    && playing.split.pan_b >= 108,
                pc_mirror: None,
                di_looper: None,
            },
            looper: None,
            maintenance_wizard: None,
        };
    }

    fn start_audio(&mut self) {
        if self.runtime.is_some() {
            return;
        }
        let (engine, handle) = ChainEngine::new();
        handle.input_gain_db(self.input_gain_db);
        handle.set_chain(self.playing_chain(), &resolve_fx);
        handle.volume(self.playing_chain().volume);
        handle.split(self.playing_chain().split);
        handle.bypass(self.bypass);
        handle.tuner(self.tuner_on, self.tuner_mute);
        handle.spectrum_block(self.spectrum_block);

        let sel = |id: &Option<String>| {
            id.as_ref()
                .map(|s| EndpointSelector::ById(s.clone()))
                .unwrap_or(EndpointSelector::DefaultDevice)
        };
        let mix = match self.audio_state.input_channel {
            1 => ChannelMix::RightMono,
            2 => ChannelMix::SumMono,
            3 => ChannelMix::Stereo,
            _ => ChannelMix::LeftMono,
        };
        let mode = if self.audio_state.latency_mode == 1 {
            LatencyMode::Exclusive
        } else {
            LatencyMode::SharedLowLatency
        };
        let buffer = match self.audio_state.buffer_frames {
            0..=32 => BufferPreference::Samples32,
            33..=64 => BufferPreference::Samples64,
            65..=128 => BufferPreference::Samples128,
            129..=256 => BufferPreference::Samples256,
            257..=512 => BufferPreference::Samples512,
            _ => BufferPreference::AutoLowest,
        };
        let cfg = RouteConfig {
            enabled: true,
            source: Some(sel(&self.audio_state.input_device)),
            destination: Some(sel(&self.audio_state.output_device)),
            mode,
            buffer,
            allow_fallback: true,
            mix,
            gain_db: 0.0,
        };
        let policy = RoutePolicy {
            label: "openrig-standalone-driver".into(),
            capture_mode_override: None,
        };
        let route = AudioRouteHandle::start_with_processor(cfg, policy, Box::new(engine));
        self.runtime = Some(AudioRuntime {
            route,
            engine: handle,
        });
        self.audio_state.running = true;
    }

    fn stop_audio(&mut self) {
        if let Some(rt) = self.runtime.take() {
            // Detach audio route drop onto a background thread so close() never blocks UI
            // (AGENTS rule 5: <= 400 ms shutdown budget).
            let _ = std::thread::Builder::new()
                .name("openrig-standalone-stop".into())
                .spawn(move || drop(rt));
        }
        self.audio_state.running = false;
    }

    fn emit(&mut self, ev: DeviceEvent) {
        self.events.push_back(ev);
        (self.wake)();
    }
}

impl Session for StandaloneSession {
    fn capabilities(&self) -> &Capabilities {
        &self.caps
    }

    fn state(&self) -> &RigState {
        &self.state
    }

    fn send(&mut self, cmd: DeviceCommand) -> Result<()> {
        let delta = match cmd {
            DeviceCommand::SelectPreset(slot) => {
                let idx = slot as usize;
                if idx >= self.active_bank().presets.len() {
                    return Err(anyhow!("preset slot {slot} out of range"));
                }
                self.active_index = idx;
                self.ab_slot = AbSlot::A;
                self.ab_buffer = None;
                self.push_chain_to_engine(false);
                StateDelta::Full
            }
            DeviceCommand::SavePreset(slot) => {
                let idx = slot as usize;
                if idx >= self.active_bank().presets.len() {
                    return Err(anyhow!("preset slot {slot} out of range"));
                }
                {
                    let p = &mut self.active_bank_mut().presets[idx];
                    p.live.notes = p.notes.clone();
                    p.saved = p.live.clone();
                    p.saved_type_mem = p.type_mem.clone();
                }
                self.saved_input_gain_db = self.input_gain_db;
                self.persist();
                self.emit(DeviceEvent::Notice(format!(
                    "Saved \"{}\"",
                    self.active_bank().presets[idx].live.name
                )));
                StateDelta::Presets
            }
            DeviceCommand::RevertPreset => {
                let p = self.current_mut();
                p.push_undo();
                p.live = p.saved.clone();
                p.type_mem = p.saved_type_mem.clone();
                self.ab_slot = AbSlot::A;
                self.ab_buffer = None;
                self.push_chain_to_engine(false);
                StateDelta::Full
            }
            DeviceCommand::RenamePreset { slot, name } => {
                let idx = slot as usize;
                if idx >= self.active_bank().presets.len() {
                    return Err(anyhow!("preset slot {slot} out of range"));
                }
                let trimmed = name.trim();
                if !trimmed.is_empty() {
                    let p = &mut self.active_bank_mut().presets[idx];
                    p.live.name = trimmed.to_string();
                    p.saved.name = trimmed.to_string();
                    self.persist();
                }
                StateDelta::Presets
            }
            DeviceCommand::MovePreset { from, to } => {
                let f = from as usize;
                let t = to as usize;
                let len = self.active_bank().presets.len();
                if f < len && t < len && f != t {
                    let item = self.active_bank_mut().presets.remove(f);
                    self.active_bank_mut().presets.insert(t, item);
                    if self.active_index == f {
                        self.active_index = t;
                    } else if f < self.active_index && self.active_index <= t {
                        self.active_index -= 1;
                    } else if t <= self.active_index && self.active_index < f {
                        self.active_index += 1;
                    }
                    self.persist();
                }
                StateDelta::Presets
            }
            DeviceCommand::NewPreset => {
                let mut chain = crate::starter_presets().remove(0);
                let n = self.active_bank().presets.len() + 1;
                chain.name = format!("New Rig {n}");
                self.active_bank_mut()
                    .presets
                    .push(PresetEntry::from_chain(chain));
                self.active_index = self.active_bank().presets.len() - 1;
                self.ab_slot = AbSlot::A;
                self.ab_buffer = None;
                self.push_chain_to_engine(false);
                self.persist();
                StateDelta::Full
            }
            DeviceCommand::DuplicatePreset { from, to } => {
                let f = from as usize;
                if f < self.active_bank().presets.len() {
                    let mut copy = self.active_bank().presets[f].clone();
                    copy.live.name = format!("{} (Copy)", copy.live.name);
                    copy.saved = copy.live.clone();
                    copy.undo.clear();
                    copy.redo.clear();
                    let insert_at = to
                        .map(|i| (i as usize).min(self.active_bank().presets.len()))
                        .unwrap_or(f + 1);
                    self.active_bank_mut().presets.insert(insert_at, copy);
                    self.active_index = insert_at;
                    self.ab_slot = AbSlot::A;
                    self.ab_buffer = None;
                    self.push_chain_to_engine(false);
                    self.persist();
                }
                StateDelta::Full
            }
            DeviceCommand::ClearPreset(slot) => {
                let idx = slot as usize;
                if self.active_bank().presets.len() > 1 && idx < self.active_bank().presets.len() {
                    self.active_bank_mut().presets.remove(idx);
                    if self.active_index >= self.active_bank().presets.len() {
                        self.active_index = self.active_bank().presets.len() - 1;
                    }
                    self.push_chain_to_engine(false);
                    self.persist();
                }
                StateDelta::Full
            }
            DeviceCommand::SetPresetNotes { slot, notes } => {
                let idx = slot as usize;
                if idx >= self.active_bank().presets.len() {
                    return Err(anyhow!("preset slot {slot} out of range"));
                }
                {
                    let p = &mut self.active_bank_mut().presets[idx];
                    p.notes = notes.clone();
                    p.live.notes = notes.clone();
                    p.saved.notes = notes;
                }
                self.persist();
                StateDelta::Presets
            }
            DeviceCommand::SelectSetlist(idx) => {
                if idx < self.setlists.len() && idx != self.active_setlist {
                    self.active_setlist = idx;
                    self.active_index = 0;
                    self.ab_slot = AbSlot::A;
                    self.ab_buffer = None;
                    self.push_chain_to_engine(false);
                    self.persist();
                }
                StateDelta::Full
            }
            DeviceCommand::NewSetlist => {
                let n = self.setlists.len() + 1;
                let mut chain = crate::starter_presets().remove(0);
                chain.name = "New Rig".into();
                self.setlists.push(SetlistBank::from_setlist(Setlist {
                    name: format!("Setlist {n}"),
                    presets: vec![chain],
                    ext: Default::default(),
                }));
                self.active_setlist = self.setlists.len() - 1;
                self.active_index = 0;
                self.ab_slot = AbSlot::A;
                self.ab_buffer = None;
                self.push_chain_to_engine(false);
                self.persist();
                StateDelta::Full
            }
            DeviceCommand::RenameSetlist { index, name } => {
                let trimmed = name.trim();
                if index < self.setlists.len() && !trimmed.is_empty() {
                    self.setlists[index].name = trimmed.to_string();
                    self.persist();
                }
                StateDelta::Presets
            }
            DeviceCommand::DeleteSetlist(index) => {
                if self.setlists.len() > 1 && index < self.setlists.len() {
                    self.setlists.remove(index);
                    if self.active_setlist >= self.setlists.len() {
                        self.active_setlist = self.setlists.len() - 1;
                    }
                    self.active_index = 0;
                    self.push_chain_to_engine(false);
                    self.persist();
                }
                StateDelta::Full
            }
            DeviceCommand::RestoreFactorySetlist => {
                let bank = SetlistBank::from_setlist(Setlist {
                    name: "Showcase".into(),
                    presets: store::showcase_presets(),
                    ext: Default::default(),
                });
                if let Some(pos) = self.setlists.iter().position(|s| s.name == "Showcase") {
                    self.setlists[pos] = bank;
                    self.active_setlist = pos;
                } else {
                    self.setlists.push(bank);
                    self.active_setlist = self.setlists.len() - 1;
                }
                self.active_index = 0;
                self.push_chain_to_engine(false);
                self.persist();
                self.emit(DeviceEvent::Notice("Restored \"Showcase\" setlist".into()));
                StateDelta::Full
            }
            DeviceCommand::ExportPresetFile { slot, path } => {
                let idx = slot as usize;
                let entry = self
                    .active_bank()
                    .presets
                    .get(idx)
                    .ok_or_else(|| anyhow!("preset slot {slot} out of range"))?;
                let mut chain = entry.live.clone();
                chain.notes = entry.notes.clone();
                match store::export_preset_file(&chain, Path::new(&path)) {
                    Ok(n) => self.emit(DeviceEvent::Notice(format!(
                        "Exported \"{}\" ({n} embedded asset{})",
                        chain.name,
                        if n == 1 { "" } else { "s" }
                    ))),
                    Err(e) => self.emit(DeviceEvent::Error(format!("Export failed: {e}"))),
                }
                return Ok(());
            }
            DeviceCommand::ImportPresetFile { slot, path } => {
                match store::import_bundle_file(Path::new(&path), self.store_dir.as_deref()) {
                    Ok((Payload::Preset { preset }, _)) => {
                        let name = preset.name.clone();
                        let notes = preset.notes.clone();
                        let mut entry = PresetEntry::from_chain(preset);
                        entry.notes = notes;
                        if let Some(s) = slot {
                            let idx = (s as usize).min(self.active_bank().presets.len());
                            if idx < self.active_bank().presets.len() {
                                self.active_bank_mut().presets[idx] = entry;
                            } else {
                                self.active_bank_mut().presets.push(entry);
                            }
                            self.active_index = idx.min(self.active_bank().presets.len() - 1);
                        } else {
                            self.active_bank_mut().presets.push(entry);
                            self.active_index = self.active_bank().presets.len() - 1;
                        }
                        self.push_chain_to_engine(false);
                        self.persist();
                        self.emit(DeviceEvent::Notice(format!("Imported preset \"{name}\"")));
                    }
                    Ok((Payload::Setlist { setlist }, _)) => {
                        let name = setlist.name.clone();
                        self.setlists.push(SetlistBank::from_setlist(setlist));
                        self.active_setlist = self.setlists.len() - 1;
                        self.active_index = 0;
                        self.push_chain_to_engine(false);
                        self.persist();
                        self.emit(DeviceEvent::Notice(format!("Imported setlist \"{name}\"")));
                    }
                    Ok((Payload::Backup { backup }, _)) => {
                        if !backup.setlists.is_empty() {
                            let count = backup.setlists.len();
                            self.setlists = backup
                                .setlists
                                .into_iter()
                                .map(SetlistBank::from_setlist)
                                .collect();
                            self.active_setlist =
                                backup.active_setlist.min(self.setlists.len() - 1);
                            self.active_index = 0;
                            self.push_chain_to_engine(false);
                            self.persist();
                            self.emit(DeviceEvent::Notice(format!(
                                "Restored backup ({count} setlist{})",
                                if count == 1 { "" } else { "s" }
                            )));
                        }
                    }
                    Err(e) => {
                        self.emit(DeviceEvent::Error(format!("Import failed: {e}")));
                        return Ok(());
                    }
                }
                StateDelta::Full
            }
            DeviceCommand::ExportSetlistFile { index, path } => {
                let bank = self
                    .setlists
                    .get(index)
                    .ok_or_else(|| anyhow!("setlist {index} out of range"))?;
                let sl = bank.to_setlist();
                match store::export_setlist_file(&sl, Path::new(&path)) {
                    Ok(n) => self.emit(DeviceEvent::Notice(format!(
                        "Exported setlist \"{}\" ({n} embedded asset{})",
                        sl.name,
                        if n == 1 { "" } else { "s" }
                    ))),
                    Err(e) => self.emit(DeviceEvent::Error(format!("Export failed: {e}"))),
                }
                return Ok(());
            }
            DeviceCommand::ImportSetlistFile { path } => {
                return self.send(DeviceCommand::ImportPresetFile { slot: None, path });
            }
            DeviceCommand::ExportBackupFile { path } => {
                let all: Vec<Setlist> = self.setlists.iter().map(SetlistBank::to_setlist).collect();
                match store::export_backup_file(&all, self.active_setlist, Path::new(&path)) {
                    Ok(n) => self.emit(DeviceEvent::Notice(format!(
                        "Exported full backup ({} setlists, {n} assets)",
                        all.len()
                    ))),
                    Err(e) => self.emit(DeviceEvent::Error(format!("Backup export failed: {e}"))),
                }
                return Ok(());
            }
            DeviceCommand::ImportBackupFile { path } => {
                return self.send(DeviceCommand::ImportPresetFile { slot: None, path });
            }
            DeviceCommand::SetAb(ab) => {
                if ab == AbSlot::B && self.ab_buffer.is_none() {
                    self.ab_buffer = Some(self.current().saved.clone());
                }
                self.ab_slot = ab;
                self.push_chain_to_engine(false);
                StateDelta::Full
            }
            DeviceCommand::ClearAb => {
                if self.ab_slot == AbSlot::B {
                    if let Some(b) = self.ab_buffer.take() {
                        self.current_mut().live = b;
                    }
                } else {
                    self.ab_buffer = None;
                }
                self.ab_slot = AbSlot::A;
                self.push_chain_to_engine(false);
                StateDelta::Full
            }
            DeviceCommand::PasteBlock {
                target_block,
                fx_block,
            } => {
                let mut cb: ChainBlock = serde_json::from_value(fx_block)?;
                cb.uid = target_block;
                let p = self.current_mut();
                if let Some(existing) = p.live.block_mut(target_block) {
                    let lane = existing.lane;
                    cb.lane = lane;
                    p.push_undo();
                    if let Some(slot) = p.live.block_mut(target_block) {
                        *slot = cb;
                    }
                    self.push_chain_to_engine(true);
                }
                StateDelta::Block(target_block)
            }
            DeviceCommand::SetTunerMute(mute) => {
                self.tuner_mute = mute;
                if let Some(rt) = &self.runtime {
                    rt.engine.tuner(self.tuner_on, self.tuner_mute);
                }
                StateDelta::Full
            }
            DeviceCommand::Undo => {
                let p = self.current_mut();
                p.last_undo_merge = None;
                if let Some(prev) = p.undo.pop() {
                    let cur = std::mem::replace(&mut p.live, prev);
                    p.redo.push(cur);
                    self.push_chain_to_engine(true);
                }
                StateDelta::Chain
            }
            DeviceCommand::Redo => {
                let p = self.current_mut();
                p.last_undo_merge = None;
                if let Some(next) = p.redo.pop() {
                    let cur = std::mem::replace(&mut p.live, next);
                    p.undo.push(cur);
                    self.push_chain_to_engine(true);
                }
                StateDelta::Chain
            }
            DeviceCommand::PullAllFromDevice => StateDelta::Presets,
            DeviceCommand::SetBlockOn { block, on } => {
                let p = self.current_mut();
                if let Some(b) = p.live.block_mut(block) {
                    if b.enabled != on {
                        p.push_undo();
                        if let Some(b2) = p.live.block_mut(block) {
                            b2.enabled = on;
                        }
                        if let Some(rt) = &self.runtime {
                            rt.engine.enable(block, on);
                        }
                    }
                }
                StateDelta::Block(block)
            }
            DeviceCommand::SetParam {
                block,
                param,
                value,
            } => {
                let idx = param as usize;
                if idx < 4 {
                    let val = value.round().clamp(0.0, 127.0) as u8;
                    let p = self.current_mut();
                    let changed = p
                        .live
                        .block(block)
                        .is_some_and(|b| b.p[idx] != val);
                    if changed {
                        p.push_undo_merged(UndoMergeKey::ParamDrag { block, param });
                    }
                    if let Some(b) = p.live.block_mut(block) {
                        if b.p[idx] != val {
                            b.p[idx] = val;
                            // Moving a synced knob by hand frees tempo sync.
                            if let Some(spec) = catalog::model(&b.model) {
                                if spec.params.get(idx).is_some_and(|ps| ps.tempo.is_some()) {
                                    b.sync = None;
                                }
                            }
                            if let Some(rt) = &self.runtime {
                                rt.engine.knob(block, idx as u8, val);
                            }
                        }
                    }
                }
                StateDelta::Block(block)
            }
            DeviceCommand::ChangeModel { block, model } => {
                let (new_id, _) = resolve_model_id(&model);
                let p = self.current_mut();
                if let Some(existing) = p.live.block(block).cloned() {
                    if existing.model != new_id {
                        p.push_undo();
                        // Save current type's knobs into per-type memory.
                        p.type_mem.insert((block, existing.model.clone()), existing.p);
                        // Restore remembered knobs for new_id, else catalogue defaults.
                        let restored = p
                            .type_mem
                            .get(&(block, new_id.clone()))
                            .copied()
                            .or_else(|| catalog::model(&new_id).map(|m| m.default_params()))
                            .unwrap_or([64; 4]);
                        if let Some(b) = p.live.block_mut(block) {
                            b.model = new_id;
                            b.p = restored;
                            b.sync = None;
                        }
                        self.push_chain_to_engine(true);
                    }
                }
                StateDelta::Block(block)
            }
            DeviceCommand::AddBlock { lane, index, model } => {
                let (model_id, _) = resolve_model_id(&model);
                let defaults = catalog::model(&model_id)
                    .map(|m| m.default_params())
                    .unwrap_or([64; 4]);
                let p = self.current_mut();
                p.push_undo();
                let uid = p.live.next_uid();
                let mut cb = ChainBlock::new(uid, model_id, defaults);
                cb.lane = from_device_lane(lane);
                let pos = index.min(p.live.blocks.len());
                p.live.blocks.insert(pos, cb);
                self.push_chain_to_engine(true);
                StateDelta::Chain
            }
            DeviceCommand::RemoveBlock(block) => {
                let p = self.current_mut();
                if p.live.blocks.iter().any(|b| b.uid == block) {
                    p.push_undo();
                    p.live.blocks.retain(|b| b.uid != block);
                    self.push_chain_to_engine(true);
                }
                StateDelta::Chain
            }
            DeviceCommand::MoveBlock { block, lane, index } => {
                let p = self.current_mut();
                if let Some(cur_pos) = p.live.blocks.iter().position(|b| b.uid == block) {
                    p.push_undo();
                    let mut item = p.live.blocks.remove(cur_pos);
                    item.lane = from_device_lane(lane);
                    let pos = index.min(p.live.blocks.len());
                    p.live.blocks.insert(pos, item);
                    self.push_chain_to_engine(true);
                }
                StateDelta::Chain
            }
            DeviceCommand::SetSplit(split) => {
                let cfg = from_device_split(&split);
                let p = self.current_mut();
                p.push_undo();
                p.live.split = cfg;
                if let Some(rt) = &self.runtime {
                    rt.engine.split(cfg);
                }
                StateDelta::Chain
            }
            DeviceCommand::SetBlockTempoDiv { block, div } => {
                let p = self.current_mut();
                if let Some(b) = p.live.block_mut(block) {
                    b.sync = from_device_tempo(div);
                }
                Self::apply_tempo_to_chain(&mut p.live);
                self.push_chain_to_engine(true);
                StateDelta::Block(block)
            }
            DeviceCommand::ApplyFxBlock { block, fx_block } => {
                let mut cb: ChainBlock = serde_json::from_value(fx_block)?;
                cb.uid = block;
                let p = self.current_mut();
                if let Some(existing) = p.live.block(block).cloned() {
                    if existing != cb {
                        if existing.model != cb.model || existing.enabled != cb.enabled {
                            p.push_undo();
                        } else {
                            p.push_undo_merged(UndoMergeKey::FxBlockDrag(block));
                        }
                        if existing.model != cb.model {
                            p.type_mem.insert((block, existing.model.clone()), existing.p);
                        }
                        if let Some(slot) = p.live.block_mut(block) {
                            *slot = cb;
                        }
                        Self::apply_tempo_to_chain(&mut p.live);
                        self.push_chain_to_engine(true);
                    }
                }
                StateDelta::Block(block)
            }
            DeviceCommand::ToggleBlockLock(_) => StateDelta::Chain,
            DeviceCommand::FreezeTrigger { block, pressed } => {
                if let Some(rt) = &self.runtime {
                    let _ = (rt, block, pressed);
                }
                StateDelta::Block(block)
            }
            DeviceCommand::LoadIr2 { block, path } => {
                let name = std::path::Path::new(&path)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("Custom IR 2")
                    .to_string();
                let p = self.current_mut();
                if let Some(b) = p.live.block_mut(block) {
                    b.assets.retain(|a| a.role != "ir2");
                    b.assets.push(FxAssetRef {
                        role: "ir2".into(),
                        name,
                        sha256: String::new(),
                        path,
                    });
                }
                self.push_chain_to_engine(true);
                StateDelta::Block(block)
            }
            DeviceCommand::ClearAsset { block, role } => {
                let p = self.current_mut();
                if let Some(b) = p.live.block_mut(block) {
                    b.assets.retain(|a| a.role != role);
                }
                self.push_chain_to_engine(true);
                StateDelta::Block(block)
            }
            DeviceCommand::LoadNam { block, path } => {
                let name = std::path::Path::new(&path)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("NAM Capture")
                    .to_string();
                let p = self.current_mut();
                if let Some(b) = p.live.block_mut(block) {
                    b.assets.retain(|a| a.role != "nam");
                    b.assets.push(FxAssetRef {
                        role: "nam".into(),
                        name,
                        sha256: String::new(),
                        path,
                    });
                }
                StateDelta::Block(block)
            }
            DeviceCommand::LoadIr { block, path } => {
                let name = std::path::Path::new(&path)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("Custom IR")
                    .to_string();
                let p = self.current_mut();
                if let Some(b) = p.live.block_mut(block) {
                    b.assets.retain(|a| a.role != "ir");
                    b.assets.push(FxAssetRef {
                        role: "ir".into(),
                        name,
                        sha256: String::new(),
                        path,
                    });
                }
                StateDelta::Block(block)
            }
            DeviceCommand::SetGlobal { param, value } => {
                match param {
                    GLOBAL_INPUT_GAIN_DB => {
                        self.input_gain_db = value.clamp(-24.0, 24.0);
                        if let Some(rt) = &self.runtime {
                            rt.engine.input_gain_db(self.input_gain_db);
                        }
                    }
                    GLOBAL_MASTER_VOLUME => {
                        let v = value.round().clamp(0.0, 127.0) as u8;
                        self.current_mut().live.volume = v;
                        if let Some(rt) = &self.runtime {
                            rt.engine.volume(v);
                        }
                    }
                    _ => {}
                }
                StateDelta::Globals
            }
            DeviceCommand::SetBypass(on) => {
                self.bypass = on;
                if let Some(rt) = &self.runtime {
                    rt.engine.bypass(on);
                }
                StateDelta::Full
            }
            DeviceCommand::SetTuner(on) => {
                self.tuner_on = on;
                if let Some(rt) = &self.runtime {
                    rt.engine.tuner(on, false);
                }
                StateDelta::Full
            }
            DeviceCommand::SetTempoBpm(bpm) => {
                let clamped = bpm.clamp(40.0, 240.0);
                let p = self.current_mut();
                p.live.bpm = Some(clamped);
                Self::apply_tempo_to_chain(&mut p.live);
                self.push_chain_to_engine(true);
                StateDelta::Chain
            }
            DeviceCommand::TapTempo => {
                let now = Instant::now();
                if self
                    .taps
                    .last()
                    .is_some_and(|prev| now.duration_since(*prev) > Duration::from_secs(2))
                {
                    self.taps.clear();
                }
                self.taps.push(now);
                if self.taps.len() > 5 {
                    self.taps.remove(0);
                }
                if self.taps.len() >= 2 {
                    let span = self
                        .taps
                        .last()
                        .unwrap()
                        .duration_since(self.taps[0])
                        .as_secs_f32();
                    let avg = span / (self.taps.len() - 1) as f32;
                    if avg >= 0.15 {
                        let bpm = (60.0 / avg).round().clamp(40.0, 240.0);
                        let p = self.current_mut();
                        p.live.bpm = Some(bpm);
                        Self::apply_tempo_to_chain(&mut p.live);
                        self.push_chain_to_engine(true);
                    }
                }
                StateDelta::Chain
            }
            DeviceCommand::AudioEngine(acmd) => {
                match acmd {
                    AudioCmd::Start => self.start_audio(),
                    AudioCmd::Stop => self.stop_audio(),
                    AudioCmd::SelectInput(dev) => {
                        self.audio_state.input_device = if dev.is_empty() { None } else { Some(dev) };
                        if self.audio_state.running {
                            self.stop_audio();
                            self.start_audio();
                        }
                    }
                    AudioCmd::SelectOutput(dev) => {
                        self.audio_state.output_device = if dev.is_empty() { None } else { Some(dev) };
                        if self.audio_state.running {
                            self.stop_audio();
                            self.start_audio();
                        }
                    }
                    AudioCmd::SetBufferFrames(frames) => {
                        self.audio_state.buffer_frames = frames.clamp(32, 2048);
                        if self.audio_state.running {
                            self.stop_audio();
                            self.start_audio();
                        }
                    }
                    AudioCmd::SetInputChannel(ch) => {
                        self.audio_state.input_channel = ch.min(3);
                        if self.audio_state.running {
                            self.stop_audio();
                            self.start_audio();
                        }
                    }
                    AudioCmd::SetLatencyMode(m) => {
                        self.audio_state.latency_mode = m.min(1);
                        if self.audio_state.running {
                            self.stop_audio();
                            self.start_audio();
                        }
                    }
                    AudioCmd::RefreshDevices => {
                        self.audio_state.available_inputs =
                            openrig_audio::list_endpoints(openrig_audio::Flow::Recording)
                                .unwrap_or_default()
                                .into_iter()
                                .map(|e| e.name)
                                .collect();
                        self.audio_state.available_outputs =
                            openrig_audio::list_endpoints(openrig_audio::Flow::Playback)
                                .unwrap_or_default()
                                .into_iter()
                                .map(|e| e.name)
                                .collect();
                    }
                }
                StateDelta::Io
            }
            DeviceCommand::SubscribeSpectrum(block) => {
                self.spectrum_block = block;
                if let Some(rt) = &self.runtime {
                    rt.engine.spectrum_block(block);
                }
                return Ok(());
            }
            DeviceCommand::SetAutoLevelNam(on) => {
                self.auto_level_nam = on;
                self.push_chain_to_engine(true);
                StateDelta::Chain
            }
            DeviceCommand::ApplyFohAmpSplit => {
                let p = self.current_mut();
                p.push_undo();
                p.live.split.enabled = true;
                p.live.split.crossover = false;
                p.live.split.pan_a = 12;
                p.live.split.pan_b = 115;
                p.live.split.blend_cc = 64;
                if let Some(cab) = p
                    .live
                    .blocks
                    .iter_mut()
                    .find(|b| b.family() == Some(openrig_fx::block::Family::Cab))
                {
                    cab.lane = openrig_fx::chain::Lane::A;
                    cab.enabled = true;
                }
                self.push_chain_to_engine(true);
                StateDelta::Full
            }
            DeviceCommand::SetOutputStereoWet => {
                let p = self.current_mut();
                p.push_undo();
                p.live.split.enabled = false;
                p.live.split.pan_a = 64;
                p.live.split.pan_b = 64;
                self.push_chain_to_engine(true);
                StateDelta::Full
            }
            DeviceCommand::SetPresetColor { .. }
            | DeviceCommand::PushSetlistToDevice
            | DeviceCommand::SetTrails(_)
            | DeviceCommand::SetAutosave(_)
            | DeviceCommand::SetTestRiff(_)
            | DeviceCommand::SetVolFollowKnob(_)
            | DeviceCommand::SetFootswitchMode(_)
            | DeviceCommand::SetFootswitchAbSlots { .. }
            | DeviceCommand::SetFootswitchHoldAction(_)
            | DeviceCommand::SetCycleConfig { .. }
            | DeviceCommand::SetPedalboardFocus(_)
            | DeviceCommand::SetHardwareKnobMode(_)
            | DeviceCommand::SetHardwareKnob { .. }
            | DeviceCommand::OnDeviceMidiSync
            | DeviceCommand::OnDeviceMidiDelete(_)
            | DeviceCommand::OnDeviceMidiClearAll
            | DeviceCommand::OnDeviceMidiQuickSetup { .. }
            | DeviceCommand::AnswerPrompt { .. }
            | DeviceCommand::DiLooper(_)
            | DeviceCommand::Looper(_)
            | DeviceCommand::SetOutputRouting(_)
            | DeviceCommand::SetUsbAudioHighSpeed24Bit(_)
            | DeviceCommand::SetPcMirrorConfig(_)
            | DeviceCommand::RefreshPcMirrorDevices
            | DeviceCommand::ImportMaintenanceBackup(_)
            | DeviceCommand::ExportMaintenanceBackup(_)
            | DeviceCommand::Raw(_) => {
                // Hidden by Capabilities on Standalone; safely ignored if ever sent.
                return Ok(());
            }
        };

        self.rebuild_state();
        self.emit(DeviceEvent::StateChanged(delta));
        Ok(())
    }

    fn poll(&mut self) -> Option<DeviceEvent> {
        if let Some(rt) = &self.runtime {
            rt.engine.collect();
            if let Some((block, in_db, out_db)) = rt.engine.poll_spectrum() {
                self.events
                    .push_back(DeviceEvent::Spectrum(openrig_device::SpectrumFrame {
                        block,
                        in_db,
                        out_db,
                    }));
            }
            if self.last_meter_emit.elapsed() >= Duration::from_millis(33) {
                self.last_meter_emit = Instant::now();
                let in_p = rt.engine.telemetry.in_peak();
                let out_p = rt.engine.telemetry.out_peak();
                let tel = rt.route.telemetry();
                if tel.capture_rate > 0 {
                    self.audio_state.sample_rate_hz = tel.capture_rate;
                }
                self.audio_state.dsp_percent =
                    (rt.engine.telemetry.cpu_load() * 100.0).clamp(0.0, 100.0);
                self.audio_state.latency_ms = tel.estimated_latency_ms;
                self.events.push_back(DeviceEvent::Meters(MeterFrame {
                    input_peak: [in_p, in_p],
                    output_peak: [out_p, out_p],
                    block_gain_db: Vec::new(),
                    gate_open: Some(in_p > 0.015),
                    comp_io_db: None,
                    frozen: false,
                }));
            }
        }
        self.events.pop_front()
    }

    fn close(mut self: Box<Self>) {
        self.stop_audio();
    }

    fn export_preset(&self, slot: u16) -> Option<PresetBlob> {
        let entry = self.active_bank().presets.get(slot as usize)?;
        let bytes = serde_json::to_vec_pretty(&entry.live).ok()?;
        Some(PresetBlob {
            driver_id: "standalone".into(),
            format: openrig_fx::chain::FORMAT.into(),
            version: openrig_fx::chain::VERSION,
            bytes,
        })
    }

    fn import_snapshot(&self, snapshot: &RigSnapshot) -> Option<Translation> {
        let (_chain, translation) = translate_snapshot(snapshot);
        Some(translation)
    }
}
