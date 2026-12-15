/* Dual-ADC HDR input stitcher for ToneX One (fw v1.3.56).
 *
 * The ToneX One's AK4619VN digitizes the single 1/4" guitar input through two parallel analog
 * paths:
 *   - ADC1L (high-gain, low-noise): +21.54 dB (11.944x) hotter than ADC1R, delivering ~123 dB
 *     dynamic range on quiet passages and sustain tails, but hard-clipping above ~0.95 FS on
 *     hot humbuckers.
 *   - ADC1R (low-gain, high-headroom): full ~+12 dBu instrument headroom matching standard
 *     DAW / HX Stomp / NAM input calibration, with ~18 dB higher quantization/analog noise floor.
 *
 * Empirically measured on live ToneX One hardware (simultaneous 24-bit raw ADC1L / ADC1R capture):
 *   - Polarity: +1 (in-phase)
 *   - Gain ratio G = ADC1L / ADC1R: 11.944 (+21.543 dB, flat to +/-0.01 dB across 70 Hz..3 kHz)
 *   - TDM128 RX alignment: SAI1 delivers ADC1L exactly 1 sample behind ADC1R (0.999 samples @
 *     1.5..3 kHz), so delaying ADC1R by 1 sample aligns both paths to < 0.01 samples (+14 dB tighter
 *     phase match on high-frequency transients).
 *   - Linearity: ADC1L stays linear within +/-0.05 dB up to 0.95 FS, clipping cleanly above 0.95.
 *
 * Prior to v1.3.56, dsp.c averaged 0.5 * (hw_l + hw_r), injecting ~+16.2 dB of unintended gain
 * and passing ADC1L's hard-clipped peaks straight into the rig even with zero blocks active.
 *
 * This module stitches both channels seamlessly onto the true ADC1R (0 dB reference) scale:
 *   - Below HDR_ADC_LO (0.40): 100% normalized ADC1L (ultra-low noise floor, full sustain).
 *   - Above HDR_ADC_HI (0.75): 100% 1-sample-aligned ADC1R (full analog headroom, zero clipping).
 *   - Between 0.40 and 0.75 (well inside ADC1L's linear region): C1 smoothstep crossfade driven
 *     by a zero-attack, ~42 ms-release peak envelope of max(|L|, G * |R|), clamped to
 *     HDR_ADC_ENV_CAP so loud transients switch on sample 0, avoid zero-crossing chatter, and let
 *     the 10 ms input DC blocker settle before blending back into ADC1L on note decay.
 *
 * Pure inline C header (zero OCRAM bloat, verified by fw/tests/test_hdr_adc.c). */
#ifndef TONEX_HDR_ADC_H
#define TONEX_HDR_ADC_H

#include <stdint.h>

/* Measured hardware analog ratio G = ADC2 (Slot 0) / ADC1 (Slot 2) and polarity (+1.0f).
 * Laboratory 20 Hz - 20 kHz loopback verified at 100% digital unity on live ToneX One:
 *   - Slot 0 = AK4619VN ADC2 (Reg 0x05 = 0x22, 0 dB PGA): +21.545 dB external gain, linear to +/-0.015 dB up to 0.97 FS
 *   - Slot 2 = AK4619VN ADC1 (Reg 0x04 = 0x22, 0 dB PGA): full ~+12.3 dBu unclipped analog headroom
 *   - Exact ratio G = 11.947 (+21.545 dB at 04=22 / 05=22, flat to +/-0.01 dB across 200 Hz..20 kHz)
 *   - ADC Digital Filter Reg 0x0A = 0x22 (Short-Delay Sharp Roll-off: -14 samples / -0.29 ms latency, zero pre-ringing)
 *   - Input Trim + HDR_ADC_REF_DB (0.0 dB net -> true ~+12.3 dBu 0 dBFS, fixing #53!) */
#ifndef HDR_ADC_GAIN
#define HDR_ADC_GAIN     11.947f        /* +21.545 dB measured on live ToneX One @ 04=22 / 05=22 */
#endif
#ifndef HDR_ADC_POLARITY
#define HDR_ADC_POLARITY 1.0f           /* +1.0f in-phase */
#endif
#ifndef HDR_ADC_REF_DB
#define HDR_ADC_REF_DB   0.0f           /* 0.0 dB ADC1 analog + 0.0 dB digital = 0.0 dB net (~+12.3 dBu 0 dBFS) */
#endif

/* Empirically measured on live full-size TONEX Pedal (ik129, PCM1863 Stereo I2S):
 *   - Slot 0 (hw_l) = unity / high-headroom reference; Slot 1 (hw_r) = high-gain low-noise path
 *   - Alignment: 0-sample lag (+0.011 smp fractional across 500 Hz..4 kHz, coh 1.0000), polarity +1
 *   - Linearity: flat +/-0.01 dB up to 0.96 FS; clips cleanly above 0.96 FS
 *   - Gain ratio: +20.337 dB (10.396x) on 0x2C rev, ~+20.8 dB on non-0x2C rev; hdr_adc_cal_update()
 *     auto-trims within [8.5, 13.5] onto each unit's exact analog ratio during linear playing. */
#define HDR_ADC_IK129_GAIN_NOM  10.396f
#define HDR_ADC_IK129_GAIN_MIN  8.5f
#define HDR_ADC_IK129_GAIN_MAX  13.5f
#define HDR_ADC_IK129_POLARITY  1.0f

#define HDR_ADC_INV_GAIN (1.0f / HDR_ADC_GAIN)
#define HDR_ADC_LO       0.65f          /* 100% normalized high-gain path below this peak level */
#define HDR_ADC_HI       0.90f          /* 100% unity path above this peak level (below 0.96 linear ceiling) */
#define HDR_ADC_ENV_CAP  1.65f          /* caps release hold to ~25 ms after a full-scale transient */
#define HDR_ADC_RELEASE  0.9995f        /* exp(-1/(0.042*48000)) -> ~42 ms time constant */

typedef struct {
    float env;
    float r_prev; /* 1-sample delay aligns ADC1R with ADC1L from SAI1 TDM128 RX (ToneX One only) */
} hdr_adc_t;

typedef struct {
    float gain;
    float inv_gain;
    float sum_hl;
    float sum_ll;
    float sum_hh;
    uint32_t count;
} hdr_adc_cal_t;

static inline void hdr_adc_reset(hdr_adc_t *s) {
    s->env = 0.0f;
    s->r_prev = 0.0f;
}

static inline void hdr_adc_cal_init(hdr_adc_cal_t *c, float nominal_gain) {
    c->gain     = nominal_gain;
    c->inv_gain = 1.0f / nominal_gain;
    c->sum_hl   = 0.0f;
    c->sum_ll   = 0.0f;
    c->sum_hh   = 0.0f;
    c->count    = 0u;
}

static inline float hdr_adc_step_aligned(hdr_adc_t *s, float hi, float lo,
                                         float gain, float inv_gain, float polarity) {
    float ahi = (hi < 0.0f) ? -hi : hi;
    float alo = (lo < 0.0f) ? -lo : lo;
    float alo_scaled = alo * gain;
    float m = (ahi > alo_scaled) ? ahi : alo_scaled;

    float env = s->env * HDR_ADC_RELEASE;
    if (m > env) env = m;
    if (env > HDR_ADC_ENV_CAP) env = HDR_ADC_ENV_CAP;
    else if (env < 1e-7f) env = 0.0f;
    s->env = env;

    float hi_norm = (polarity * hi) * inv_gain;
    if (env <= HDR_ADC_LO) return hi_norm;
    if (env >= HDR_ADC_HI) return lo;

    float t = (env - HDR_ADC_LO) * (1.0f / (HDR_ADC_HI - HDR_ADC_LO));
    float w = t * t * (3.0f - 2.0f * t);
    return hi_norm + w * (lo - hi_norm);
}

static inline float hdr_adc_step_cfg(hdr_adc_t *s, float l, float r_in,
                                     float gain, float inv_gain, float polarity) {
    float r = s->r_prev;
    s->r_prev = r_in;
    return hdr_adc_step_aligned(s, l, r, gain, inv_gain, polarity);
}

static inline float hdr_adc_step(hdr_adc_t *s, float l, float r_in) {
    return hdr_adc_step_cfg(s, l, r_in, HDR_ADC_GAIN, HDR_ADC_INV_GAIN, HDR_ADC_POLARITY);
}

static inline void hdr_adc_cal_update(hdr_adc_cal_t *c,
                                      const float *hi, const float *lo, int n,
                                      float polarity, float g_min, float g_max) {
    for (int i = 0; i < n; i++) {
        float h = polarity * hi[i];
        float ah = (h < 0.0f) ? -h : h;
        if (ah > 0.15f && ah < 0.85f) {
            float l = lo[i];
            c->sum_hl += h * l;
            c->sum_ll += l * l;
            c->sum_hh += h * h;
            c->count++;
        }
    }
    if (c->count >= 256u) {
        float ll = c->sum_ll;
        float hh = c->sum_hh;
        float hl = c->sum_hl;
        if (ll > 1e-6f && hh > 1e-6f && hl > 0.0f &&
            (hl * hl) >= 0.995f * ll * hh) {
            float g_meas = 0.5f * ((hl / ll) + (hh / hl));
            if (g_meas >= g_min && g_meas <= g_max) {
                float g = c->gain + 0.15f * (g_meas - c->gain);
                c->gain     = g;
                c->inv_gain = 1.0f / g;
            }
        }
        c->sum_hl = 0.0f;
        c->sum_ll = 0.0f;
        c->sum_hh = 0.0f;
        c->count  = 0u;
    }
}

#endif /* TONEX_HDR_ADC_H */
