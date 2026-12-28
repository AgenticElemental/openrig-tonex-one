//! Gate family (firmware `fx_process_gate`): 0 Classic Gate, 1 Hard Metal Gate,
//! 2 Downward Expander, 4 Soft Gate (sub 3 is reserved for `FX_MODEL_TWIN_ECHO`).

use crate::block::{BlockCtx, FxBlock, ToneCfg};
use crate::math::{db_to_lin_approx, f_abs, fast_exp2, fast_log2, Buf};

/// A gate's detector level, gain and hold, handed from the outgoing preset's first gate to the
/// incoming one on a preset switch (firmware `fx_gate_state_t`, GitHub #24).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GateState {
    pub env: f32,
    pub gain: f32,
    pub hold: u32,
}

impl Default for GateState {
    fn default() -> Self {
        Self { env: 0.0, gain: 0.0, hold: 0 }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Gate {
    pub st: GateState,
}

impl Gate {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset(&mut self) {
        self.st = GateState::default();
    }

    pub fn process(&mut self, l: &mut Buf, r: &mut Buf, b: &FxBlock, tone: &ToneCfg, ctx: &BlockCtx) {
        let st = &mut self.st;
        let sub = b.sub & 7;
        let thresh_db = -80.0 + (b.p[0] as f32 * (60.0 / 127.0));
        let sc: Option<&Buf> = if tone.gate_sidechain() { Some(ctx.dry) } else { None };

        if sub == 2 || sub == 4 {
            // Soft-knee C1 dB-domain loop shared by Downward Expander (2) and Soft Gate (4) (#190).
            let (slope, knee_db, rel_c, atk_c, env_atk, env_rel, floor_g) = if sub == 4 {
                let soft = b.p[2] as f32 * (1.0 / 127.0);
                let knee = 12.0 + soft * 24.0;
                let slp = 2.0 - soft * 1.4;
                let dec_ms = 40.0 + b.p[1] as f32 * (760.0 / 127.0);
                let rc = (1.0 / (dec_ms * 48.0)).min(0.004);
                let fg = b.p[3] as f32 * (0.50 / 127.0);
                (slp, knee, rc, 0.006f32, 0.015f32, 0.00015f32, fg)
            } else {
                let r_norm = b.p[1] as f32 * (1.0 / 126.0);
                let ratio = if b.p[1] >= 127 { 40.0 } else { 1.5 + r_norm * r_norm * 18.5 };
                let mut slp = ratio - 1.0;
                if slp > 30.0 {
                    slp = 30.0;
                }
                let knee = b.p[2] as f32 * (20.0 / 127.0);
                let rel_ms = fast_exp2(b.p[3] as f32 * (6.906_89 / 127.0));
                let mut rc = 1.0 / (rel_ms * 48.0);
                if rc > 0.008 {
                    rc = 0.008;
                }
                (slp, knee, rc, 0.005f32, 0.02f32, 0.00018f32, 0.0f32)
            };
            let half_k = 0.5 * knee_db;

            let mut env = st.env;
            let mut gn = st.gain;
            for i in 0..48 {
                let pk = match sc {
                    Some(sc) => f_abs(sc[i]),
                    None => {
                        let al = f_abs(l[i]);
                        let ar = f_abs(r[i]);
                        if al > ar {
                            al
                        } else {
                            ar
                        }
                    }
                };
                if pk > env {
                    env += env_atk * (pk - env);
                } else {
                    env += env_rel * (pk - env);
                }
                let env_db = 6.0206 * fast_log2(env + 1e-6);
                let under = thresh_db - env_db;
                let att_db = if under <= -half_k {
                    0.0
                } else if knee_db > 0.1 && under < half_k {
                    let x = under + half_k;
                    slope * (x * x) / (2.0 * knee_db)
                } else {
                    slope * under
                };
                let mut tgt_g = if att_db <= 0.01 {
                    1.0
                } else if att_db >= 78.0 {
                    0.0
                } else {
                    fast_exp2(-att_db * (1.0 / 6.0206))
                };
                if tgt_g < floor_g {
                    tgt_g = floor_g;
                }
                let c = if tgt_g > gn { atk_c } else { rel_c };
                gn += c * (tgt_g - gn);
                l[i] *= gn;
                r[i] *= gn;
            }
            st.env = env;
            st.gain = gn;
            st.hold = 0;
            return;
        }

        let hard = sub == 1;
        let thresh = db_to_lin_approx(thresh_db);
        let rel_ms = (if hard { 8.0 } else { 20.0 })
            + (b.p[1] as f32 * ((if hard { 180.0 } else { 480.0 }) / 127.0));
        let rel_coef = 1.0 / (rel_ms * 48.0);
        let hold_n = b.p[2] as u32 * if hard { 24 } else { 56 };
        let floor_g = if hard { 0.0 } else { b.p[3] as f32 * (0.35 / 127.0) };
        let atk_c = if hard { 0.25 } else { 0.010 };
        let (up_c, dn_c) = if hard { (0.45, 0.008) } else { (0.25, 0.002) };

        let mut env = st.env;
        let mut gn = st.gain;
        let mut hc = st.hold;
        for i in 0..48 {
            let pk = match sc {
                Some(sc) => f_abs(sc[i]),
                None => {
                    let al = f_abs(l[i]);
                    let ar = f_abs(r[i]);
                    if al > ar {
                        al
                    } else {
                        ar
                    }
                }
            };
            if pk > env {
                env += up_c * (pk - env);
            } else {
                env += dn_c * (pk - env);
            }
            if env >= thresh {
                hc = hold_n;
                gn += atk_c * (1.0 - gn);
            } else if hc > 0 {
                hc -= 1;
                gn += (if hard { 0.06 } else { atk_c }) * (1.0 - gn);
            } else {
                gn += rel_coef * (floor_g - gn);
            }
            l[i] *= gn;
            r[i] *= gn;
        }
        st.env = env;
        st.gain = gn;
        st.hold = hc;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run_sine(g: &mut Gate, b: &FxBlock, amp: f32, freq: f32, blocks: usize) -> (f32, f32) {
        let tone = ToneCfg::default();
        let dry = [0.0f32; 48];
        let ctx = BlockCtx::new(&dry);
        let mut min_g = 1.0f32;
        let mut max_g = 0.0f32;
        let mut phase = 0.0f32;
        let inc = std::f32::consts::TAU * freq / 48_000.0;
        for _ in 0..blocks {
            let mut l = [0.0f32; 48];
            let mut r = [0.0f32; 48];
            for i in 0..48 {
                let s = amp * phase.sin();
                l[i] = s;
                r[i] = s;
                phase += inc;
                if phase >= std::f32::consts::TAU {
                    phase -= std::f32::consts::TAU;
                }
            }
            g.process(&mut l, &mut r, b, &tone, &ctx);
            if g.st.gain < min_g {
                min_g = g.st.gain;
            }
            if g.st.gain > max_g {
                max_g = g.st.gain;
            }
        }
        (min_g, max_g)
    }

    #[test]
    fn soft_gate_knee_ripple_and_floor() {
        let mut g = Gate::new();
        let b_open = FxBlock { enabled: true, sub: 4, p: [42, 48, 64, 0] };
        let thresh_db = -80.0 + 42.0 * (60.0 / 127.0);
        // Well above threshold: opens cleanly to ~unity.
        let loud = 10.0f32.powf((thresh_db + 24.0) / 20.0);
        run_sine(&mut g, &b_open, loud, 196.0, 200);
        assert!(g.st.gain > 0.98, "expected unity above knee, got {}", g.st.gain);

        // -6 dB below threshold: gradual soft-knee attenuation (no binary cliff).
        let under = 10.0f32.powf((thresh_db - 6.0) / 20.0);
        run_sine(&mut g, &b_open, under, 196.0, 800);
        assert!(g.st.gain > 0.25 && g.st.gain < 0.85, "expected gradual knee gain at -6 dB, got {}", g.st.gain);

        // 82.4 Hz low E2 in the knee stays ripple-free (< 0.5 dB) once settled.
        let (_, _) = run_sine(&mut g, &b_open, under, 82.4, 1200);
        let (min_g, max_g) = run_sine(&mut g, &b_open, under, 82.4, 300);
        let ripple_db = 20.0 * (max_g / min_g.max(1e-6)).log10();
        assert!(ripple_db < 0.5, "soft gate 82.4 Hz ripple too high: {ripple_db:.3} dB");

        // Floor = 0 decays toward silence.
        run_sine(&mut g, &b_open, 0.0, 196.0, 1500);
        assert!(g.st.gain < 0.05, "floor=0 should decay toward silence, got {}", g.st.gain);

        // Floor = 32 clamps near 32 * 0.50 / 127 = 0.126.
        let mut g2 = Gate::new();
        let b_floor = FxBlock { enabled: true, sub: 4, p: [42, 48, 64, 32] };
        run_sine(&mut g2, &b_floor, loud, 196.0, 200);
        run_sine(&mut g2, &b_floor, 0.0, 196.0, 1500);
        assert!(g2.st.gain >= 0.12, "floor=32 should stay >= 0.12, got {}", g2.st.gain);
    }
}
