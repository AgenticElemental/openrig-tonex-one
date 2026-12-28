/* Per-preset 180 deg output polarity invert with click-free 5 ms C2 S-curve ramp
 * (240 samples @ 48 kHz). Applied to the wet rig buffer before dry bypass mixing and
 * looper post-mix so dry DI tracks and bypassed guitar stay un-inverted. */
#ifndef TONEX_OUT_PHASE_H
#define TONEX_OUT_PHASE_H

#include <stdint.h>

#define OUT_PHASE_RAMP_SAMPLES 240
#define OUT_PHASE_STEP         (1.0f / 240.0f) /* 0.0 (normal) <-> 1.0 (inverted) in 5.0 ms @ 48 kHz */

/* Bit-level IEEE-754 finite check so NaN / +/-Inf self-heal works even under -ffast-math. */
static inline __attribute__((always_inline)) int out_phase_is_finite(float x) {
    union { float f; uint32_t u; } v;
    v.f = x;
    return (v.u & 0x7F800000u) != 0x7F800000u;
}

static inline __attribute__((always_inline)) void out_phase_apply_block(
    float *pos_state, float *buf_l, float *buf_r, int n, int invert)
{
    float u = *pos_state;
    if (!out_phase_is_finite(u)) {
        u = 0.0f;
        *pos_state = 0.0f;
    }
    if (!invert && u <= 0.0f) {
        *pos_state = 0.0f;
        return;
    }
    if (invert && u >= 1.0f) {
        *pos_state = 1.0f;
        for (int i = 0; i < n; i++) {
            buf_l[i] = -buf_l[i];
            buf_r[i] = -buf_r[i];
        }
        return;
    }
    if (u < 0.0f) u = 0.0f;
    else if (u > 1.0f) u = 1.0f;
    const float step = invert ? OUT_PHASE_STEP : -OUT_PHASE_STEP;
    for (int i = 0; i < n; i++) {
        u += step;
        if (u <= 0.0f) u = 0.0f;
        else if (u >= 1.0f) u = 1.0f;
        /* C2 smootherstep (zero 1st and 2nd derivatives at endpoints -> no corner click) */
        float s = u * u * u * (u * (u * 6.0f - 15.0f) + 10.0f);
        float g = 1.0f - 2.0f * s;
        buf_l[i] *= g;
        buf_r[i] *= g;
    }
    *pos_state = u;
}

#endif /* TONEX_OUT_PHASE_H */
