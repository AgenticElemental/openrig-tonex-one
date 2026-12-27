//! Filter family (firmware `fx_process_filter`): a 2-pole Chamberlin state-variable filter with a
//! soft-saturated band-pass integrator, swept by an envelope, a pedal position or an LFO.
//!
//! Sub-models (`FxBlock::sub`):
//! - 0 Auto-Wah (Env Up): louder playing opens the filter. Resonant low-pass + band-pass.
//! - 1 Funk Wah (Env Down): louder playing closes the filter. Resonant low-pass + band-pass.
//! - 2 CryBaby Manual Wah: p0 is the pedal position (heel 0 .. toe 127). Vocal band-pass.
//! - 3 Q-Tron Bandpass: envelope up, vocal band-pass.
//! - 4 LFO Auto-Filter: p0 is the LFO rate (0.25 .. 7.75 Hz). Resonant low-pass + band-pass.
//! - 5 Ring Modulator (firmware `fx_ringmod.c`): sine ring modulator with direct YIN pitch
//!   tracking (default ratio 0.5, continuous phase), 10 ms mix/level/manual-freq smoothing,
//!   and input DC blocker.
//! - 6..7: no model of their own; the firmware runs them as 0 (Auto-Wah, Env Up).
//!
//! Knobs: wah p0 Sensitivity / Pedal / Rate, p1 Resonance, p2 Range, p3 Mix;
//! ringmod p0 Frequency (20 Hz..5 kHz log), p1 unused, p2 Level (-12..+12 dB), p3 Mix.

use crate::block::{BlockCtx, FxBlock};
use crate::math::{coef_ms, db_to_lin_approx, f_abs, fast_exp2, fast_tanh, lfo_sin_approx, Buf};

const RM_INC_PER_HZ: f32 = 4_294_967_296.0 / 48_000.0;
const RM_DC_R: f32 = 0.998_691;

#[inline(always)]
fn rm_sine(ph: u32) -> f32 {
    let x = (ph as i32) as f32 * (1.0 / 2_147_483_648.0);
    let y = 4.0 * x * (1.0 - f_abs(x));
    y + 0.225 * (y * f_abs(y) - y)
}

#[inline(always)]
fn rm_flush(v: f32) -> f32 {
    if (v.to_bits() & 0x7F80_0000) == 0x7F80_0000 {
        return 0.0;
    }
    if f_abs(v) < 1e-20 {
        return 0.0;
    }
    v.clamp(-16.0, 16.0)
}

#[derive(Clone, Debug, Default)]
struct RingModState {
    phase: u32,
    inc: f32,
    mix: f32,
    gain: f32,
    xl1: f32,
    yl1: f32,
    xr1: f32,
    yr1: f32,
    tracked_hz: f32,
    last_seq: u16,
    primed: bool,
    tracking_valid: bool,
    fresh: bool,
}

/// The firmware's per-slot filter state (`flt_*` in `fx_slot_state_t`) plus Ring Modulator state
/// (`fx_ringmod.c` `g_rm`).
#[derive(Clone, Debug)]
pub struct Filter {
    env: f32,
    lfo_ph: u32,
    ic1_l: f32,
    ic2_l: f32,
    ic1_r: f32,
    ic2_r: f32,
    rm: RingModState,
    was_ringmod: bool,
}

impl Default for Filter {
    fn default() -> Self {
        Self {
            env: 0.0,
            lfo_ph: 0,
            ic1_l: 0.0,
            ic2_l: 0.0,
            ic1_r: 0.0,
            ic2_r: 0.0,
            rm: RingModState { fresh: true, ..RingModState::default() },
            was_ringmod: false,
        }
    }
}

impl Filter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Back to the power-on state (firmware `fx_reset_slot_state`).
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn process(&mut self, l: &mut Buf, r: &mut Buf, b: &FxBlock, ctx: &BlockCtx) {
        let m = b.sub & 7;
        if m == 5 {
            if !self.was_ringmod {
                self.rm = RingModState { fresh: true, ..RingModState::default() };
                self.was_ringmod = true;
            }
            self.process_ringmod(l, r, b, ctx);
            return;
        }
        self.was_ringmod = false;
        let p0 = b.p[0] as f32 * (1.0 / 127.0);
        let q_n = b.p[1] as f32 * (1.0 / 127.0);
        let rng = b.p[2] as f32 * (1.0 / 127.0);
        let mix = b.p[3] as f32 * (1.0 / 127.0);

        // Damping k = 1/Q: lower k = sharper vocal peak (0.16 .. 0.82)
        let k = 0.82 - q_n * 0.66;
        let mut env = self.env;
        let mut lph = self.lfo_ph;
        let dph = ((0.25 + p0 * 7.5) * 89_478.485) as u32;

        let (mut ic1l, mut ic2l) = (self.ic1_l, self.ic2_l);
        let (mut ic1r, mut ic2r) = (self.ic1_r, self.ic2_r);

        for i in 0..48 {
            let xl = l[i];
            let xr = r[i];
            let pk = if f_abs(xl) > f_abs(xr) { f_abs(xl) } else { f_abs(xr) };
            if pk > env {
                env += 0.045 * (pk - env);
            } else {
                env += 0.000_55 * (pk - env);
            }

            let sweep = if m == 2 {
                p0
            } else if m == 4 {
                let s = 0.5 + 0.5 * lfo_sin_approx(lph);
                lph = lph.wrapping_add(dph);
                s
            } else {
                let sens = 1.5 + p0 * 14.0;
                let mut e = env * sens;
                if e > 1.0 {
                    e = 1.0;
                }
                if m == 1 {
                    1.0 - e
                } else {
                    e
                }
            };

            // sweep 0..1 → 260 Hz × 2^(base + sweep·span), capped at 4.2 kHz
            let base_oct = 0.6 * rng;
            let span_oct = 1.6 + 1.8 * rng;
            let mut fc = 260.0 * fast_exp2(base_oct + sweep * span_oct);
            if fc > 4200.0 {
                fc = 4200.0;
            }
            #[allow(clippy::approx_constant)] // the firmware's literal, digit for digit
            let mut f = fc * (6.283_185_3 / 48_000.0);
            if f > 0.55 {
                f = 0.55;
            }

            let hpl = xl - k * ic1l - ic2l;
            ic1l = fast_tanh(ic1l + f * hpl);
            ic2l += f * ic1l;

            let hpr = xr - k * ic1r - ic2r;
            ic1r = fast_tanh(ic1r + f * hpr);
            ic2r += f * ic1r;

            let (wl, wr) = if m == 2 || m == 3 {
                (ic1l * 1.45 + ic2l * 0.25, ic1r * 1.45 + ic2r * 0.25)
            } else {
                (ic2l * 0.85 + ic1l * 0.85, ic2r * 0.85 + ic1r * 0.85)
            };

            l[i] = xl * (1.0 - mix) + wl * mix;
            r[i] = xr * (1.0 - mix) + wr * mix;
        }

        self.env = env;
        self.lfo_ph = lph;
        self.ic1_l = ic1l;
        self.ic2_l = ic2l;
        self.ic1_r = ic1r;
        self.ic2_r = ic2r;
    }

    fn process_ringmod(&mut self, l: &mut Buf, r: &mut Buf, b: &FxBlock, ctx: &BlockCtx) {
        let s = &mut self.rm;
        if s.fresh {
            s.fresh = false;
            s.last_seq = ctx.pitch.seq0;
        }
        let mut new_pitch = false;
        if ctx.pitch.seq != s.last_seq {
            s.last_seq = ctx.pitch.seq;
            if (38.0..=1350.0).contains(&ctx.pitch.freq_hz) {
                s.tracked_hz = ctx.pitch.freq_hz;
                s.tracking_valid = true;
                new_pitch = true;
            }
        }
        let manual_hz = 20.0 * fast_exp2(b.p[0] as f32 * (7.965_784 / 127.0));
        let t_hz = if s.tracking_valid { (s.tracked_hz * 0.5).clamp(20.0, 5000.0) } else { manual_hz };
        let t_inc = t_hz * RM_INC_PER_HZ;
        let t_mix = b.p[3] as f32 * (1.0 / 127.0);
        let lv = b.p[2] as f32 - 64.0;
        let db = lv * if lv < 0.0 { 12.0 / 64.0 } else { 12.0 / 63.0 };
        let t_gain = if lv > 0.0 { 1.0 / db_to_lin_approx(-db) } else { db_to_lin_approx(db) };
        if !s.primed {
            s.inc = t_inc;
            s.mix = t_mix;
            s.gain = t_gain;
            s.primed = true;
        } else if new_pitch {
            // Follow accepted YIN estimates directly with continuous phase (no pitch glide).
            s.inc = t_inc;
        }
        let k = coef_ms(10.0);
        let mut ph = s.phase;
        let (mut inc, mut mix, mut gain) = (s.inc, s.mix, s.gain);
        let (mut xl1, mut yl1, mut xr1, mut yr1) = (s.xl1, s.yl1, s.xr1, s.yr1);
        for i in 0..48 {
            inc += k * (t_inc - inc);
            mix += k * (t_mix - mix);
            gain += k * (t_gain - gain);
            let c = rm_sine(ph);
            ph = ph.wrapping_add(inc as u32);
            let xl = rm_flush(l[i]);
            let xr = rm_flush(r[i]);
            yl1 = xl - xl1 + RM_DC_R * yl1;
            xl1 = xl;
            yr1 = xr - xr1 + RM_DC_R * yr1;
            xr1 = xr;
            l[i] = (xl + mix * (yl1 * c - xl)) * gain;
            r[i] = (xr + mix * (yr1 * c - xr)) * gain;
        }
        s.phase = ph;
        s.inc = inc;
        s.mix = mix;
        s.gain = gain;
        s.xl1 = rm_flush(xl1);
        s.xr1 = rm_flush(xr1);
        s.yl1 = rm_flush(yl1);
        s.yr1 = rm_flush(yr1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsp::modulation::test_util::torture;

    #[test]
    fn every_sub_stays_finite() {
        let mut f = Filter::new();
        torture(|l, r, b, ctx| f.process(l, r, b, ctx));
    }

    #[test]
    fn ringmod_dry_unity_tracking_glide_and_nan_recovery() {
        let dry = [0.0f32; 48];
        let mut f = Filter::new();
        let mut ctx = BlockCtx::new(&dry);
        ctx.pitch.seq0 = 5;
        ctx.pitch.seq = 5;
        ctx.pitch.freq_hz = 440.0;

        // Dry Mix=0 is unity and stale seq before reset is ignored.
        let b_dry = FxBlock::new(5, [64, 64, 64, 0]);
        let mut l = [0.25f32; 48];
        let mut r = [-0.25f32; 48];
        f.process(&mut l, &mut r, &b_dry, &ctx);
        assert!((l[0] - 0.25).abs() < 1e-6 && (r[0] + 0.25).abs() < 1e-6);
        assert!(!f.rm.tracking_valid);

        // New pitch reading snaps directly to 220 Hz on the first block (no extra pitch glide).
        let b_wet = FxBlock::new(5, [64, 64, 64, 127]);
        ctx.pitch.seq = 6;
        f.process(&mut l, &mut r, &b_wet, &ctx);
        let after_one = f.rm.inc / RM_INC_PER_HZ;
        assert!((after_one - 220.0).abs() < 0.5, "expected direct snap to 220 Hz, got {after_one}");

        // NaN / Inf inputs recover cleanly; extreme finite samples clamp to +-16.0.
        l[0] = f32::NAN;
        r[0] = f32::INFINITY;
        f.process(&mut l, &mut r, &b_wet, &ctx);
        assert!(l.iter().chain(r.iter()).all(|x| x.is_finite()));
        assert_eq!(rm_flush(20.0), 16.0);
        assert_eq!(rm_flush(-20.0), -16.0);

        // Switching Ring Mod -> Auto-Wah -> Ring Mod resets RingModState cleanly.
        let b_wah = FxBlock::new(0, [64, 64, 64, 127]);
        f.process(&mut l, &mut r, &b_wah, &ctx);
        ctx.pitch.seq0 = 6;
        ctx.pitch.freq_hz = 660.0;
        f.process(&mut l, &mut r, &b_wet, &ctx);
        assert!(!f.rm.tracking_valid, "re-entering Ring Mod must clear stale tracking_valid");
        let manual_hz = 20.0 * fast_exp2(64.0 * (7.965_784 / 127.0));
        assert!((f.rm.inc / RM_INC_PER_HZ - manual_hz).abs() < 0.5);
    }
}
