//! The MIDI each control sends, and what a host's messages mean for a control's light or value.

use crate::model::{Channel, Continuous, PadAction, Range};

fn status(kind: u8, channel: Channel) -> u8 {
    kind | (channel.clamp(1, 16) - 1)
}

/// The messages a pad sends going on (`on`) or off. Program Change and page actions send only
/// going on; a CC pad sends its off value, a note pad a Note Off.
pub fn pad(action: &PadAction, on: bool) -> Vec<Vec<u8>> {
    match *action {
        PadAction::Cc { channel, cc, on: v_on, off } => vec![vec![status(0xB0, channel), cc & 0x7F, (if on { v_on } else { off }) & 0x7F]],
        PadAction::Note { channel, note, velocity } => {
            if on {
                vec![vec![status(0x90, channel), note & 0x7F, velocity.clamp(1, 127)]]
            } else {
                vec![vec![status(0x80, channel), note & 0x7F, 0]]
            }
        }
        PadAction::Program { channel, program, bank } if on => {
            let mut out = Vec::new();
            if let Some(b) = bank {
                out.push(vec![status(0xB0, channel), 0, ((b >> 7) & 0x7F) as u8]);
                out.push(vec![status(0xB0, channel), 32, (b & 0x7F) as u8]);
            }
            out.push(vec![status(0xC0, channel), program & 0x7F]);
            out
        }
        _ => Vec::new(),
    }
}

/// The messages that set `target` to `raw` (14-bit: MSB then LSB, as the spec orders them).
pub fn continuous(target: &Continuous, raw: u16) -> Vec<Vec<u8>> {
    let raw = raw.min(target.max_raw());
    match *target {
        Continuous::Cc { channel, cc, hires } if hires && cc < 32 => vec![
            vec![status(0xB0, channel), cc, ((raw >> 7) & 0x7F) as u8],
            vec![status(0xB0, channel), cc + 32, (raw & 0x7F) as u8],
        ],
        Continuous::Cc { channel, cc, .. } => vec![vec![status(0xB0, channel), cc & 0x7F, (raw & 0x7F) as u8]],
        Continuous::PitchBend { channel } => vec![vec![status(0xE0, channel), (raw & 0x7F) as u8, ((raw >> 7) & 0x7F) as u8]],
        Continuous::Pressure { channel } => vec![vec![status(0xD0, channel), (raw & 0x7F) as u8]],
    }
}

/// What a host's message says about a pad: lit or not.
pub fn pad_feedback(action: &PadAction, msg: &[u8]) -> Option<bool> {
    let (&st, data) = msg.split_first()?;
    let (kind, chn) = (st & 0xF0, (st & 0x0F) + 1);
    match *action {
        PadAction::Cc { channel, cc, on, off } if kind == 0xB0 && chn == channel && data.first() == Some(&cc) => {
            let v = *data.get(1)?;
            Some(if on == off { v > 0 } else if on > off { u16::from(v) * 2 >= u16::from(on) + u16::from(off) } else { u16::from(v) * 2 <= u16::from(on) + u16::from(off) })
        }
        PadAction::Note { channel, note, .. } if chn == channel && data.first() == Some(&note) => match kind {
            0x90 => Some(data.get(1).is_some_and(|&v| v > 0)),
            0x80 => Some(false),
            _ => None,
        },
        PadAction::Program { channel, program, .. } if kind == 0xC0 && chn == channel => Some(data.first() == Some(&program)),
        _ => None,
    }
}

/// What a host's message says about a continuous control: its new raw value. `prev` is the
/// current raw value (a 14-bit controller's MSB keeps the old LSB until the LSB arrives).
pub fn continuous_feedback(target: &Continuous, prev: u16, msg: &[u8]) -> Option<u16> {
    let (&st, data) = msg.split_first()?;
    let (kind, chn) = (st & 0xF0, (st & 0x0F) + 1);
    if chn != target.channel() {
        return None;
    }
    match *target {
        Continuous::Cc { cc, hires, .. } if kind == 0xB0 => {
            let (n, v) = (*data.first()?, u16::from(*data.get(1)?));
            if hires && cc < 32 {
                if n == cc {
                    Some((v << 7) | (prev & 0x7F))
                } else if n == cc + 32 {
                    Some((prev & !0x7F) | v)
                } else {
                    None
                }
            } else {
                (n == cc).then_some(v)
            }
        }
        Continuous::PitchBend { .. } if kind == 0xE0 => Some(u16::from(*data.first()?) | (u16::from(*data.get(1)?) << 7)),
        Continuous::Pressure { .. } if kind == 0xD0 => Some(u16::from(*data.first()?)),
        _ => None,
    }
}

/// A short description of what a pad sends ("CC 20", "Note C3 (60)", "PC 5"), for captions.
pub fn describe_pad(action: &PadAction) -> String {
    let chan = |c: Channel| if c == 1 { String::new() } else { format!(" · ch {c}") };
    match *action {
        PadAction::Cc { channel, cc, .. } => format!("CC {cc}{}", chan(channel)),
        PadAction::Note { channel, note, .. } => format!("{}{}", note_name(note), chan(channel)),
        PadAction::Program { channel, program, bank } => match bank {
            Some(b) => format!("PC {} · bank {b}{}", u16::from(program) + 1, chan(channel)),
            None => format!("PC {}{}", u16::from(program) + 1, chan(channel)),
        },
        PadAction::Page { target } => match target {
            crate::model::PageTarget::Next => "Next page".into(),
            crate::model::PageTarget::Previous => "Previous page".into(),
            crate::model::PageTarget::Page { index } => format!("Page {}", index + 1),
        },
        PadAction::Nothing => String::new(),
    }
}

pub fn describe_continuous(t: &Continuous) -> String {
    let chan = |c: Channel| if c == 1 { String::new() } else { format!(" · ch {c}") };
    match *t {
        Continuous::Cc { channel, cc, hires } => format!("CC {cc}{}{}", if hires && cc < 32 { " 14-bit" } else { "" }, chan(channel)),
        Continuous::PitchBend { channel } => format!("Pitch bend{}", chan(channel)),
        Continuous::Pressure { channel } => format!("Pressure{}", chan(channel)),
    }
}

/// A value as shown on a control: raw for 7-bit, percent-like for 14-bit, signed for pitch bend.
pub fn format_value(t: &Continuous, range: &Range, raw: u16) -> String {
    match t {
        Continuous::PitchBend { .. } => format!("{:+}", i32::from(raw) - 8192),
        _ if t.max_raw() > 127 => format!("{raw}"),
        _ => {
            let _ = range;
            format!("{raw}")
        }
    }
}

const NOTE_NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];

/// `C3 (60)`: middle C is C3, as most DAWs and hosts name it.
pub fn note_name(n: u8) -> String {
    format!("{}{} ({n})", NOTE_NAMES[usize::from(n % 12)], i32::from(n / 12) - 2)
}

/// Common controller names, for the CC picker.
pub fn cc_name(cc: u8) -> Option<&'static str> {
    Some(match cc {
        0 => "Bank select",
        1 => "Modulation",
        2 => "Breath",
        4 => "Foot controller",
        5 => "Portamento time",
        7 => "Volume",
        8 => "Balance",
        10 => "Pan",
        11 => "Expression",
        32 => "Bank select LSB",
        64 => "Sustain",
        65 => "Portamento",
        66 => "Sostenuto",
        67 => "Soft pedal",
        71 => "Resonance",
        74 => "Cutoff",
        91 => "Reverb",
        93 => "Chorus",
        120 => "All sound off",
        121 => "Reset controllers",
        123 => "All notes off",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pads_send_what_they_say() {
        let cc = PadAction::Cc { channel: 1, cc: 20, on: 127, off: 0 };
        assert_eq!(pad(&cc, true), vec![vec![0xB0, 20, 127]]);
        assert_eq!(pad(&cc, false), vec![vec![0xB0, 20, 0]]);
        let note = PadAction::Note { channel: 10, note: 36, velocity: 100 };
        assert_eq!(pad(&note, true), vec![vec![0x99, 36, 100]]);
        assert_eq!(pad(&note, false), vec![vec![0x89, 36, 0]]);
        let pc = PadAction::Program { channel: 2, program: 4, bank: Some(130) };
        assert_eq!(pad(&pc, true), vec![vec![0xB1, 0, 1], vec![0xB1, 32, 2], vec![0xC1, 4]]);
        assert!(pad(&pc, false).is_empty());
    }

    #[test]
    fn fourteen_bit_and_pitch_bend() {
        let hi = Continuous::Cc { channel: 1, cc: 1, hires: true };
        assert_eq!(continuous(&hi, 16383), vec![vec![0xB0, 1, 127], vec![0xB0, 33, 127]]);
        assert_eq!(continuous(&hi, 200), vec![vec![0xB0, 1, 1], vec![0xB0, 33, 72]]);
        let pb = Continuous::PitchBend { channel: 3 };
        assert_eq!(continuous(&pb, 8192), vec![vec![0xE2, 0, 64]]);
        // 7-bit can't exceed 127.
        assert_eq!(continuous(&Continuous::Cc { channel: 1, cc: 7, hires: false }, 500), vec![vec![0xB0, 7, 127]]);
    }

    #[test]
    fn host_feedback_lights_pads() {
        let cc = PadAction::Cc { channel: 1, cc: 20, on: 127, off: 0 };
        assert_eq!(pad_feedback(&cc, &[0xB0, 20, 127]), Some(true));
        assert_eq!(pad_feedback(&cc, &[0xB0, 20, 10]), Some(false));
        assert_eq!(pad_feedback(&cc, &[0xB1, 20, 127]), None);
        assert_eq!(pad_feedback(&cc, &[0xB0, 21, 127]), None);
        let inverted = PadAction::Cc { channel: 1, cc: 20, on: 0, off: 127 };
        assert_eq!(pad_feedback(&inverted, &[0xB0, 20, 0]), Some(true));
        let pc = PadAction::Program { channel: 1, program: 3, bank: None };
        assert_eq!(pad_feedback(&pc, &[0xC0, 3]), Some(true));
        assert_eq!(pad_feedback(&pc, &[0xC0, 4]), Some(false));
        let n = PadAction::Note { channel: 1, note: 60, velocity: 100 };
        assert_eq!(pad_feedback(&n, &[0x90, 60, 0]), Some(false));
        assert_eq!(pad_feedback(&n, &[0x90, 60, 1]), Some(true));
    }

    #[test]
    fn host_feedback_moves_values() {
        let hi = Continuous::Cc { channel: 1, cc: 7, hires: true };
        let v = continuous_feedback(&hi, 0, &[0xB0, 7, 100]).unwrap();
        assert_eq!(v, 100 << 7);
        assert_eq!(continuous_feedback(&hi, v, &[0xB0, 39, 5]), Some((100 << 7) | 5));
        let pb = Continuous::PitchBend { channel: 1 };
        assert_eq!(continuous_feedback(&pb, 0, &[0xE0, 0, 64]), Some(8192));
        assert_eq!(continuous_feedback(&pb, 0, &[0xE1, 0, 64]), None);
    }

    #[test]
    fn names() {
        assert_eq!(note_name(60), "C3 (60)");
        assert_eq!(describe_pad(&PadAction::Program { channel: 1, program: 0, bank: None }), "PC 1");
        assert_eq!(describe_continuous(&Continuous::Cc { channel: 2, cc: 1, hires: true }), "CC 1 14-bit · ch 2");
    }
}
