//! Layouts: what the user builds. A layout has an orientation, one or more pages, and on each
//! page controls placed anywhere, each with its own label, colour and message.
//!
//! Positions are fractions of the play area (0..1 across and down), so a layout fits every phone
//! or tablet of its orientation, and an exported layout works on another device. Saved as JSON
//! ([`LayoutFile`] for import / export); every field has a default, so files from newer or older
//! versions load, and [`Layout::sanitize`] repairs anything out of range.

use serde::{Deserialize, Serialize};

pub const FILE_FORMAT: &str = "openrig-bt-midi-layout";
pub const FILE_VERSION: u32 = 1;
/// The file extension of an exported layout.
pub const FILE_EXT: &str = ".btmidi.json";

/// Smallest control, as a fraction of the play area.
pub const MIN_SIZE: f32 = 0.04;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Orientation {
    #[default]
    Landscape,
    Portrait,
}

impl Orientation {
    pub fn label(self) -> &'static str {
        match self {
            Orientation::Landscape => "Landscape",
            Orientation::Portrait => "Portrait",
        }
    }
}

/// A rectangle in play-area fractions.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct NRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl NRect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x <= self.x + self.w && y >= self.y && y <= self.y + self.h
    }

    pub fn center(&self) -> (f32, f32) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }

    /// Kept inside the play area, at least [`MIN_SIZE`].
    pub fn clamped(self) -> Self {
        let fin = |v: f32, d: f32| if v.is_finite() { v } else { d };
        let w = fin(self.w, 0.2).clamp(MIN_SIZE, 1.0);
        let h = fin(self.h, 0.2).clamp(MIN_SIZE, 1.0);
        Self { x: fin(self.x, 0.0).clamp(0.0, 1.0 - w), y: fin(self.y, 0.0).clamp(0.0, 1.0 - h), w, h }
    }
}

/// `#RRGGBB`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Serialize for Rgb {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&format!("#{:02X}{:02X}{:02X}", self.0, self.1, self.2))
    }
}

impl<'de> Deserialize<'de> for Rgb {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Ok(Rgb::parse(&s).unwrap_or(palette::CYAN))
    }
}

impl Rgb {
    pub fn parse(s: &str) -> Option<Self> {
        let h = s.trim().trim_start_matches('#');
        if h.len() != 6 {
            return None;
        }
        let v = u32::from_str_radix(h, 16).ok()?;
        Some(Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
    }
}

/// The colours offered first (fit the OpenRig dark theme; any colour can still be picked).
pub mod palette {
    use super::Rgb;
    pub const CYAN: Rgb = Rgb(0x4B, 0xD7, 0xEB);
    pub const BLUE: Rgb = Rgb(0x4C, 0x8D, 0xF6);
    pub const VIOLET: Rgb = Rgb(0x9B, 0x7B, 0xF4);
    pub const MAGENTA: Rgb = Rgb(0xE0, 0x5C, 0xD0);
    pub const PINK: Rgb = Rgb(0xF2, 0x6D, 0x9A);
    pub const RED: Rgb = Rgb(0xEF, 0x5B, 0x5B);
    pub const ORANGE: Rgb = Rgb(0xF5, 0x8A, 0x3C);
    pub const AMBER: Rgb = Rgb(0xF2, 0xB1, 0x3C);
    pub const LIME: Rgb = Rgb(0xB5, 0xDB, 0x45);
    pub const GREEN: Rgb = Rgb(0x4C, 0xD1, 0x7A);
    pub const TEAL: Rgb = Rgb(0x2F, 0xC2, 0xA6);
    pub const SILVER: Rgb = Rgb(0xC4, 0xCA, 0xD4);
    pub const ALL: [(Rgb, &str); 12] = [
        (CYAN, "Cyan"),
        (BLUE, "Blue"),
        (VIOLET, "Violet"),
        (MAGENTA, "Magenta"),
        (PINK, "Pink"),
        (RED, "Red"),
        (ORANGE, "Orange"),
        (AMBER, "Amber"),
        (LIME, "Lime"),
        (GREEN, "Green"),
        (TEAL, "Teal"),
        (SILVER, "Silver"),
    ];
}

/// A MIDI channel, 1-16 as people count them.
pub type Channel = u8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PadMode {
    /// On while held.
    #[default]
    Momentary,
    /// Each press flips on / off.
    Toggle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "to")]
pub enum PageTarget {
    Next,
    Previous,
    /// 0-based.
    Page { index: usize },
}

/// What a pad sends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "send")]
pub enum PadAction {
    Cc { channel: Channel, cc: u8, on: u8, off: u8 },
    Note { channel: Channel, note: u8, velocity: u8 },
    /// `program` 0-127 (shown 1-128); `bank`: a 14-bit bank select (CC 0 / CC 32) sent first.
    Program {
        channel: Channel,
        program: u8,
        #[serde(default)]
        bank: Option<u16>,
    },
    /// Switches the layout's page (sends nothing).
    Page { target: PageTarget },
    /// Sends nothing (a light the host can drive, or a placeholder).
    Nothing,
}

impl Default for PadAction {
    fn default() -> Self {
        PadAction::Cc { channel: 1, cc: 20, on: 127, off: 0 }
    }
}

/// What a fader, knob, XY axis or tilt sends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "send")]
pub enum Continuous {
    /// A controller; `hires`: 14-bit (MSB on `cc`, LSB on `cc + 32`), for `cc` 0-31.
    Cc {
        channel: Channel,
        cc: u8,
        #[serde(default)]
        hires: bool,
    },
    PitchBend { channel: Channel },
    /// Channel pressure (aftertouch).
    Pressure { channel: Channel },
}

impl Default for Continuous {
    fn default() -> Self {
        Continuous::Cc { channel: 1, cc: 11, hires: false }
    }
}

impl Continuous {
    /// The largest raw value: 127, or 16383 for 14-bit.
    pub fn max_raw(&self) -> u16 {
        match self {
            Continuous::Cc { hires: true, cc, .. } if *cc < 32 => 16383,
            Continuous::PitchBend { .. } => 16383,
            _ => 127,
        }
    }

    pub fn channel(&self) -> Channel {
        match *self {
            Continuous::Cc { channel, .. } | Continuous::PitchBend { channel } | Continuous::Pressure { channel } => channel,
        }
    }
}

/// The raw values a control's travel maps to; `min > max` runs it backwards.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Range {
    pub min: u16,
    pub max: u16,
}

impl Range {
    pub const fn new(min: u16, max: u16) -> Self {
        Self { min, max }
    }

    pub const fn full(target: &Continuous) -> Self {
        let max = match target {
            Continuous::Cc { hires: true, cc, .. } if *cc < 32 => 16383,
            Continuous::PitchBend { .. } => 16383,
            _ => 127,
        };
        Self { min: 0, max }
    }

    /// The raw value at `v` (0..1 of the travel).
    pub fn raw(&self, v: f32) -> u16 {
        let v = v.clamp(0.0, 1.0);
        let (a, b) = (f32::from(self.min), f32::from(self.max));
        (a + (b - a) * v).round() as u16
    }

    /// Where `raw` sits on the travel (0..1), for values a host sends back.
    pub fn position(&self, raw: u16) -> f32 {
        if self.max == self.min {
            return 0.0;
        }
        let (a, b) = (f32::from(self.min), f32::from(self.max));
        ((f32::from(raw) - a) / (b - a)).clamp(0.0, 1.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Spring {
    /// Stays where it's left.
    #[default]
    Off,
    /// Back to the start of its travel on release.
    ToMin,
    /// Back to the middle on release (pitch-bend style).
    ToCenter,
}

impl Spring {
    pub fn rest(self) -> Option<f32> {
        match self {
            Spring::Off => None,
            Spring::ToMin => Some(0.0),
            Spring::ToCenter => Some(0.5),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TextSize {
    Small,
    #[default]
    Medium,
    Large,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TiltAxis {
    /// Tipping the top edge towards / away from you (heel-toe on a phone lying lengthways).
    #[default]
    Pitch,
    /// Tipping left / right.
    Roll,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum Kind {
    Pad {
        #[serde(default)]
        mode: PadMode,
        #[serde(default)]
        action: PadAction,
    },
    Fader {
        #[serde(default)]
        target: Continuous,
        range: Range,
        #[serde(default)]
        spring: Spring,
    },
    Knob {
        #[serde(default)]
        target: Continuous,
        range: Range,
    },
    Xy {
        x: Continuous,
        x_range: Range,
        y: Continuous,
        y_range: Range,
        #[serde(default)]
        spring: Spring,
    },
    /// Text and a coloured box, to group and name controls. Sends nothing.
    Text {
        #[serde(default)]
        size: TextSize,
        #[serde(default = "yes")]
        filled: bool,
    },
    /// Sends the device's tilt. Tap to switch it on and off; hold to make the current angle the middle.
    Tilt {
        #[serde(default)]
        axis: TiltAxis,
        #[serde(default)]
        target: Continuous,
        range: Range,
        /// Degrees of tilt for the whole travel.
        #[serde(default = "default_tilt_span")]
        span_deg: f32,
    },
}

fn yes() -> bool {
    true
}

fn default_tilt_span() -> f32 {
    50.0
}

impl Kind {
    pub fn name(&self) -> &'static str {
        match self {
            Kind::Pad { .. } => "Pad",
            Kind::Fader { .. } => "Fader",
            Kind::Knob { .. } => "Knob",
            Kind::Xy { .. } => "XY pad",
            Kind::Text { .. } => "Text",
            Kind::Tilt { .. } => "Tilt",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Control {
    pub id: u32,
    pub rect: NRect,
    #[serde(default)]
    pub label: String,
    #[serde(default = "default_color")]
    pub color: Rgb,
    #[serde(flatten)]
    pub kind: Kind,
}

fn default_color() -> Rgb {
    palette::CYAN
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Page {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub controls: Vec<Control>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Layout {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub orientation: Orientation,
    /// Snap grid columns (rows follow the screen's shape).
    #[serde(default = "default_grid")]
    pub grid: u8,
    #[serde(default)]
    pub pages: Vec<Page>,
}

fn default_grid() -> u8 {
    24
}

/// An exported layout file.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LayoutFile {
    pub format: String,
    pub version: u32,
    #[serde(default)]
    pub app: String,
    pub layout: Layout,
}

impl LayoutFile {
    pub fn new(layout: &Layout) -> Self {
        Self { format: FILE_FORMAT.into(), version: FILE_VERSION, app: format!("OpenRig BT Midi {}", crate::version()), layout: layout.clone() }
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    /// Reads an exported file (or a bare layout), sanitized. The id is left for the caller to
    /// replace (an import is a new layout).
    pub fn parse(text: &str) -> Result<Layout, String> {
        let v: serde_json::Value = serde_json::from_str(text).map_err(|e| format!("Not a layout file: {e}"))?;
        let layout_value = if v.get("format").and_then(|f| f.as_str()) == Some(FILE_FORMAT) {
            v.get("layout").cloned().ok_or("The file has no layout in it")?
        } else if v.get("pages").is_some() {
            v
        } else {
            return Err("Not an OpenRig BT Midi layout".into());
        };
        let mut layout: Layout = serde_json::from_value(layout_value).map_err(|e| format!("The layout is damaged: {e}"))?;
        layout.sanitize();
        Ok(layout)
    }
}

fn ch(c: Channel) -> Channel {
    c.clamp(1, 16)
}

fn sanitize_continuous(t: &mut Continuous) {
    match t {
        Continuous::Cc { channel, cc, hires } => {
            *channel = ch(*channel);
            *cc = (*cc).min(127);
            if *cc >= 32 {
                *hires = false;
            }
        }
        Continuous::PitchBend { channel } | Continuous::Pressure { channel } => *channel = ch(*channel),
    }
}

fn sanitize_range(r: &mut Range, t: &Continuous) {
    let m = t.max_raw();
    r.min = r.min.min(m);
    r.max = r.max.min(m);
}

impl Layout {
    /// Puts everything in range: channels 1-16, 7-bit numbers, ranges within the target's,
    /// rectangles inside the play area, unique control ids, at least one page, a name.
    pub fn sanitize(&mut self) {
        if self.name.trim().is_empty() {
            self.name = "Layout".into();
        }
        self.name.truncate(60);
        self.grid = self.grid.clamp(4, 64);
        if self.pages.is_empty() {
            self.pages.push(Page { name: String::new(), controls: Vec::new() });
        }
        let mut seen = std::collections::HashSet::new();
        let mut next = self.pages.iter().flat_map(|p| &p.controls).map(|c| c.id).max().unwrap_or(0) + 1;
        let pages = self.pages.len();
        for page in &mut self.pages {
            page.name.truncate(40);
            for c in &mut page.controls {
                if !seen.insert(c.id) {
                    c.id = next;
                    next += 1;
                    seen.insert(c.id);
                }
                c.rect = c.rect.clamped();
                c.label.truncate(60);
                match &mut c.kind {
                    Kind::Pad { action, .. } => match action {
                        PadAction::Cc { channel, cc, on, off } => {
                            *channel = ch(*channel);
                            *cc = (*cc).min(127);
                            *on = (*on).min(127);
                            *off = (*off).min(127);
                        }
                        PadAction::Note { channel, note, velocity } => {
                            *channel = ch(*channel);
                            *note = (*note).min(127);
                            *velocity = (*velocity).clamp(1, 127);
                        }
                        PadAction::Program { channel, program, bank } => {
                            *channel = ch(*channel);
                            *program = (*program).min(127);
                            if let Some(b) = bank {
                                *b = (*b).min(16383);
                            }
                        }
                        PadAction::Page { target: PageTarget::Page { index } } => *index = (*index).min(pages.saturating_sub(1)),
                        PadAction::Page { .. } | PadAction::Nothing => {}
                    },
                    Kind::Fader { target, range, .. } | Kind::Knob { target, range } => {
                        sanitize_continuous(target);
                        sanitize_range(range, target);
                    }
                    Kind::Xy { x, x_range, y, y_range, .. } => {
                        sanitize_continuous(x);
                        sanitize_range(x_range, x);
                        sanitize_continuous(y);
                        sanitize_range(y_range, y);
                    }
                    Kind::Tilt { target, range, span_deg, .. } => {
                        sanitize_continuous(target);
                        sanitize_range(range, target);
                        *span_deg = if span_deg.is_finite() { span_deg.clamp(10.0, 180.0) } else { 50.0 };
                    }
                    Kind::Text { .. } => {}
                }
            }
        }
    }

    pub fn next_control_id(&self) -> u32 {
        self.pages.iter().flat_map(|p| &p.controls).map(|c| c.id).max().unwrap_or(0) + 1
    }

    pub fn find(&self, id: u32) -> Option<(usize, &Control)> {
        self.pages.iter().enumerate().find_map(|(i, p)| p.controls.iter().find(|c| c.id == id).map(|c| (i, c)))
    }

    pub fn find_mut(&mut self, id: u32) -> Option<&mut Control> {
        self.pages.iter_mut().flat_map(|p| p.controls.iter_mut()).find(|c| c.id == id)
    }

    /// Every control on every page.
    pub fn controls(&self) -> impl Iterator<Item = &Control> {
        self.pages.iter().flat_map(|p| &p.controls)
    }

    /// Whether any page has a tilt control (the sensor runs only then).
    pub fn uses_tilt(&self) -> bool {
        self.controls().any(|c| matches!(c.kind, Kind::Tilt { .. }))
    }
}

/// A random-enough id for a new layout (time + counter, hex).
pub fn new_layout_id() -> String {
    use std::sync::atomic::{AtomicU32, Ordering};
    static N: AtomicU32 = AtomicU32::new(0);
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_micros()).unwrap_or(0);
    format!("{:x}{:02x}", t, N.fetch_add(1, Ordering::Relaxed) & 0xFF)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pad(id: u32, x: f32) -> Control {
        Control {
            id,
            rect: NRect::new(x, 0.1, 0.2, 0.8),
            label: "A".into(),
            color: palette::CYAN,
            kind: Kind::Pad { mode: PadMode::Momentary, action: PadAction::Cc { channel: 1, cc: 20, on: 127, off: 0 } },
        }
    }

    #[test]
    fn export_and_import_round_trip() {
        let l = Layout {
            id: "x".into(),
            name: "Test".into(),
            orientation: Orientation::Portrait,
            grid: 24,
            pages: vec![Page {
                name: "One".into(),
                controls: vec![
                    pad(1, 0.0),
                    Control {
                        id: 2,
                        rect: NRect::new(0.5, 0.1, 0.1, 0.8),
                        label: "Exp".into(),
                        color: palette::AMBER,
                        kind: Kind::Fader { target: Continuous::Cc { channel: 2, cc: 11, hires: true }, range: Range::new(0, 16383), spring: Spring::ToMin },
                    },
                ],
            }],
        };
        let back = LayoutFile::parse(&LayoutFile::new(&l).to_json()).unwrap();
        assert_eq!(back, l);
    }

    #[test]
    fn sanitize_repairs_bad_files() {
        let json = r##"{"format":"openrig-bt-midi-layout","version":1,"layout":{"name":"","pages":[{"controls":[
            {"id":1,"rect":{"x":-1,"y":0.95,"w":3,"h":0.001},"color":"nope","kind":"pad","action":{"send":"cc","channel":0,"cc":200,"on":255,"off":0}},
            {"id":1,"rect":{"x":0,"y":0,"w":0.2,"h":0.2},"kind":"knob","target":{"send":"cc","channel":17,"cc":40,"hires":true},"range":{"min":0,"max":9999}}
        ]}]}}"##;
        let l = LayoutFile::parse(json).unwrap();
        assert_eq!(l.name, "Layout");
        let c = &l.pages[0].controls;
        assert_ne!(c[0].id, c[1].id);
        assert_eq!(c[0].rect, NRect::new(0.0, 0.95, 1.0, MIN_SIZE));
        assert_eq!(c[0].color, palette::CYAN);
        assert_eq!(c[0].kind, Kind::Pad { mode: PadMode::Momentary, action: PadAction::Cc { channel: 1, cc: 127, on: 127, off: 0 } });
        // CC 40 can't be 14-bit; the range shrinks to 7 bits.
        assert_eq!(c[1].kind, Kind::Knob { target: Continuous::Cc { channel: 16, cc: 40, hires: false }, range: Range::new(0, 127) });
    }

    #[test]
    fn unknown_files_are_refused() {
        assert!(LayoutFile::parse("{\"hello\":1}").is_err());
        assert!(LayoutFile::parse("not json").is_err());
    }

    #[test]
    fn ranges_map_both_ways_and_run_backwards() {
        let r = Range::new(0, 127);
        assert_eq!(r.raw(0.5), 64);
        assert_eq!(r.position(127), 1.0);
        let back = Range::new(100, 20);
        assert_eq!(back.raw(0.0), 100);
        assert_eq!(back.raw(1.0), 20);
        assert!((back.position(60) - 0.5).abs() < 1e-6);
        assert_eq!(Range::new(5, 5).position(5), 0.0);
    }
}
