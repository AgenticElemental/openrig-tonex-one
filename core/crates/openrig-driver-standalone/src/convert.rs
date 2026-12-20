//! Pure bidirectional conversion between `openrig_fx::Chain` and `openrig_device::RigState`,
//! plus cross-device [`RigSnapshot`] translation onto Standalone.

use std::collections::HashMap;

use openrig_device::{
    AssetRef, BlockId, BlockState, ChainState, Lane, LossSeverity, ModelRef, Param, ParamCurve,
    ParamId, ParamSpec, ParamUnit, RigSnapshot, SplitState, TempoDiv, Translation, TranslationLoss,
};
use openrig_fx::block::Family;
use openrig_fx::catalog;
use openrig_fx::chain::{AssetRef as FxAssetRef, Chain, ChainBlock, Lane as FxLane, SplitCfg};

/// Global parameter IDs exposed in `RigState::globals`.
pub const GLOBAL_INPUT_GAIN_DB: ParamId = 1;
pub const GLOBAL_MASTER_VOLUME: ParamId = 2;

pub fn to_device_lane(l: FxLane) -> Lane {
    match l {
        FxLane::Pre => Lane::Pre,
        FxLane::A => Lane::A,
        FxLane::B => Lane::B,
        FxLane::Post => Lane::Post,
    }
}

pub fn from_device_lane(l: Lane) -> FxLane {
    match l {
        Lane::Pre => FxLane::Pre,
        Lane::A => FxLane::A,
        Lane::B => FxLane::B,
        Lane::Post => FxLane::Post,
    }
}

pub fn to_device_tempo(sync: Option<&str>) -> Option<TempoDiv> {
    match sync? {
        "1/4" => Some(TempoDiv::Quarter),
        "1/8d" => Some(TempoDiv::DottedEighth),
        "1/8" => Some(TempoDiv::Eighth),
        "1/8t" => Some(TempoDiv::TripletEighth),
        "1/2" => Some(TempoDiv::Half),
        "1/16" => Some(TempoDiv::Sixteenth),
        _ => Some(TempoDiv::Free),
    }
}

pub fn from_device_tempo(div: TempoDiv) -> Option<String> {
    match div {
        TempoDiv::Free => None,
        TempoDiv::Quarter => Some("1/4".into()),
        TempoDiv::DottedEighth => Some("1/8d".into()),
        TempoDiv::Eighth => Some("1/8".into()),
        TempoDiv::TripletEighth => Some("1/8t".into()),
        TempoDiv::Half => Some("1/2".into()),
        TempoDiv::Sixteenth => Some("1/16".into()),
    }
}

pub fn family_label(family: Family) -> &'static str {
    match family {
        Family::Gate => "GATE",
        Family::Comp => "COMP",
        Family::Pitch => "PITCH",
        Family::Filter => "FILTER",
        Family::Drive => "DRIVE",
        Family::Drive2 => "BOOST / FUZZ",
        Family::Amp => "AMP",
        Family::Nam => "NAM",
        Family::Cab => "CAB",
        Family::Eq => "EQ",
        Family::Ext => "DYN EQ",
        Family::Mod => "MOD",
        Family::Mod2 => "MOD 2",
        Family::Delay => "DELAY",
        Family::Reverb => "REVERB",
        Family::Freeze => "FREEZE",
        Family::Feedback => "FEEDBACK",
        Family::Acoustic => "ACOUSTIC",
    }
}

pub fn to_device_split(s: SplitCfg) -> SplitState {
    let xover_hz = 80.0 * (4000.0f32 / 80.0).powf(s.xover_cc as f32 / 127.0);
    let level_db = |v: u8| {
        if v == 0 {
            -60.0
        } else {
            (v as f32 - 96.0) * (2.4 / 31.0)
        }
    };
    SplitState {
        enabled: s.enabled,
        crossover: s.crossover,
        crossover_hz: xover_hz,
        level_a_db: level_db(s.level_a),
        level_b_db: level_db(s.level_b),
        pan_a: (s.pan_a as f32 - 64.0) / 63.0,
        pan_b: (s.pan_b as f32 - 64.0) / 63.0,
        invert_b: s.invert_b,
        blend: s.blend_cc as f32 / 127.0,
    }
}

pub fn from_device_split(s: &SplitState) -> SplitCfg {
    let xover_norm = (s.crossover_hz.clamp(80.0, 4000.0) / 80.0).ln() / (4000.0f32 / 80.0).ln();
    let to_level = |db: f32| -> u8 {
        if db <= -59.5 {
            0
        } else {
            (96.0 + db * (31.0 / 2.4)).round().clamp(1.0, 127.0) as u8
        }
    };
    SplitCfg {
        enabled: s.enabled,
        crossover: s.crossover,
        xover_cc: (xover_norm * 127.0).round().clamp(0.0, 127.0) as u8,
        level_a: to_level(s.level_a_db),
        level_b: to_level(s.level_b_db),
        pan_a: (64.0 + s.pan_a.clamp(-1.0, 1.0) * 63.0).round().clamp(0.0, 127.0) as u8,
        pan_b: (64.0 + s.pan_b.clamp(-1.0, 1.0) * 63.0).round().clamp(0.0, 127.0) as u8,
        invert_b: s.invert_b,
        blend_cc: (s.blend.clamp(0.0, 1.0) * 127.0).round().clamp(0.0, 127.0) as u8,
    }
}

fn map_fx_unit(u: catalog::Unit) -> ParamUnit {
    match u {
        catalog::Unit::Percent | catalog::Unit::SignedPercent => ParamUnit::Percent,
        catalog::Unit::Db | catalog::Unit::SignedDb => ParamUnit::Db,
        catalog::Unit::Hz => ParamUnit::Hz,
        catalog::Unit::Ms | catalog::Unit::PlusMinusMs => ParamUnit::Ms,
        catalog::Unit::Seconds => ParamUnit::Seconds,
        catalog::Unit::Semitones => ParamUnit::Semitones,
        catalog::Unit::Cents => ParamUnit::Custom("cents".into()),
        catalog::Unit::Ratio => ParamUnit::Custom("ratio".into()),
        catalog::Unit::Q => ParamUnit::Custom("Q".into()),
        catalog::Unit::Degrees => ParamUnit::Custom("deg".into()),
        catalog::Unit::Inches => ParamUnit::Custom("in".into()),
    }
}

fn fx_param_to_device(idx: usize, spec: &catalog::ParamSpec, val: u8, saved: u8) -> Param {
    let (unit, curve, choices) = match spec.format {
        catalog::Format::Num { curve, unit, .. } => {
            let dc = match curve {
                catalog::Curve::Exp2 { .. } | catalog::Curve::LogMap { .. } => {
                    ParamCurve::Logarithmic
                }
                _ => ParamCurve::Linear,
            };
            (map_fx_unit(unit), dc, Vec::new())
        }
        catalog::Format::Steps { names, .. } => (
            ParamUnit::None,
            ParamCurve::Discrete,
            names.iter().map(|s| (*s).to_string()).collect(),
        ),
        catalog::Format::Range { .. } => (ParamUnit::Hz, ParamCurve::Linear, Vec::new()),
        catalog::Format::Split { .. } => (ParamUnit::Percent, ParamCurve::Linear, Vec::new()),
    };
    Param {
        id: idx as ParamId,
        spec: ParamSpec {
            label: spec.label.to_string(),
            min: 0.0,
            max: spec.max as f32,
            default: spec.default as f32,
            unit,
            curve,
            steps: Some(spec.max as u32),
            choices,
        },
        value: val as f32,
        saved: saved as f32,
    }
}

/// Convert a live [`Chain`] and its saved copy into an `openrig_device::ChainState`.
pub fn chain_to_device(
    live: &Chain,
    saved: &Chain,
    unsaved_types_map: &HashMap<BlockId, Vec<String>>,
) -> ChainState {
    let blocks = live
        .processing_order()
        .into_iter()
        .map(|b| {
            let saved_blk = saved.block(b.uid);
            let spec = catalog::model(&b.model);
            let cat = spec
                .map(|m| family_label(m.family).to_string())
                .or_else(|| b.family().map(|f| family_label(f).to_string()))
                .unwrap_or_else(|| "FX".into());

            let mut params = Vec::with_capacity(4);
            let mut has_tempo = false;
            if let Some(m) = spec {
                for (idx, pspec) in m.params.iter().enumerate() {
                    if pspec.hidden {
                        continue;
                    }
                    if pspec.tempo.is_some() {
                        has_tempo = true;
                    }
                    let sv = saved_blk
                        .filter(|sb| sb.model == b.model)
                        .map_or(pspec.default, |sb| sb.p[idx]);
                    params.push(fx_param_to_device(idx, pspec, b.p[idx], sv));
                }
            } else {
                for idx in 0..4 {
                    let sv = saved_blk.map_or(64, |sb| sb.p[idx]);
                    params.push(Param {
                        id: idx as ParamId,
                        spec: ParamSpec {
                            label: format!("Knob {}", idx + 1),
                            min: 0.0,
                            max: 127.0,
                            default: 64.0,
                            unit: ParamUnit::None,
                            curve: ParamCurve::Linear,
                            steps: Some(127),
                            choices: Vec::new(),
                        },
                        value: b.p[idx] as f32,
                        saved: sv as f32,
                    });
                }
            }

            let asset = b.assets.first().map(|a| AssetRef {
                role: a.role.clone(),
                name: a.name.clone(),
                sha256: a.sha256.clone(),
                path: a.path.clone(),
            });

            let fx_block = serde_json::to_value(b).ok();
            let saved_fx_block = saved_blk.and_then(|sb| serde_json::to_value(sb).ok());
            let allowed_families = [
                "gate", "comp", "drive", "drive2", "amp", "nam", "cab", "eq", "filter", "mod",
                "mod2", "pitch", "delay", "reverb", "acoustic", "freeze", "feedback",
            ]
            .iter()
            .map(|s| (*s).to_string())
            .collect();

            BlockState {
                id: b.uid,
                lane: to_device_lane(b.lane),
                category_label: cat,
                model: ModelRef::Fx { id: b.model.clone() },
                on: b.enabled,
                saved_on: saved_blk.map_or(b.enabled, |sb| sb.enabled),
                toggleable: true,
                draggable: true,
                params,
                tempo_div: if has_tempo {
                    Some(to_device_tempo(b.sync.as_deref()).unwrap_or(TempoDiv::Free))
                } else {
                    None
                },
                asset,
                asset_note: None,
                unsaved_types: unsaved_types_map.get(&b.uid).cloned().unwrap_or_default(),
                fx_block,
                saved_fx_block,
                locked: None,
                allowed_families,
                param_limits: Vec::new(),
            }
        })
        .collect();

    ChainState {
        split: Some(to_device_split(live.split)),
        blocks,
    }
}

/// Build global parameters (`Input Gain` and `Master Volume`).
pub fn globals_to_device(
    input_gain_db: f32,
    saved_input_gain_db: f32,
    volume: u8,
    saved_volume: u8,
) -> Vec<Param> {
    vec![
        Param {
            id: GLOBAL_INPUT_GAIN_DB,
            spec: ParamSpec {
                label: "Input Gain".into(),
                min: -24.0,
                max: 24.0,
                default: 0.0,
                unit: ParamUnit::Db,
                curve: ParamCurve::Linear,
                steps: None,
                choices: Vec::new(),
            },
            value: input_gain_db,
            saved: saved_input_gain_db,
        },
        Param {
            id: GLOBAL_MASTER_VOLUME,
            spec: ParamSpec {
                label: "Master Volume".into(),
                min: 0.0,
                max: 127.0,
                default: 64.0,
                unit: ParamUnit::None,
                curve: ParamCurve::Linear,
                steps: Some(127),
                choices: Vec::new(),
            },
            value: volume as f32,
            saved: saved_volume as f32,
        },
    ]
}

/// Resolve a `ModelRef` to an `openrig-fx` model id, falling back to a sensible stand-in if generic.
pub fn resolve_model_id(model: &ModelRef) -> (String, Option<TranslationLoss>) {
    match model {
        ModelRef::Fx { id } => {
            if let Some(spec) = catalog::model(id) {
                (spec.id.to_string(), None)
            } else {
                (
                    "drive.ts808".to_string(),
                    Some(TranslationLoss {
                        severity: LossSeverity::Approximated,
                        subject: id.clone(),
                        detail: format!("Unknown openrig-fx model '{id}'; substituted 'drive.ts808'."),
                    }),
                )
            }
        }
        ModelRef::Generic { category, id, name } => {
            let cat_lower = category.to_ascii_lowercase();
            let fallback = if cat_lower.contains("gate") {
                "gate.classic"
            } else if cat_lower.contains("comp") {
                "comp.opto"
            } else if cat_lower.contains("amp") {
                "amp.plexi"
            } else if cat_lower.contains("nam") {
                "nam.capture"
            } else if cat_lower.contains("cab") {
                "cab.marshall_4x12_gb"
            } else if cat_lower.contains("eq") {
                "eq.three_band"
            } else if cat_lower.contains("delay") {
                "delay.digital"
            } else if cat_lower.contains("rev") {
                "reverb.room"
            } else if cat_lower.contains("mod") {
                "mod.chorus"
            } else if cat_lower.contains("pitch") {
                "pitch.octave_down"
            } else if cat_lower.contains("filter") || cat_lower.contains("wah") {
                "filter.crybaby"
            } else {
                "drive.ts808"
            };
            (
                fallback.to_string(),
                Some(TranslationLoss {
                    severity: LossSeverity::Approximated,
                    subject: format!("{name} ({id})"),
                    detail: format!(
                        "Device-native model '{name}' ({id}) substituted with Standalone '{fallback}'."
                    ),
                }),
            )
        }
    }
}

/// Translate a device-neutral [`RigSnapshot`] (from any OpenRig driver) onto Standalone.
pub fn translate_snapshot(snapshot: &RigSnapshot) -> (Chain, Translation) {
    let mut losses = Vec::new();
    let mut blocks = Vec::with_capacity(snapshot.chain.blocks.len());

    for (idx, b) in snapshot.chain.blocks.iter().enumerate() {
        let (model_id, loss) = resolve_model_id(&b.model);
        if let Some(l) = loss {
            losses.push(l);
        }

        let mut p = catalog::model(&model_id)
            .map(|m| m.default_params())
            .unwrap_or([64; 4]);
        for param in &b.params {
            let pidx = param.id as usize;
            if pidx < 4 {
                let span = (param.spec.max - param.spec.min).abs();
                let cc = if (param.spec.min - 0.0).abs() < 1e-3 && (param.spec.max - 127.0).abs() < 1e-3 {
                    param.value.round().clamp(0.0, 127.0) as u8
                } else if span > 1e-6 {
                    let norm = ((param.value - param.spec.min) / span).clamp(0.0, 1.0);
                    (norm * 127.0).round() as u8
                } else {
                    64
                };
                p[pidx] = cc;
            }
        }

        let mut cb = ChainBlock::new(if b.id == 0 { idx as u32 + 1 } else { b.id }, model_id, p);
        cb.enabled = b.on;
        cb.lane = from_device_lane(b.lane);
        if let Some(div) = b.tempo_div {
            cb.sync = from_device_tempo(div);
        }
        if let Some(a) = &b.asset {
            cb.assets.push(FxAssetRef {
                role: a.role.clone(),
                name: a.name.clone(),
                sha256: a.sha256.clone(),
                path: a.path.clone(),
            });
        }
        blocks.push(cb);
    }

    let split = snapshot
        .chain
        .split
        .as_ref()
        .map(from_device_split)
        .unwrap_or_default();

    let chain = Chain {
        name: snapshot.name.clone(),
        blocks,
        split,
        bpm: Some(120.0),
        ..Chain::default()
    };

    let empty_unsaved = HashMap::new();
    let translated_chain = chain_to_device(&chain, &chain, &empty_unsaved);
    let translated_globals = globals_to_device(0.0, 0.0, chain.volume, chain.volume);

    let translation = Translation {
        chain: translated_chain,
        globals: translated_globals,
        losses,
    };

    (chain, translation)
}
