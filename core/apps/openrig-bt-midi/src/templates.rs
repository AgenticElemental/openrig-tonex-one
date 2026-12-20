//! Built-in layouts to start from. The first is what a fresh install opens with: four big
//! switches sending CC 20-23, which OpenRig apps map out of the box.

use crate::model::*;

pub struct Template {
    pub name: &'static str,
    pub about: &'static str,
    pub build: fn() -> Layout,
}

pub const ALL: &[Template] = &[
    Template { name: "Footswitch", about: "Four big switches, CC 20-23 (OpenRig's default footswitch mapping)", build: footswitch },
    Template { name: "Footswitch + expression", about: "Eight switches (CC 20-27) and an expression fader (CC 11)", build: footswitch_expression },
    Template { name: "Preset grid", about: "Sixteen program changes; the host's program lights its pad", build: preset_grid },
    Template { name: "Mixer", about: "Eight faders (CC 7, channels 1-8) with mute pads (CC 9)", build: mixer },
    Template { name: "Knob bank", about: "Eight knobs (CC 70-77) and four toggles (CC 80-83)", build: knob_bank },
    Template { name: "Performance", about: "XY pad (CC 1 / 74), tilt (CC 11), four drum notes and a page of program changes", build: performance },
    Template { name: "Blank", about: "An empty landscape page", build: blank },
];

fn ctl(id: u32, x: f32, y: f32, w: f32, h: f32, label: &str, color: Rgb, kind: Kind) -> Control {
    Control { id, rect: NRect::new(x, y, w, h), label: label.into(), color, kind }
}

fn cc_pad(cc: u8, mode: PadMode) -> Kind {
    Kind::Pad { mode, action: PadAction::Cc { channel: 1, cc, on: 127, off: 0 } }
}

fn cc(channel: u8, cc: u8) -> Continuous {
    Continuous::Cc { channel, cc, hires: false }
}

fn layout(name: &str, orientation: Orientation, pages: Vec<Page>) -> Layout {
    let mut l = Layout { id: new_layout_id(), name: name.into(), orientation, grid: 24, pages };
    l.sanitize();
    l
}

fn page(name: &str, controls: Vec<Control>) -> Page {
    Page { name: name.into(), controls }
}

const SWITCH_COLORS: [Rgb; 4] = [palette::CYAN, palette::AMBER, palette::GREEN, palette::MAGENTA];

pub fn footswitch() -> Layout {
    let g = 0.025;
    let w = (1.0 - 5.0 * g) / 4.0;
    let controls = (0..4)
        .map(|i| {
            let label = ["A", "B", "C", "D"][i];
            ctl(i as u32 + 1, g + i as f32 * (w + g), 0.05, w, 0.9, label, SWITCH_COLORS[i], cc_pad(20 + i as u8, PadMode::Momentary))
        })
        .collect();
    layout("Footswitch", Orientation::Landscape, vec![page("", controls)])
}

pub fn footswitch_expression() -> Layout {
    let g = 0.02;
    let pad_area = 0.82;
    let w = (pad_area - 4.0 * g) / 4.0;
    let h = (1.0 - 3.0 * g) / 2.0;
    let mut controls = Vec::new();
    for row in 0..2 {
        for col in 0..4 {
            let i = row * 4 + col;
            controls.push(ctl(
                i as u32 + 1,
                g + col as f32 * (w + g),
                g + row as f32 * (h + g),
                w,
                h,
                &((b'A' + i as u8) as char).to_string(),
                SWITCH_COLORS[col],
                cc_pad(20 + i as u8, if row == 0 { PadMode::Momentary } else { PadMode::Toggle }),
            ));
        }
    }
    let fx = g + 4.0 * (w + g);
    controls.push(ctl(9, fx, g, 1.0 - fx - g, 1.0 - 2.0 * g, "Expression", palette::VIOLET, Kind::Fader {
        target: cc(1, 11),
        range: Range::new(0, 127),
        spring: Spring::Off,
    }));
    layout("Footswitch + expression", Orientation::Landscape, vec![page("", controls)])
}

pub fn preset_grid() -> Layout {
    let g = 0.02;
    let (cols, rows) = (4, 4);
    let w = (1.0 - (cols as f32 + 1.0) * g) / cols as f32;
    let h = (1.0 - (rows as f32 + 1.0) * g) / rows as f32;
    let mut controls = Vec::new();
    for i in 0..cols * rows {
        let (r, c) = (i / cols, i % cols);
        controls.push(ctl(
            i as u32 + 1,
            g + c as f32 * (w + g),
            g + r as f32 * (h + g),
            w,
            h,
            &format!("{}", i + 1),
            palette::ALL[(r * 3) % palette::ALL.len()].0,
            Kind::Pad { mode: PadMode::Momentary, action: PadAction::Program { channel: 1, program: i as u8, bank: None } },
        ));
    }
    layout("Preset grid", Orientation::Portrait, vec![page("", controls)])
}

pub fn mixer() -> Layout {
    let g = 0.015;
    let w = (1.0 - 9.0 * g) / 8.0;
    let mut controls = Vec::new();
    for i in 0..8u8 {
        let x = g + f32::from(i) * (w + g);
        let color = palette::ALL[usize::from(i) % palette::ALL.len()].0;
        controls.push(ctl(u32::from(i) * 2 + 1, x, g, w, 0.76, &format!("Ch {}", i + 1), color, Kind::Fader {
            target: cc(i + 1, 7),
            range: Range::new(0, 127),
            spring: Spring::Off,
        }));
        controls.push(ctl(u32::from(i) * 2 + 2, x, 0.79, w, 0.2 - g, "Mute", palette::RED, Kind::Pad {
            mode: PadMode::Toggle,
            action: PadAction::Cc { channel: i + 1, cc: 9, on: 127, off: 0 },
        }));
    }
    layout("Mixer", Orientation::Landscape, vec![page("", controls)])
}

pub fn knob_bank() -> Layout {
    let g = 0.02;
    let w = (1.0 - 5.0 * g) / 4.0;
    let h = 0.3;
    let mut controls = Vec::new();
    for i in 0..8u8 {
        let (r, c) = (f32::from(i / 4), f32::from(i % 4));
        controls.push(ctl(u32::from(i) + 1, g + c * (w + g), g + r * (h + g), w, h, &format!("Knob {}", i + 1), palette::ALL[usize::from(i)].0, Kind::Knob {
            target: cc(1, 70 + i),
            range: Range::new(0, 127),
        }));
    }
    let py = g + 2.0 * (h + g);
    for i in 0..4u8 {
        controls.push(ctl(9 + u32::from(i), g + f32::from(i) * (w + g), py, w, 1.0 - py - g, &format!("Toggle {}", i + 1), SWITCH_COLORS[usize::from(i)], cc_pad(80 + i, PadMode::Toggle)));
    }
    layout("Knob bank", Orientation::Landscape, vec![page("", controls)])
}

pub fn performance() -> Layout {
    let g = 0.02;
    let mut a = vec![
        ctl(1, g, g, 0.48, 1.0 - 2.0 * g, "Mod / Cutoff", palette::VIOLET, Kind::Xy {
            x: cc(1, 1),
            x_range: Range::new(0, 127),
            y: cc(1, 74),
            y_range: Range::new(0, 127),
            spring: Spring::Off,
        }),
        ctl(2, 0.52, g, 0.22, 0.3, "Tilt", palette::TEAL, Kind::Tilt {
            axis: TiltAxis::Pitch,
            target: cc(1, 11),
            range: Range::new(0, 127),
            span_deg: 50.0,
        }),
        ctl(3, 0.76, g, 0.22, 0.3, "Presets ▶", palette::SILVER, Kind::Pad { mode: PadMode::Momentary, action: PadAction::Page { target: PageTarget::Next } }),
    ];
    let notes = [(36, "Kick"), (38, "Snare"), (42, "Hat"), (46, "Open hat")];
    for (i, (n, name)) in notes.iter().enumerate() {
        let (r, c) = ((i / 2) as f32, (i % 2) as f32);
        a.push(ctl(4 + i as u32, 0.52 + c * 0.24, 0.35 + r * 0.32, 0.22, 0.3, name, SWITCH_COLORS[i], Kind::Pad {
            mode: PadMode::Momentary,
            action: PadAction::Note { channel: 10, note: *n, velocity: 110 },
        }));
    }
    let mut b = vec![ctl(20, g, g, 0.3, 0.2, "◀ Play", palette::SILVER, Kind::Pad { mode: PadMode::Momentary, action: PadAction::Page { target: PageTarget::Previous } })];
    for i in 0..8u8 {
        let (r, c) = (f32::from(i / 4), f32::from(i % 4));
        b.push(ctl(21 + u32::from(i), g + c * 0.245, 0.26 + r * 0.37, 0.225, 0.34, &format!("Preset {}", i + 1), palette::ALL[usize::from(i) + 2].0, Kind::Pad {
            mode: PadMode::Momentary,
            action: PadAction::Program { channel: 1, program: i, bank: None },
        }));
    }
    layout("Performance", Orientation::Landscape, vec![page("Play", a), page("Presets", b)])
}

pub fn blank() -> Layout {
    layout("Blank", Orientation::Landscape, vec![page("", Vec::new())])
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_template_is_valid_and_inside_the_area() {
        for t in super::ALL {
            let l = (t.build)();
            let mut fixed = l.clone();
            fixed.sanitize();
            assert_eq!(fixed, l, "{} changes when sanitized", t.name);
            for c in l.controls() {
                assert!(c.rect.x + c.rect.w <= 1.0 + 1e-4 && c.rect.y + c.rect.h <= 1.0 + 1e-4, "{}: {} outside", t.name, c.label);
            }
        }
    }

    #[test]
    fn the_default_sends_cc_20_to_23() {
        use crate::model::*;
        let l = super::footswitch();
        let ccs: Vec<u8> = l.controls().filter_map(|c| match c.kind {
            Kind::Pad { action: PadAction::Cc { cc, .. }, .. } => Some(cc),
            _ => None,
        }).collect();
        assert_eq!(ccs, vec![20, 21, 22, 23]);
    }
}
