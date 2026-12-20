//! OpenRig Standalone fallback driver (`openrig-device`).
//!
//! Always available when no physical guitar pedal is connected or selected. Runs pure-Rust
//! `openrig-fx` chains over `openrig-audio`, with zero UI (`egui`) dependencies so it can be
//! verified headlessly in CI and embedded into any OpenRig host shell.

#![forbid(unsafe_code)]

pub mod convert;
pub mod session;
pub mod store;

use std::path::PathBuf;

use anyhow::Result;
use openrig_device::{
    Capabilities, Candidate, Driver, DriverInfo, PortSnapshot, RigState, Session, WakeFn,
};
use openrig_fx::catalog;
use openrig_fx::chain::ChainBlock;
use openrig_fx::Chain;

pub use session::{standalone_capabilities, StandaloneSession};

/// Built-in starter rigs for a fresh Standalone session.
pub fn starter_presets() -> Vec<Chain> {
    let make = |name: &str, bpm: Option<f32>, specs: &[(&str, bool)]| -> Chain {
        let blocks = specs
            .iter()
            .enumerate()
            .map(|(i, (id, on))| {
                let p = catalog::model(id)
                    .map(|m| m.default_params())
                    .unwrap_or([64; 4]);
                let mut b = ChainBlock::new(i as u32 + 1, *id, p);
                b.enabled = *on;
                b
            })
            .collect();
        Chain {
            name: name.into(),
            blocks,
            bpm,
            ..Chain::default()
        }
    };

    vec![
        make(
            "Clean Twin",
            Some(100.0),
            &[
                ("gate.classic", true),
                ("comp.opto", true),
                ("amp.twin", true),
                ("cab.twin_2x12", true),
                ("mod.chorus", false),
                ("delay.tape", true),
                ("reverb.spring", true),
            ],
        ),
        make(
            "Edge of Breakup",
            Some(110.0),
            &[
                ("gate.classic", true),
                ("drive.klon", true),
                ("amp.ac30", true),
                ("cab.ac30_2x12", true),
                ("delay.digital", false),
                ("reverb.room", true),
            ],
        ),
        make(
            "Plexi Crunch",
            Some(120.0),
            &[
                ("gate.classic", true),
                ("drive.ts808", false),
                ("amp.plexi", true),
                ("cab.marshall_4x12_gb", true),
                ("reverb.studio_plate", true),
            ],
        ),
        make(
            "800 Lead",
            Some(120.0),
            &[
                ("gate.classic", true),
                ("drive.ts808", true),
                ("amp.jcm800", true),
                ("cab.marshall_4x12_t75", true),
                ("delay.digital", true),
                ("reverb.hall", true),
            ],
        ),
        make(
            "Ambient Cloud",
            Some(82.0),
            &[
                ("comp.opto", true),
                ("amp.jc120", true),
                ("cab.jc120_2x12", true),
                ("mod.tri_chorus", true),
                ("delay.reverse", true),
                ("reverb.cloud", true),
            ],
        ),
        make(
            "My NAM Capture",
            Some(120.0),
            &[
                ("gate.classic", true),
                ("nam.capture", true),
                ("cab.custom", true),
                ("eq.three_band", false),
                ("delay.digital", false),
                ("reverb.room", true),
            ],
        ),
    ]
}

/// The compiled-in Standalone virtual driver (fallback when no physical hardware is selected).
#[derive(Debug, Default)]
pub struct StandaloneDriver {
    data_dir: Option<PathBuf>,
}

impl StandaloneDriver {
    pub fn new() -> Self {
        Self { data_dir: None }
    }

    /// Create a Standalone driver that persists setlists and imported assets in `data_dir`.
    pub fn with_data_dir(data_dir: PathBuf) -> Self {
        Self {
            data_dir: Some(data_dir),
        }
    }
}

impl Driver for StandaloneDriver {
    fn info(&self) -> DriverInfo {
        DriverInfo {
            id: "standalone",
            display_name: "Standalone",
            vendor: "OpenRig",
            is_fallback: true,
            supports_offline_demo: true,
        }
    }

    fn probe(&self, _ports: &PortSnapshot) -> Vec<Candidate> {
        vec![Candidate {
            driver_id: "standalone".into(),
            instance_key: "local".into(),
            label: "Standalone".into(),
            detail: Some("PC Audio Engine (openrig-fx)".into()),
            is_virtual: true,
        }]
    }

    fn connect(&self, _candidate: &Candidate, wake: WakeFn) -> Result<Box<dyn Session>> {
        if let Some(dir) = &self.data_dir {
            Ok(Box::new(StandaloneSession::open_with_storage(
                dir.clone(),
                wake,
            )))
        } else {
            Ok(Box::new(StandaloneSession::new(
                "Starter Rigs".into(),
                starter_presets(),
                wake,
            )))
        }
    }

    fn demo_state(&self) -> Option<(Capabilities, RigState)> {
        let session = StandaloneSession::new(
            "Starter Rigs".into(),
            starter_presets(),
            openrig_device::driver::noop_wake(),
        );
        Some((session.capabilities().clone(), session.state().clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openrig_device::driver::noop_wake;
    use openrig_device::testkit::{assert_driver_conformance, assert_session_conformance};
    use openrig_device::{
        AbSlot, DeviceCommand, Lane, LossSeverity, ModelRef, RigSnapshot, TempoDiv,
    };

    #[test]
    fn standalone_passes_openrig_device_conformance() {
        let driver = StandaloneDriver::new();
        assert_driver_conformance(&driver);
        let candidate = driver.probe(&PortSnapshot::default()).pop().unwrap();
        let session = driver.connect(&candidate, noop_wake()).unwrap();
        assert_session_conformance(session);
    }

    #[test]
    fn per_type_settings_and_undo_redo_and_save_work() {
        let driver = StandaloneDriver::new();
        let c = driver.probe(&PortSnapshot::default()).pop().unwrap();
        let mut session = driver.connect(&c, noop_wake()).unwrap();

        // Pick "Edge of Breakup" (slot 1) where block 2 is drive.klon.
        session.send(DeviceCommand::SelectPreset(1)).unwrap();
        let drive_id = session
            .state()
            .chain
            .blocks
            .iter()
            .find(|b| b.category_label == "DRIVE")
            .unwrap()
            .id;

        // Tweak drive knob 0 to 99, switch to drive.ts808, then back to drive.klon.
        session
            .send(DeviceCommand::SetParam {
                block: drive_id,
                param: 0,
                value: 99.0,
            })
            .unwrap();
        session
            .send(DeviceCommand::ChangeModel {
                block: drive_id,
                model: ModelRef::Fx {
                    id: "drive.ts808".into(),
                },
            })
            .unwrap();

        let blk = session
            .state()
            .chain
            .blocks
            .iter()
            .find(|b| b.id == drive_id)
            .unwrap();
        assert_eq!(blk.model, ModelRef::Fx { id: "drive.ts808".into() });
        assert!(blk.unsaved_types.contains(&"drive.klon".to_string()));

        // Switch back to drive.klon: remembered 99.0 must return!
        session
            .send(DeviceCommand::ChangeModel {
                block: drive_id,
                model: ModelRef::Fx {
                    id: "drive.klon".into(),
                },
            })
            .unwrap();
        let blk = session
            .state()
            .chain
            .blocks
            .iter()
            .find(|b| b.id == drive_id)
            .unwrap();
        assert!((blk.params[0].value - 99.0).abs() < 0.01);

        // Undo returns to drive.ts808; Redo returns to drive.klon.
        session.send(DeviceCommand::Undo).unwrap();
        let blk = session
            .state()
            .chain
            .blocks
            .iter()
            .find(|b| b.id == drive_id)
            .unwrap();
        assert_eq!(blk.model, ModelRef::Fx { id: "drive.ts808".into() });
        session.send(DeviceCommand::Redo).unwrap();
        let blk = session
            .state()
            .chain
            .blocks
            .iter()
            .find(|b| b.id == drive_id)
            .unwrap();
        assert_eq!(blk.model, ModelRef::Fx { id: "drive.klon".into() });

        // Save clears dirty state.
        session.send(DeviceCommand::SavePreset(1)).unwrap();
        assert!(!session.state().has_unsaved_changes());

        session.close();
    }

    #[test]
    fn add_remove_move_and_tempo_sync_and_ab_work() {
        let driver = StandaloneDriver::new();
        let c = driver.probe(&PortSnapshot::default()).pop().unwrap();
        let mut session = driver.connect(&c, noop_wake()).unwrap();

        let initial_count = session.state().chain.blocks.len();
        session
            .send(DeviceCommand::AddBlock {
                lane: Lane::Post,
                index: initial_count,
                model: ModelRef::Fx {
                    id: "delay.reverse".into(),
                },
            })
            .unwrap();
        assert_eq!(session.state().chain.blocks.len(), initial_count + 1);

        let added_id = session.state().chain.blocks.last().unwrap().id;
        session
            .send(DeviceCommand::SetBlockTempoDiv {
                block: added_id,
                div: TempoDiv::DottedEighth,
            })
            .unwrap();
        session.send(DeviceCommand::SetTempoBpm(140.0)).unwrap();
        assert_eq!(session.state().tempo_bpm, Some(140.0));

        // A/B compares against saved snapshot (without the added block).
        session.send(DeviceCommand::SetAb(AbSlot::B)).unwrap();
        assert_eq!(session.state().chain.blocks.len(), initial_count);
        session.send(DeviceCommand::SetAb(AbSlot::A)).unwrap();
        assert_eq!(session.state().chain.blocks.len(), initial_count + 1);

        // Remove block.
        session.send(DeviceCommand::RemoveBlock(added_id)).unwrap();
        assert_eq!(session.state().chain.blocks.len(), initial_count);

        // Export preset produces valid openrig-chain JSON.
        let blob = session.export_preset(0).expect("export_preset");
        assert_eq!(blob.format, "openrig-chain");
        let parsed = Chain::from_json(std::str::from_utf8(&blob.bytes).unwrap()).unwrap();
        assert_eq!(parsed.name, "Clean Twin");

        session.close();
    }

    #[test]
    fn import_snapshot_translates_generic_pedal_blocks_with_loss_report() {
        let driver = StandaloneDriver::new();
        let c = driver.probe(&PortSnapshot::default()).pop().unwrap();
        let session = driver.connect(&c, noop_wake()).unwrap();

        let snap = RigSnapshot {
            source_driver: "other-pedal".into(),
            name: "Imported Lead".into(),
            notes: String::new(),
            chain: openrig_device::ChainState {
                split: None,
                blocks: vec![openrig_device::BlockState {
                    id: 7,
                    lane: Lane::Pre,
                    category_label: "AMP".into(),
                    model: ModelRef::Generic {
                        category: "Amp".into(),
                        id: "custom.brit".into(),
                        name: "Brit Lead".into(),
                    },
                    on: true,
                    saved_on: true,
                    toggleable: true,
                    draggable: true,
                    params: Vec::new(),
                    tempo_div: None,
                    asset: None,
                    asset_note: None,
                    unsaved_types: Vec::new(),
                    fx_block: None,
                    saved_fx_block: None,
                    locked: None,
                    allowed_families: Vec::new(),
                    param_limits: Vec::new(),
                }],
            },
            globals: Vec::new(),
        };

        let tr = session.import_snapshot(&snap).expect("import_snapshot");
        assert_eq!(tr.chain.blocks.len(), 1);
        assert_eq!(
            tr.chain.blocks[0].model,
            ModelRef::Fx {
                id: "amp.plexi".into()
            }
        );
        assert_eq!(tr.losses.len(), 1);
        assert_eq!(tr.losses[0].severity, LossSeverity::Approximated);

        session.close();
    }
}
