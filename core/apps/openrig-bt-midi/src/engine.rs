//! Play-mode behaviour, apart from drawing: which control a finger lands on, what it sends, what
//! each control shows, and what a host's messages change. Every finger is tracked on its own, so
//! several pads, a fader and a knob can be played at once.
//!
//! Positions come in as fractions of the play area ([`Geo`] knows its size in points, for things
//! measured in points: fader direction, knob drag distance, the slack around pads).

use crate::midi;
use crate::model::{Continuous, Control, Kind, Layout, NRect, PadAction, PadMode, PageTarget, Range, TiltAxis};
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// A finger (egui touch id) or the mouse.
pub type TouchKey = u64;

/// A touch shorter than this on a tilt control switches it; longer recentres it.
pub const TILT_HOLD: Duration = Duration::from_millis(600);
/// Points of finger travel for a knob's whole range.
pub const KNOB_TRAVEL_PT: f32 = 220.0;
/// A finger this close to a pad (points) still hits it: feet aren't precise.
pub const PAD_SLACK_PT: f32 = 14.0;

/// The play area: its size in points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Geo {
    pub w: f32,
    pub h: f32,
}

impl Geo {
    fn px(&self, r: &NRect) -> (f32, f32) {
        (r.w * self.w, r.h * self.h)
    }
}

/// What the app must do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Out {
    Send { msg: Vec<u8>, coalesce: bool },
    /// A pad was struck: tick the haptics.
    Haptic,
    /// Show this page (0-based).
    Page(usize),
}

/// What a control shows.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct CtlState {
    /// Fingers on it.
    pub held: u8,
    /// A pad's light (held, toggled on, or lit by the host); a tilt control's switch.
    pub on: bool,
    /// Positions on the travel, 0..1 (`[x, y]` for an XY pad; `[v, _]` otherwise).
    pub v: [f32; 2],
    /// The raw values last sent or received.
    pub raw: [u16; 2],
    /// When it was last struck (for the strike flash).
    pub struck: Option<Instant>,
    /// When the host last changed it.
    pub from_host: Option<Instant>,
    /// Tilt: the angle that sits mid-travel, and the newest angle.
    pub tilt_zero: f32,
    pub angle: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Grab {
    Pad,
    Fader,
    Knob { start_v: f32, start_y: f32 },
    Xy,
    Tilt { since: Instant },
    /// A finger on a control that does nothing to touch (text).
    Inert,
}

#[derive(Debug, Default)]
pub struct Engine {
    states: HashMap<u32, CtlState>,
    grabs: HashMap<TouchKey, (u32, Grab)>,
    /// The newest tilt reading (pitch, roll), degrees.
    tilt: Option<(f32, f32)>,
}

fn send_all(out: &mut Vec<Out>, msgs: Vec<Vec<u8>>, coalesce: bool) {
    out.extend(msgs.into_iter().map(|msg| Out::Send { msg, coalesce }));
}

impl Engine {
    pub fn new(layout: &Layout) -> Self {
        let mut e = Engine::default();
        e.sync(layout);
        e
    }

    /// Adds resting states for new controls and drops removed ones (after an edit or a layout
    /// switch). Existing states (lights, values) stay.
    pub fn sync(&mut self, layout: &Layout) {
        let ids: std::collections::HashSet<u32> = layout.controls().map(|c| c.id).collect();
        self.states.retain(|id, _| ids.contains(id));
        self.grabs.retain(|_, (id, _)| ids.contains(id));
        for c in layout.controls() {
            self.states.entry(c.id).or_insert_with(|| rest_state(c));
        }
    }

    /// Back to resting states (a new layout).
    pub fn reset(&mut self, layout: &Layout) {
        self.states.clear();
        self.grabs.clear();
        self.sync(layout);
    }

    pub fn state(&self, id: u32) -> CtlState {
        self.states.get(&id).copied().unwrap_or_default()
    }

    /// Whether a strike flash or a recent host change is still fading.
    pub fn animating(&self, now: Instant) -> bool {
        self.states.values().any(|s| {
            s.struck.is_some_and(|t| now.duration_since(t) < Duration::from_millis(260))
                || s.from_host.is_some_and(|t| now.duration_since(t) < Duration::from_millis(400))
        })
    }

    /// Fingers down anywhere.
    pub fn touching(&self) -> bool {
        !self.grabs.is_empty()
    }

    /// The control under `(x, y)` (play-area fractions) on `page`: the topmost that contains
    /// it, else the nearest pad within [`PAD_SLACK_PT`].
    pub fn hit<'a>(&self, layout: &'a Layout, page: usize, x: f32, y: f32, geo: Geo) -> Option<&'a Control> {
        let controls = &layout.pages.get(page)?.controls;
        if let Some(c) = controls.iter().rev().find(|c| c.rect.contains(x, y)) {
            return Some(c);
        }
        let (sx, sy) = (PAD_SLACK_PT / geo.w.max(1.0), PAD_SLACK_PT / geo.h.max(1.0));
        controls
            .iter()
            .filter(|c| matches!(c.kind, Kind::Pad { .. }))
            .filter_map(|c| {
                let r = &c.rect;
                let dx = (r.x - x).max(x - (r.x + r.w)).max(0.0) / sx;
                let dy = (r.y - y).max(y - (r.y + r.h)).max(0.0) / sy;
                let d = dx.hypot(dy);
                (d <= 1.0).then_some((d, c))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, c)| c)
    }

    /// A finger came down at `(x, y)`.
    pub fn begin(&mut self, layout: &Layout, page: usize, key: TouchKey, x: f32, y: f32, geo: Geo, now: Instant) -> Vec<Out> {
        let mut out = Vec::new();
        let Some(c) = self.hit(layout, page, x, y, geo) else { return out };
        let id = c.id;
        let grab = match &c.kind {
            Kind::Pad { mode, action } => {
                let st = self.states.entry(id).or_default();
                st.held += 1;
                st.struck = Some(now);
                if st.held == 1 {
                    out.push(Out::Haptic);
                    match action {
                        PadAction::Page { target } => {
                            let n = layout.pages.len().max(1);
                            out.push(Out::Page(match *target {
                                PageTarget::Next => (page + 1) % n,
                                PageTarget::Previous => (page + n - 1) % n,
                                PageTarget::Page { index } => index.min(n - 1),
                            }));
                            st.on = true;
                        }
                        PadAction::Program { channel, .. } => {
                            let ch = *channel;
                            send_all(&mut out, midi::pad(action, true), false);
                            // Lit until the host or another program pad says otherwise.
                            for other in layout.controls() {
                                if let Kind::Pad { action: PadAction::Program { channel: oc, .. }, .. } = other.kind {
                                    if oc == ch && other.id != id {
                                        if let Some(s) = self.states.get_mut(&other.id) {
                                            s.on = false;
                                        }
                                    }
                                }
                            }
                            if let Some(s) = self.states.get_mut(&id) {
                                s.on = true;
                            }
                        }
                        _ => {
                            let on = match mode {
                                PadMode::Momentary => true,
                                PadMode::Toggle => !st.on,
                            };
                            st.on = on;
                            send_all(&mut out, midi::pad(action, on), false);
                        }
                    }
                }
                Grab::Pad
            }
            Kind::Fader { .. } | Kind::Xy { .. } => {
                let g = if matches!(c.kind, Kind::Fader { .. }) { Grab::Fader } else { Grab::Xy };
                self.grabs.insert(key, (id, g));
                self.track(layout, key, x, y, geo, &mut out);
                return out;
            }
            Kind::Knob { .. } => {
                let st = self.states.entry(id).or_default();
                st.held += 1;
                Grab::Knob { start_v: st.v[0], start_y: y }
            }
            Kind::Tilt { .. } => {
                self.states.entry(id).or_default().held += 1;
                Grab::Tilt { since: now }
            }
            Kind::Text { .. } => Grab::Inert,
        };
        self.grabs.insert(key, (id, grab));
        out
    }

    /// A finger moved.
    pub fn drag(&mut self, layout: &Layout, key: TouchKey, x: f32, y: f32, geo: Geo) -> Vec<Out> {
        let mut out = Vec::new();
        self.track(layout, key, x, y, geo, &mut out);
        out
    }

    fn track(&mut self, layout: &Layout, key: TouchKey, x: f32, y: f32, geo: Geo, out: &mut Vec<Out>) {
        let Some(&(id, grab)) = self.grabs.get(&key) else { return };
        let Some((_, c)) = layout.find(id) else { return };
        let r = c.rect;
        let st = self.states.entry(id).or_default();
        match (grab, &c.kind) {
            (Grab::Fader, Kind::Fader { target, range, .. }) => {
                st.held = st.held.max(1);
                let (wpx, hpx) = geo.px(&r);
                let v = if hpx >= wpx {
                    let inset = (wpx.min(hpx) * 0.25).min(0.12 * hpx) / geo.h;
                    1.0 - (y - r.y - inset) / (r.h - 2.0 * inset).max(1e-3)
                } else {
                    let inset = (wpx.min(hpx) * 0.25).min(0.12 * wpx) / geo.w;
                    (x - r.x - inset) / (r.w - 2.0 * inset).max(1e-3)
                };
                set_value(st, 0, v, target, range, out);
            }
            (Grab::Xy, Kind::Xy { x: tx, x_range, y: ty, y_range, .. }) => {
                st.held = st.held.max(1);
                set_value(st, 0, (x - r.x) / r.w, tx, x_range, out);
                set_value(st, 1, 1.0 - (y - r.y) / r.h, ty, y_range, out);
            }
            (Grab::Knob { start_v, start_y }, Kind::Knob { target, range }) => {
                let v = start_v + (start_y - y) * geo.h / KNOB_TRAVEL_PT;
                set_value(st, 0, v, target, range, out);
            }
            _ => {}
        }
    }

    /// A finger lifted (or the system cancelled it).
    pub fn end(&mut self, layout: &Layout, key: TouchKey, now: Instant) -> Vec<Out> {
        let mut out = Vec::new();
        let Some((id, grab)) = self.grabs.remove(&key) else { return out };
        let Some((_, c)) = layout.find(id) else { return out };
        let tilt_now = self.tilt;
        let st = self.states.entry(id).or_default();
        st.held = st.held.saturating_sub(1);
        if st.held > 0 {
            return out;
        }
        match (&c.kind, grab) {
            (Kind::Pad { mode: PadMode::Momentary, action }, _) => match action {
                PadAction::Program { .. } => {}
                PadAction::Page { .. } => st.on = false,
                _ => {
                    st.on = false;
                    send_all(&mut out, midi::pad(action, false), false);
                }
            },
            (Kind::Pad { action: PadAction::Page { .. }, .. }, _) => st.on = false,
            (Kind::Fader { target, range, spring }, _) => {
                if let Some(rest) = spring.rest() {
                    set_value(st, 0, rest, target, range, &mut out);
                }
            }
            (Kind::Xy { x, x_range, y, y_range, spring }, _) => {
                if let Some(rest) = spring.rest() {
                    set_value(st, 0, rest, x, x_range, &mut out);
                    set_value(st, 1, rest, y, y_range, &mut out);
                }
            }
            (Kind::Tilt { axis, target, range, span_deg }, Grab::Tilt { since }) => {
                let angle = tilt_now.map(|(p, r)| if *axis == TiltAxis::Pitch { p } else { r });
                if now.duration_since(since) >= TILT_HOLD {
                    // Hold: recentre on the current angle.
                    if let Some(a) = angle {
                        st.tilt_zero = a;
                    }
                } else {
                    st.on = !st.on;
                    if st.on {
                        if let Some(a) = angle {
                            st.tilt_zero = a;
                            st.angle = a;
                        }
                        out.push(Out::Haptic);
                    }
                }
                if st.on {
                    if let Some(a) = angle {
                        set_value(st, 0, 0.5 + (a - st.tilt_zero) / span_deg, target, range, &mut out);
                    }
                }
            }
            _ => {}
        }
        out
    }

    /// Lifts every finger: on leaving play mode, a page switch or the app going to the
    /// background, so nothing stays held on the host.
    pub fn release_all(&mut self, layout: &Layout, now: Instant) -> Vec<Out> {
        let keys: Vec<TouchKey> = self.grabs.keys().copied().collect();
        let mut out = Vec::new();
        for k in keys {
            if let Some((id, _)) = self.grabs.get(&k) {
                // Force the last finger off.
                if let Some(st) = self.states.get_mut(id) {
                    st.held = st.held.min(1);
                }
            }
            out.extend(self.end(layout, k, now));
        }
        out.retain(|o| !matches!(o, Out::Haptic));
        out
    }

    /// A tilt reading (degrees): moves every tilt control that is on.
    pub fn tilt(&mut self, layout: &Layout, pitch: f32, roll: f32) -> Vec<Out> {
        self.tilt = Some((pitch, roll));
        let mut out = Vec::new();
        for c in layout.controls() {
            if let Kind::Tilt { axis, target, range, span_deg } = &c.kind {
                let st = self.states.entry(c.id).or_default();
                let a = if *axis == TiltAxis::Pitch { pitch } else { roll };
                st.angle = a;
                if st.on {
                    set_value(st, 0, 0.5 + (a - st.tilt_zero) / span_deg, target, range, &mut out);
                }
            }
        }
        out
    }

    /// A message from the host: lights pads and moves values that match it (a control under a
    /// finger keeps the finger's value). True when anything changed.
    pub fn from_host(&mut self, layout: &Layout, msg: &[u8], now: Instant) -> bool {
        let mut changed = false;
        for c in layout.controls() {
            let st = self.states.entry(c.id).or_default();
            let touched = st.held > 0;
            match &c.kind {
                Kind::Pad { action, .. } => {
                    if let Some(on) = midi::pad_feedback(action, msg) {
                        if st.on != on {
                            st.on = on;
                            st.from_host = Some(now);
                            changed = true;
                        }
                    }
                }
                Kind::Fader { target, range, .. } | Kind::Knob { target, range } if !touched => {
                    changed |= host_value(st, 0, target, range, msg, now);
                }
                Kind::Xy { x, x_range, y, y_range, .. } if !touched => {
                    changed |= host_value(st, 0, x, x_range, msg, now);
                    changed |= host_value(st, 1, y, y_range, msg, now);
                }
                _ => {}
            }
        }
        changed
    }

    /// Whether any tilt control is switched on.
    pub fn tilt_active(&self, layout: &Layout) -> bool {
        layout.controls().any(|c| matches!(c.kind, Kind::Tilt { .. }) && self.state(c.id).on)
    }
}

fn rest_state(c: &Control) -> CtlState {
    let mut st = CtlState::default();
    let mut init = |i: usize, t: &Continuous, r: &Range, v: f32| {
        st.v[i] = v;
        st.raw[i] = r.raw(v);
        let _ = t;
    };
    match &c.kind {
        Kind::Fader { target, range, spring } => {
            let v = spring.rest().unwrap_or(if matches!(target, Continuous::PitchBend { .. }) { 0.5 } else { 0.0 });
            init(0, target, range, v);
        }
        Kind::Knob { target, range } => init(0, target, range, if matches!(target, Continuous::PitchBend { .. }) { 0.5 } else { 0.0 }),
        Kind::Xy { x, x_range, y, y_range, spring } => {
            let v = spring.rest().unwrap_or(0.5);
            init(0, x, x_range, v);
            init(1, y, y_range, v);
        }
        Kind::Tilt { target, range, .. } => init(0, target, range, 0.5),
        _ => {}
    }
    st
}

/// Moves a value and sends it when its raw value changes (only the newest value of a
/// continuous control needs to reach the host: `coalesce`).
fn set_value(st: &mut CtlState, i: usize, v: f32, target: &Continuous, range: &Range, out: &mut Vec<Out>) {
    let v = if v.is_finite() { v.clamp(0.0, 1.0) } else { return };
    st.v[i] = v;
    let raw = range.raw(v);
    if raw != st.raw[i] {
        st.raw[i] = raw;
        send_all(out, midi::continuous(target, raw), true);
    }
}

fn host_value(st: &mut CtlState, i: usize, target: &Continuous, range: &Range, msg: &[u8], now: Instant) -> bool {
    match midi::continuous_feedback(target, st.raw[i], msg) {
        Some(raw) if raw != st.raw[i] => {
            st.raw[i] = raw;
            st.v[i] = range.position(raw);
            st.from_host = Some(now);
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;

    const GEO: Geo = Geo { w: 1000.0, h: 500.0 };

    fn layout(controls: Vec<Control>) -> Layout {
        Layout { id: "t".into(), name: "t".into(), orientation: Orientation::Landscape, grid: 24, pages: vec![Page { name: String::new(), controls }] }
    }

    fn ctl(id: u32, rect: NRect, kind: Kind) -> Control {
        Control { id, rect, label: String::new(), color: palette::CYAN, kind }
    }

    fn sent(out: &[Out]) -> Vec<Vec<u8>> {
        out.iter().filter_map(|o| if let Out::Send { msg, .. } = o { Some(msg.clone()) } else { None }).collect()
    }

    fn cc_pad(id: u32, x: f32, mode: PadMode, cc: u8) -> Control {
        ctl(id, NRect::new(x, 0.0, 0.25, 1.0), Kind::Pad { mode, action: PadAction::Cc { channel: 1, cc, on: 127, off: 0 } })
    }

    #[test]
    fn momentary_pad_sends_on_then_off_and_lights_while_held() {
        let l = layout(vec![cc_pad(1, 0.0, PadMode::Momentary, 20)]);
        let mut e = Engine::new(&l);
        let now = Instant::now();
        let out = e.begin(&l, 0, 7, 0.1, 0.5, GEO, now);
        assert_eq!(sent(&out), vec![vec![0xB0, 20, 127]]);
        assert!(out.contains(&Out::Haptic));
        assert!(e.state(1).on);
        assert_eq!(sent(&e.end(&l, 7, now)), vec![vec![0xB0, 20, 0]]);
        assert!(!e.state(1).on);
    }

    #[test]
    fn two_fingers_on_one_pad_send_once() {
        let l = layout(vec![cc_pad(1, 0.0, PadMode::Momentary, 20)]);
        let mut e = Engine::new(&l);
        let now = Instant::now();
        assert_eq!(sent(&e.begin(&l, 0, 1, 0.1, 0.5, GEO, now)).len(), 1);
        assert!(sent(&e.begin(&l, 0, 2, 0.2, 0.5, GEO, now)).is_empty());
        assert!(sent(&e.end(&l, 1, now)).is_empty());
        assert_eq!(sent(&e.end(&l, 2, now)), vec![vec![0xB0, 20, 0]]);
    }

    #[test]
    fn toggle_pad_flips_on_each_press() {
        let l = layout(vec![cc_pad(1, 0.0, PadMode::Toggle, 21)]);
        let mut e = Engine::new(&l);
        let now = Instant::now();
        assert_eq!(sent(&e.begin(&l, 0, 1, 0.1, 0.5, GEO, now)), vec![vec![0xB0, 21, 127]]);
        assert!(sent(&e.end(&l, 1, now)).is_empty());
        assert!(e.state(1).on);
        assert_eq!(sent(&e.begin(&l, 0, 1, 0.1, 0.5, GEO, now)), vec![vec![0xB0, 21, 0]]);
        assert!(!e.state(1).on);
    }

    #[test]
    fn several_pads_play_at_once() {
        let l = layout(vec![cc_pad(1, 0.0, PadMode::Momentary, 20), cc_pad(2, 0.5, PadMode::Momentary, 22)]);
        let mut e = Engine::new(&l);
        let now = Instant::now();
        e.begin(&l, 0, 1, 0.1, 0.5, GEO, now);
        e.begin(&l, 0, 2, 0.6, 0.5, GEO, now);
        assert!(e.state(1).on && e.state(2).on);
        let out = e.release_all(&l, now);
        assert_eq!(sent(&out).len(), 2);
        assert!(!e.state(1).on && !e.state(2).on);
    }

    #[test]
    fn a_near_miss_still_hits_the_pad() {
        let l = layout(vec![cc_pad(1, 0.0, PadMode::Momentary, 20)]);
        let e = Engine::new(&l);
        // 0.25 is the pad's edge; 10 pt to the right of it on a 1000 pt area still hits.
        assert!(e.hit(&l, 0, 0.26, 0.5, GEO).is_some());
        assert!(e.hit(&l, 0, 0.30, 0.5, GEO).is_none());
    }

    #[test]
    fn program_pads_light_one_at_a_time() {
        let pc = |id, x, p| ctl(id, NRect::new(x, 0.0, 0.2, 0.5), Kind::Pad { mode: PadMode::Momentary, action: PadAction::Program { channel: 1, program: p, bank: None } });
        let l = layout(vec![pc(1, 0.0, 0), pc(2, 0.5, 1)]);
        let mut e = Engine::new(&l);
        let now = Instant::now();
        assert_eq!(sent(&e.begin(&l, 0, 1, 0.1, 0.1, GEO, now)), vec![vec![0xC0, 0]]);
        e.end(&l, 1, now);
        assert!(e.state(1).on);
        e.begin(&l, 0, 1, 0.6, 0.1, GEO, now);
        e.end(&l, 1, now);
        assert!(!e.state(1).on && e.state(2).on);
        // The host switching program moves the light.
        assert!(e.from_host(&l, &[0xC0, 0], now));
        assert!(e.state(1).on && !e.state(2).on);
    }

    #[test]
    fn vertical_fader_follows_the_finger_and_springs_back() {
        let f = ctl(1, NRect::new(0.0, 0.0, 0.1, 1.0), Kind::Fader { target: Continuous::Cc { channel: 1, cc: 11, hires: false }, range: Range::new(0, 127), spring: Spring::ToMin });
        let l = layout(vec![f]);
        let mut e = Engine::new(&l);
        let now = Instant::now();
        // Top of the track = max.
        let out = e.begin(&l, 0, 1, 0.05, 0.0, GEO, now);
        assert_eq!(sent(&out), vec![vec![0xB0, 11, 127]]);
        assert!(out.iter().all(|o| !matches!(o, Out::Send { coalesce: false, .. })));
        // The same value again sends nothing.
        assert!(sent(&e.drag(&l, 1, 0.05, 0.01, GEO)).is_empty());
        let mid = sent(&e.drag(&l, 1, 0.05, 0.5, GEO));
        assert_eq!(mid, vec![vec![0xB0, 11, 64]]);
        assert_eq!(sent(&e.end(&l, 1, now)), vec![vec![0xB0, 11, 0]]);
    }

    #[test]
    fn knob_turns_with_vertical_drag() {
        let k = ctl(1, NRect::new(0.0, 0.0, 0.2, 0.4), Kind::Knob { target: Continuous::Cc { channel: 1, cc: 70, hires: false }, range: Range::new(0, 127) });
        let l = layout(vec![k]);
        let mut e = Engine::new(&l);
        let now = Instant::now();
        assert!(sent(&e.begin(&l, 0, 1, 0.1, 0.2, GEO, now)).is_empty());
        // Up by half the travel: half the range.
        let y = 0.2 - (KNOB_TRAVEL_PT / 2.0) / GEO.h;
        assert_eq!(sent(&e.drag(&l, 1, 0.1, y, GEO)), vec![vec![0xB0, 70, 64]]);
    }

    #[test]
    fn host_values_move_faders_but_not_under_a_finger() {
        let f = ctl(1, NRect::new(0.0, 0.0, 0.1, 1.0), Kind::Fader { target: Continuous::Cc { channel: 1, cc: 7, hires: false }, range: Range::new(0, 127), spring: Spring::Off });
        let l = layout(vec![f]);
        let mut e = Engine::new(&l);
        let now = Instant::now();
        assert!(e.from_host(&l, &[0xB0, 7, 127], now));
        assert_eq!(e.state(1).v[0], 1.0);
        e.begin(&l, 0, 1, 0.05, 0.5, GEO, now);
        assert!(!e.from_host(&l, &[0xB0, 7, 0], now));
    }

    #[test]
    fn tilt_switches_on_with_a_tap_and_sends_its_angle() {
        let t = ctl(1, NRect::new(0.0, 0.0, 0.3, 0.3), Kind::Tilt { axis: TiltAxis::Pitch, target: Continuous::Cc { channel: 1, cc: 4, hires: false }, range: Range::new(0, 127), span_deg: 40.0 });
        let l = layout(vec![t]);
        let mut e = Engine::new(&l);
        let now = Instant::now();
        // Off: tilting sends nothing.
        assert!(sent(&e.tilt(&l, 10.0, 0.0)).is_empty());
        e.begin(&l, 0, 1, 0.1, 0.1, GEO, now);
        e.end(&l, 1, now);
        assert!(e.state(1).on);
        // Switched on at 10 degrees: that's the middle. +20 is the top.
        assert_eq!(sent(&e.tilt(&l, 30.0, 0.0)), vec![vec![0xB0, 4, 127]]);
        assert_eq!(sent(&e.tilt(&l, -10.0, 0.0)), vec![vec![0xB0, 4, 0]]);
    }

    #[test]
    fn page_pads_switch_pages() {
        let p = ctl(1, NRect::new(0.0, 0.0, 0.2, 0.2), Kind::Pad { mode: PadMode::Momentary, action: PadAction::Page { target: PageTarget::Next } });
        let mut l = layout(vec![p]);
        l.pages.push(Page { name: String::new(), controls: vec![] });
        let mut e = Engine::new(&l);
        let out = e.begin(&l, 0, 1, 0.1, 0.1, GEO, Instant::now());
        assert!(out.contains(&Out::Page(1)));
        assert!(sent(&out).is_empty());
    }
}
