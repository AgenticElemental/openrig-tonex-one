/* Opt-in Soft Parameter Takeover (Pickup) and ik125 pickup label formatting (v1.4.6, #202).
 * Pure C header with zero hardware dependencies so host tests exercise the exact same logic. */
#ifndef TONEX_KNOB_PICKUP_H
#define TONEX_KNOB_PICKUP_H

#include <stdint.h>

#define KNOB_PICKUP_TOL     0.025f
#define KNOB_PICKUP_EXT_TOL 0.025f

enum {
    KNOB_PICKUP_APPLY     = 0,
    KNOB_PICKUP_CAUGHT    = 1,
    KNOB_PICKUP_TURN_UP   = 2,
    KNOB_PICKUP_TURN_DOWN = 3
};

typedef struct {
    uint8_t latched;
    float   last_applied;
} knob_pickup_slot_t;

typedef struct {
    uint8_t valid;
    uint8_t active_slot;
    uint8_t alt_layer;
    uint8_t stomp_mode;
    uint8_t pb_focus;
    uint8_t enabled;
} knob_pickup_ctx_t;

static inline float knob_pickup_fabsf(float x) {
    return (x < 0.0f) ? -x : x;
}

static inline float knob_pickup_clamp01(float x) {
    if (x < 0.0f) return 0.0f;
    if (x > 1.0f) return 1.0f;
    return x;
}

static inline void knob_pickup_unlatch_all(knob_pickup_slot_t *slots, unsigned count) {
    for (unsigned i = 0u; i < count; i++) {
        slots[i].latched = 0u;
    }
}

static inline void knob_pickup_sync_ctx(knob_pickup_ctx_t *ctx,
                                        knob_pickup_slot_t *slots,
                                        unsigned count,
                                        uint8_t active_slot,
                                        uint8_t alt_layer,
                                        uint8_t stomp_mode,
                                        uint8_t pb_focus,
                                        uint8_t enabled) {
    uint8_t en = enabled ? 1u : 0u;
    if (!ctx->valid) {
        ctx->valid       = 1u;
        ctx->active_slot = active_slot;
        ctx->alt_layer   = alt_layer;
        ctx->stomp_mode  = stomp_mode;
        ctx->pb_focus    = pb_focus;
        ctx->enabled     = en;
        knob_pickup_unlatch_all(slots, count);
        return;
    }
    if (ctx->active_slot != active_slot ||
        ctx->alt_layer   != alt_layer   ||
        ctx->stomp_mode  != stomp_mode  ||
        ctx->pb_focus    != pb_focus    ||
        (en && !ctx->enabled)) {
        knob_pickup_unlatch_all(slots, count);
    }
    ctx->active_slot = active_slot;
    ctx->alt_layer   = alt_layer;
    ctx->stomp_mode  = stomp_mode;
    ctx->pb_focus    = pb_focus;
    ctx->enabled     = en;
}

static inline int knob_pickup_step(knob_pickup_slot_t *s,
                                   int enabled,
                                   float old_pos,
                                   float new_pos,
                                   float target) {
    if (!enabled || target < 0.0f) {
        s->latched      = 1u;
        s->last_applied = new_pos;
        return KNOB_PICKUP_APPLY;
    }
    target = knob_pickup_clamp01(target);
    if (s->latched && knob_pickup_fabsf(target - s->last_applied) > KNOB_PICKUP_EXT_TOL) {
        s->latched = 0u;
    }
    if (s->latched) {
        s->last_applied = new_pos;
        return KNOB_PICKUP_APPLY;
    }
    int near = (knob_pickup_fabsf(new_pos - target) <= KNOB_PICKUP_TOL);
    int crossed = (old_pos < target && new_pos >= target) ||
                  (old_pos > target && new_pos <= target);
    if (near || crossed) {
        s->latched      = 1u;
        s->last_applied = new_pos;
        return KNOB_PICKUP_CAUGHT;
    }
    return (new_pos < target) ? KNOB_PICKUP_TURN_UP : KNOB_PICKUP_TURN_DOWN;
}

static inline void knob_pickup_commit(knob_pickup_slot_t *s, float applied_val) {
    if (applied_val >= 0.0f) {
        s->last_applied = knob_pickup_clamp01(applied_val);
    }
}

/* Format pickup cue for ik125 8-char 14-segment display using hardware-proven ')' (CW/up)
 * and '(' (CCW/down) glyphs (see fw/ik125_tuner_text.h).
 *   0.0..9.9: "GAIN)5.0" / "GAIN(5.0"
 *   10.0:     "GAIN) 10" / "GAIN( 10" */
static inline void fmt_knob_pickup_0_10_text(char out[9], const char lbl4[4], float target, int turn_up) {
    target = knob_pickup_clamp01(target);
    int x10 = (int)(target * 100.0f + 0.5f);
    if (x10 > 100) x10 = 100;
    for (int i = 0; i < 4; i++) out[i] = lbl4[i] ? lbl4[i] : ' ';
    out[4] = turn_up ? ')' : '(';
    if (x10 >= 100) {
        out[5] = ' ';
        out[6] = '1';
        out[7] = '0';
    } else {
        out[5] = (char)('0' + (x10 / 10));
        out[6] = '.';
        out[7] = (char)('0' + (x10 % 10));
    }
    out[8] = '\0';
}

/* Convert Input Trim CC (0..127 -> -15.0..+15.0 dB, 64 = 0.0 dB) matching dsp.c exactly.
 * Returns magnitude in tenths of a dB (0..150); writes '-' when negative, '+' otherwise. */
static inline int knob_trim_cc_to_db10(uint8_t cc, char *sign_out) {
    int c = (int)(cc & 0x7Fu);
    int db10;
    if (c <= 64) {
        db10 = ((64 - c) * 150 + 32) / 64;
        if (sign_out) *sign_out = (db10 > 0) ? '-' : '+';
    } else {
        db10 = ((c - 64) * 150 + 31) / 63;
        if (sign_out) *sign_out = '+';
    }
    if (db10 > 150) db10 = 150;
    return db10;
}

/* Format Input Trim pickup cue for ik125 8-char 14-segment display:
 *   |db| >= 10.0: "IN)-12.0" / "IN(-12.0" / "IN)+12.0"
 *   |db| <  10.0: "IN )+3.5" / "IN (-3.5" */
static inline void fmt_trim_pickup_db_text(char out[9], uint8_t target_cc, int turn_up) {
    char sign = '+';
    int db10 = knob_trim_cc_to_db10(target_cc, &sign);
    int whole = db10 / 10;
    int frac  = db10 % 10;
    char arrow = turn_up ? ')' : '(';
    out[0] = 'I';
    out[1] = 'N';
    if (whole >= 10) {
        out[2] = arrow;
        out[3] = sign;
        out[4] = (char)('0' + (whole / 10));
        out[5] = (char)('0' + (whole % 10));
        out[6] = '.';
        out[7] = (char)('0' + frac);
    } else {
        out[2] = ' ';
        out[3] = arrow;
        out[4] = sign;
        out[5] = (char)('0' + whole);
        out[6] = '.';
        out[7] = (char)('0' + frac);
    }
    out[8] = '\0';
}

#endif /* TONEX_KNOB_PICKUP_H */
