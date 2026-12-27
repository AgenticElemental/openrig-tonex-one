/* Pure, host-testable expression pedal state machine for the full-size TONEX Pedal (ik129)
 * EXT CONTROL TRS jack.
 *
 * Hardware measurements from #183 (RT1061):
 *   Tip  (wiper)  : GPIO_AD_B1_00 (ADC1 IN5), heel ~3, toe ~1122 of 4095, noise < 2
 *   Ring (supply) : GPIO_AD_B1_01 (ADC1 IN6) with 22 kOhm pull-up (pad 0xF000), ~1533 for ~13 kOhm
 *   Plug detect   : GPIO_B1_11 (GPIO2 bit 27), high = plugged in, low = empty
 *
 * Normalization is ratiometric (tip / ring) so variations in pot resistance and pull-up tolerance
 * cancel out. The initial toe ratio matches ~1122/1533 (0.72) and auto-widens smoothly up to 0.985
 * when a pedal with greater travel is swept.
 */
#ifndef TONEX_EXP_PEDAL_H
#define TONEX_EXP_PEDAL_H

#include <stdint.h>

#define EXP_RING_MIN          350u
#define EXP_RING_MAX          3600u
#define EXP_RING_LOST_MIN     250u
#define EXP_RING_LOST_MAX     3700u
#define EXP_TIP_OVER_RING     160u

#define EXP_CONNECT_TICKS     30u   /* 300 ms continuous valid plug + ring at 100 Hz */
#define EXP_RING_BAD_TICKS    5u    /* 50 ms invalid ring before disconnect */

#define EXP_MIN_RATIO_DEFAULT 0.015f
#define EXP_MAX_RATIO_DEFAULT 0.72f
#define EXP_MAX_RATIO_CEIL    0.985f

#define EXP_RING_ALPHA        0.08f
#define EXP_TIP_ALPHA         0.35f

#define EXP_DEADBAND_REST     0.008f
#define EXP_DEADBAND_ACTIVE   0.003f
#define EXP_ACTIVE_TICKS      60u

#define EXP_END_LO            0.004f
#define EXP_END_HI            0.996f

typedef struct {
    uint8_t connected;
    uint8_t stable_ticks;
    uint8_t ring_bad_ticks;
    uint8_t active_ticks;
    float   ring_f;
    float   tip_f;
    float   max_ratio;
    float   last_pos;
} exp_pedal_t;

static inline void exp_pedal_reset_conn(exp_pedal_t *e) {
    e->connected      = 0u;
    e->stable_ticks   = 0u;
    e->ring_bad_ticks = 0u;
    e->active_ticks   = 0u;
    e->ring_f         = 0.0f;
    e->tip_f          = 0.0f;
    e->max_ratio      = EXP_MAX_RATIO_DEFAULT;
    e->last_pos       = 0.0f;
}

static inline void exp_pedal_init(exp_pedal_t *e) {
    if (!e) return;
    exp_pedal_reset_conn(e);
}

static inline float exp_pedal_norm(exp_pedal_t *e) {
    if (!(e->ring_f > 1.0f)) return 0.0f;
    float ratio = e->tip_f / e->ring_f;
    if (ratio < 0.0f) ratio = 0.0f;
    if (ratio > e->max_ratio) {
        e->max_ratio = (ratio < EXP_MAX_RATIO_CEIL) ? ratio : EXP_MAX_RATIO_CEIL;
    }
    float span = e->max_ratio - EXP_MIN_RATIO_DEFAULT;
    if (span < 0.1f) span = 0.1f;
    float pos = (ratio - EXP_MIN_RATIO_DEFAULT) / span;
    if (!(pos > EXP_END_LO)) return 0.0f;
    if (pos >= EXP_END_HI) return 1.0f;
    return pos;
}

/* Advances the expression pedal state machine by dt_ticks (at 100 Hz / 10 ms per tick).
 * Returns 1 and writes *pos_out (0.0 .. 1.0) only when a connected pedal moves beyond deadband.
 * Never emits on plug-in, boot, or unplug. */
static inline int exp_pedal_step(
    exp_pedal_t *e,
    int plug_high,
    uint16_t tip_adc,
    uint16_t ring_adc,
    uint8_t dt_ticks,
    float *pos_out
) {
    if (!e || dt_ticks == 0u) return 0;

    if (!plug_high) {
        exp_pedal_reset_conn(e);
        return 0;
    }

    int tip_valid = ((uint32_t)tip_adc <= (uint32_t)ring_adc + EXP_TIP_OVER_RING);

    if (!e->connected) {
        int ring_ok = (ring_adc >= EXP_RING_MIN && ring_adc <= EXP_RING_MAX);
        if (!ring_ok || !tip_valid) {
            e->stable_ticks = 0u;
            e->ring_f       = 0.0f;
            e->tip_f        = 0.0f;
            return 0;
        }
        if (e->stable_ticks == 0u) {
            e->ring_f = (float)ring_adc;
            e->tip_f  = (float)tip_adc;
        } else {
            e->ring_f += EXP_RING_ALPHA * ((float)ring_adc - e->ring_f);
            e->tip_f  += EXP_TIP_ALPHA  * ((float)tip_adc  - e->tip_f);
        }
        uint32_t next_stable = (uint32_t)e->stable_ticks + (uint32_t)dt_ticks;
        e->stable_ticks = (next_stable >= 255u) ? 255u : (uint8_t)next_stable;
        if (e->stable_ticks >= EXP_CONNECT_TICKS) {
            e->connected      = 1u;
            e->ring_bad_ticks = 0u;
            e->active_ticks   = 0u;
            e->max_ratio      = EXP_MAX_RATIO_DEFAULT;
            e->last_pos       = exp_pedal_norm(e);
        }
        return 0;
    }

    int ring_lost = (ring_adc < EXP_RING_LOST_MIN || ring_adc > EXP_RING_LOST_MAX);
    if (ring_lost || !tip_valid) {
        uint32_t next_bad = (uint32_t)e->ring_bad_ticks + (uint32_t)dt_ticks;
        e->ring_bad_ticks = (next_bad >= 255u) ? 255u : (uint8_t)next_bad;
        if (e->ring_bad_ticks >= EXP_RING_BAD_TICKS) {
            exp_pedal_reset_conn(e);
        }
        return 0;
    }

    e->ring_bad_ticks = 0u;
    e->ring_f += EXP_RING_ALPHA * ((float)ring_adc - e->ring_f);
    e->tip_f  += EXP_TIP_ALPHA  * ((float)tip_adc  - e->tip_f);

    float pos = exp_pedal_norm(e);
    if (e->active_ticks > dt_ticks) e->active_ticks = (uint8_t)(e->active_ticks - dt_ticks);
    else e->active_ticks = 0u;

    float th = (e->active_ticks > 0u) ? EXP_DEADBAND_ACTIVE : EXP_DEADBAND_REST;
    float d  = pos - e->last_pos;
    if (d < 0.0f) d = -d;

    int hit_end = ((pos == 0.0f && e->last_pos > 0.0f) || (pos == 1.0f && e->last_pos < 1.0f));
    if (d > th || hit_end) {
        e->last_pos     = pos;
        e->active_ticks = EXP_ACTIVE_TICKS;
        if (pos_out) *pos_out = pos;
        return 1;
    }
    return 0;
}

#endif /* TONEX_EXP_PEDAL_H */
