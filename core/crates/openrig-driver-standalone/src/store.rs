//! Multi-setlist persistence, curated factory banks, and portable bundle import/export
//! (`.orpreset`, `.orsetlist`, `.orbackup`) for the Standalone driver.

use std::path::{Path, PathBuf};

use anyhow::{anyhow, Context, Result};
use openrig_fx::bundle::{Backup, Bundle, Payload, Setlist};
use openrig_fx::catalog;
use openrig_fx::chain::{Chain, ChainBlock};

/// Curated Showcase setlist built entirely from built-in `openrig-fx` amps, cabs, and FX.
pub fn showcase_presets() -> Vec<Chain> {
    let make = |name: &str, bpm: Option<f32>, specs: &[(&str, bool, [u8; 4])]| -> Chain {
        let blocks = specs
            .iter()
            .enumerate()
            .map(|(i, (id, on, p))| {
                let mut b = ChainBlock::new(i as u32 + 1, *id, *p);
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
    let d = |id: &str| catalog::model(id).map(|m| m.default_params()).unwrap_or([64; 4]);

    vec![
        make(
            "Glassy Thump Clean",
            Some(104.0),
            &[
                ("comp.vca", true, [74, 68, 84, 64]),
                ("amp.jc120", true, [38, 72, 74, 64]),
                ("cab.jc120_2x12", true, [34, 112, 66, 0]),
                ("eq.param10", true, [64, 64, 64, 64]),
                ("mod.tri_chorus", true, [22, 42, 34, 18]),
                ("delay.digital", true, [76, 34, 24, 92]),
                ("reverb.studio_plate", true, [58, 48, 32, 92]),
            ],
        ),
        make(
            "8-String Djent",
            Some(132.0),
            &[
                ("gate.hard_metal", true, [58, 18, 16, 0]),
                ("drive.ts808", true, [14, 84, 96, 0]),
                ("amp.diezel_vh4", true, [82, 58, 76, 64]),
                ("cab.mesa_4x12_v30", true, [54, 88, 64, 0]),
                ("eq.param10", true, [64, 64, 64, 64]),
                ("reverb.room", false, d("reverb.room")),
            ],
        ),
        make(
            "Texas Blues Strat",
            Some(92.0),
            &[
                ("gate.classic", true, d("gate.classic")),
                ("drive.ts808", true, [44, 72, 68, 64]),
                ("amp.twin", true, [58, 74, 66, 64]),
                ("cab.twin_2x12", true, [38, 98, 64, 0]),
                ("reverb.spring", true, [42, 54, 34, 72]),
            ],
        ),
        make(
            "British Crunch",
            Some(118.0),
            &[
                ("gate.classic", true, d("gate.classic")),
                ("drive.klon", true, [36, 68, 78, 64]),
                ("amp.plexi", true, [72, 66, 64, 64]),
                ("cab.marshall_4x12_gb", true, [42, 94, 64, 0]),
                ("delay.tape", true, [62, 36, 26, 78]),
                ("reverb.room", true, [36, 46, 24, 82]),
            ],
        ),
        make(
            "Liquid Fusion Lead",
            Some(112.0),
            &[
                ("gate.classic", true, d("gate.classic")),
                ("comp.opto", true, [56, 64, 64, 64]),
                ("drive.klon", true, [48, 66, 72, 64]),
                ("amp.jcm800", true, [78, 64, 70, 64]),
                ("cab.marshall_4x12_t75", true, [44, 92, 64, 0]),
                ("delay.analog", true, [68, 44, 34, 76]),
                ("reverb.hall", true, [64, 52, 36, 84]),
            ],
        ),
        make(
            "Shimmer Swell Pad",
            Some(76.0),
            &[
                ("comp.opto", true, [68, 66, 72, 64]),
                ("amp.ac30", true, [36, 70, 68, 64]),
                ("cab.ac30_2x12", true, [34, 108, 64, 0]),
                ("mod.chorus", true, [30, 56, 46, 64]),
                ("delay.reverse", true, [74, 54, 48, 86]),
                ("reverb.shimmer", true, [82, 72, 54, 90]),
            ],
        ),
        make(
            "Modern High-Gain",
            Some(140.0),
            &[
                ("gate.hard_metal", true, [60, 20, 18, 0]),
                ("drive.sd1", true, [18, 78, 92, 64]),
                ("amp.rectifier", true, [84, 60, 74, 64]),
                ("cab.mesa_4x12_v30", true, [50, 90, 64, 0]),
                ("eq.graphic7", true, [64, 64, 64, 64]),
                ("delay.digital", false, d("delay.digital")),
            ],
        ),
        make(
            "Funky Auto-Wah",
            Some(108.0),
            &[
                ("comp.vca", true, [72, 70, 80, 64]),
                ("filter.auto_wah", true, d("filter.auto_wah")),
                ("amp.twin", true, [40, 72, 70, 64]),
                ("cab.twin_2x12", true, [40, 104, 64, 0]),
                ("reverb.room", true, [30, 40, 22, 80]),
            ],
        ),
    ]
}

fn store_path(data_dir: &Path) -> PathBuf {
    data_dir.join("standalone_setlists.json")
}

fn imported_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("imported")
}

/// Load saved Standalone setlists from `<data_dir>/standalone_setlists.json`.
pub fn load_library(data_dir: &Path) -> Option<(Vec<Setlist>, usize)> {
    let text = std::fs::read_to_string(store_path(data_dir)).ok()?;
    let backup: Backup = serde_json::from_str(&text).ok()?;
    if backup.setlists.is_empty() {
        return None;
    }
    let active = backup.active_setlist.min(backup.setlists.len() - 1);
    Some((backup.setlists, active))
}

/// Save Standalone setlists atomically to `<data_dir>/standalone_setlists.json`.
pub fn save_library(data_dir: &Path, setlists: &[Setlist], active_setlist: usize) -> Result<()> {
    std::fs::create_dir_all(data_dir)?;
    let backup = Backup {
        setlists: setlists.to_vec(),
        active_setlist: active_setlist.min(setlists.len().saturating_sub(1)),
        favorites: Vec::new(),
        settings: Default::default(),
    };
    let json = serde_json::to_string_pretty(&backup)?;
    let target = store_path(data_dir);
    let tmp = target.with_extension("json.tmp");
    std::fs::write(&tmp, json.as_bytes())?;
    let _ = std::fs::rename(&tmp, &target).or_else(|_| {
        let _ = std::fs::remove_file(&target);
        std::fs::rename(&tmp, &target)
    });
    Ok(())
}

/// Export a single preset to `.orpreset` (with embedded NAM captures and IRs).
pub fn export_preset_file(chain: &Chain, path: &Path) -> Result<usize> {
    let mut bundle = Bundle::new(
        format!("OpenRig {}", env!("CARGO_PKG_VERSION")),
        Payload::Preset {
            preset: chain.clone(),
        },
    );
    let report = bundle.embed(|p| std::fs::read(p));
    let json = bundle.to_json();
    std::fs::write(path, json.as_bytes())
        .with_context(|| format!("writing {}", path.display()))?;
    Ok(report.files)
}

/// Export a setlist to `.orsetlist` (with embedded NAM captures and IRs).
pub fn export_setlist_file(setlist: &Setlist, path: &Path) -> Result<usize> {
    let mut bundle = Bundle::new(
        format!("OpenRig {}", env!("CARGO_PKG_VERSION")),
        Payload::Setlist {
            setlist: setlist.clone(),
        },
    );
    let report = bundle.embed(|p| std::fs::read(p));
    let json = bundle.to_json();
    std::fs::write(path, json.as_bytes())
        .with_context(|| format!("writing {}", path.display()))?;
    Ok(report.files)
}

/// Export all setlists to `.orbackup` (with embedded NAM captures and IRs).
pub fn export_backup_file(setlists: &[Setlist], active_setlist: usize, path: &Path) -> Result<usize> {
    let mut bundle = Bundle::new(
        format!("OpenRig {}", env!("CARGO_PKG_VERSION")),
        Payload::Backup {
            backup: Backup {
                setlists: setlists.to_vec(),
                active_setlist,
                favorites: Vec::new(),
                settings: Default::default(),
            },
        },
    );
    let report = bundle.embed(|p| std::fs::read(p));
    let json = bundle.to_json();
    std::fs::write(path, json.as_bytes())
        .with_context(|| format!("writing {}", path.display()))?;
    Ok(report.files)
}

/// Import any OpenRig bundle (`.orpreset`, `.orsetlist`, `.orbackup`) or bare `openrig-chain` JSON.
pub fn import_bundle_file(path: &Path, data_dir: Option<&Path>) -> Result<(Payload, usize)> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("reading {}", path.display()))?;

    if let Ok(mut bundle) = Bundle::from_json(&text) {
        let written = if let Some(dir) = data_dir {
            bundle
                .unpack(&imported_dir(dir))
                .map(|r| r.written)
                .unwrap_or(0)
        } else {
            bundle.forget_paths();
            0
        };
        return Ok((bundle.payload, written));
    }

    // Fallback: bare Chain JSON (e.g. from SharedLibrary or export_preset).
    if let Ok(chain) = Chain::from_json(&text) {
        return Ok((Payload::Preset { preset: chain }, 0));
    }

    Err(anyhow!(
        "Unrecognized preset or bundle format in {}",
        path.file_name().and_then(|s| s.to_str()).unwrap_or("file")
    ))
}
