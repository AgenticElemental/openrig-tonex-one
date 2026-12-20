//! Audio Freeze (`freeze_process`): captures a grain of the guitar and sustains it as a pad.
//! Only the sub-model's lowest bit counts (0 = Latch, 1 = Momentary).

use super::*;
use crate::catalog::{Extras, Fallback, Family, ModelSpec, UiExtra};

const PARAMS: [ParamSpec; 4] = [
    p("Pad Level", "Pad", pct(0.0, 150.0)),
    // 5 ms .. 1.5 s and 20 ms .. 3 s.
    p("Rise", "Rise", num(Curve::Exp2 { base: 5.0, oct: 8.2288, div: 127.0, pow2: Pow2::Freeze }, Unit::Ms)),
    p("Fall", "Fall", num(Curve::Exp2 { base: 20.0, oct: 7.2288, div: 127.0, pow2: Pow2::Freeze }, Unit::Ms)),
    // One-pole `0.07 + 0.88 t²`.
    p("Tone", "Tone", hz_of(Curve::Poly { lo: 0.07, span: 0.88, a: 0.0, b: 1.0 })),
];

const LATCH: Extras = Extras { ui: &[UiExtra::FreezeTrigger { momentary: false }], ..Extras::NONE };
const HOLD: Extras = Extras { ui: &[UiExtra::FreezeTrigger { momentary: true }], ..Extras::NONE };

const MODELS: [ModelSpec; 4] = [
    ModelSpec::new(
        Family::Freeze,
        0,
        "freeze.latch",
        "Latch (Tap to Hold)",
        "Freeze (Latch)",
        "Tap to freeze what you are playing into an endless pad, tap again to let it fade.",
        PARAMS,
    )
    .defaults([96, 24, 56, 86])
    .extras(LATCH)
    .presets(&[preset("Ambient Organ Pad (Latch)", [96, 42, 72, 74]), preset("Instant Chord Hold (Latch)", [92, 14, 48, 96])]),
    ModelSpec::new(
        Family::Freeze,
        1,
        "freeze.momentary",
        "Momentary (Hold to Sustain)",
        "Freeze (Hold)",
        "The pad sustains only while the trigger is held: swells under a solo, gone on release.",
        PARAMS,
    )
    .defaults([100, 32, 60, 82])
    .extras(HOLD)
    .presets(&[preset("Momentary Sustain Swell", [100, 32, 60, 82])]),
    ModelSpec::new(
        Family::Freeze,
        2,
        "freeze.auto_swell",
        "Auto Swell",
        "Auto Swell",
        "Automatic envelope volume swell that fades in each picked note or chord like a violin bow.",
        [
            knob("Sensitivity", "Sens"),
            p("Attack", "Attack", num(Curve::Exp2 { base: 20.0, oct: 6.643856, div: 127.0, pow2: Pow2::Fast }, Unit::Ms)),
            knob("Tone", "Tone"),
            knob("Mix", "Mix"),
        ],
    )
    .circuit(1)
    .defaults([56, 52, 96, 127])
    .presets(&[preset("Slow Violin Swell", [56, 52, 96, 127]), preset("Quick Pad Bloom", [48, 32, 84, 127])]),
    ModelSpec::new(
        Family::Freeze,
        3,
        "freeze.micro_looper",
        "Sample Grabber",
        "Sample Grab",
        "Micro-looper that grabs short grains and loops them with variable clock pitch and slip.",
        [
            p("Length", "Len", num(Curve::Exp2 { base: 15.0, oct: 6.058894, div: 127.0, pow2: Pow2::Fast }, Unit::Ms)),
            p("Clock / Pitch", "Pitch", num(Curve::Lin { lo: -12.0, step: 24.0 / 127.0 }, Unit::Semitones)),
            knob("Scrub / Slip", "Scrub"),
            knob("Mix", "Mix"),
        ],
    )
    .circuit(2)
    .defaults([64, 64, 48, 72])
    .presets(&[preset("Stutter Micro Loop", [64, 64, 48, 72]), preset("Octave Up Shimmer Grain", [48, 127, 60, 80])]),
];

pub(super) const FAMILY: FamilySpec =
    FamilySpec { family: Family::Freeze, name: "Audio Freeze", default_sub: 0, mix_param: None, fallback: Fallback::Sub(0), models: &MODELS };
