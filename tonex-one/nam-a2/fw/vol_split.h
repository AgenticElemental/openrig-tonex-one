/* Pure helper for deciding whether the preset volume is applied just before
 * the first Delay/Reverb instead of at the output.
 *
 * Depends strictly on chain topology (block order, lanes, split mode, and
 * block categories), never on individual block enable states: toggling a
 * nonlinear block placed after Delay/Reverb must not flip the pre/post gain
 * split while a Delay/Reverb tank still holds audio recorded at the old level
 * (issue #171). */
#ifndef VOL_SPLIT_H
#define VOL_SPLIT_H

#include <stdint.h>
#include "fx.h"

#ifdef __arm__
#define VOL_SPLIT_FN static __attribute__((noinline, optimize("Os"), unused))
#else
#define VOL_SPLIT_FN static inline
#endif

static inline int cat_is_time_fx(uint8_t cat) {
    return cat == FXCAT_DELAY || cat == FXCAT_REVERB;
}

/* Blocks whose sound doesn't depend on input level, so a gain can move across them. */
static inline int block_is_linear(uint8_t blk, uint8_t cat) {
    return blk == FX_CAB1 || blk == FX_CAB2 || cat == FXCAT_EQ || cat == FXCAT_MOD || cat == FXCAT_MOD2
        || cat_is_time_fx(cat);
}

VOL_SPLIT_FN void append_lane(uint8_t *seq, int *n, const uint8_t *ord, const uint8_t *lanes, int lane) {
    for (int step = 0; step < FX_NUM_BLOCKS && *n < FX_NUM_BLOCKS; step++) {
        uint8_t blk = ord[step];
        if (blk < FX_NUM_BLOCKS && (lane < 0 || lanes[blk] == lane)) {
            seq[(*n)++] = blk;
        }
    }
}

/* The blocks in the order they are processed: PRE, A, B, POST in split mode (A before B is
 * conservative for what follows a block). Returns how many. */
VOL_SPLIT_FN int chain_run_order(uint8_t seq[FX_NUM_BLOCKS], const uint8_t *ord,
                                 const uint8_t *lanes, uint8_t split_en) {
    int n = 0;
    if (!split_en) {
        append_lane(seq, &n, ord, lanes, -1);
    } else {
        append_lane(seq, &n, ord, lanes, LANE_PRE);
        append_lane(seq, &n, ord, lanes, LANE_A);
        append_lane(seq, &n, ord, lanes, LANE_B);
        append_lane(seq, &n, ord, lanes, LANE_POST);
    }
    return n;
}

/* Can the preset volume be applied just before the first Delay/Reverb instead of at the output?
 * Yes when every block processed from there on is linear (regardless of enable state): the steady
 * sound is then the same, Delay/Reverb tails keep the volume of the preset that made them across
 * a preset switch (with the volume at the output, a tail took the NEW preset's volume: up to
 * +20 dB), and toggling a post-Reverb/Delay nonlinear block never shifts the tank gain. */
VOL_SPLIT_FN int volume_before_time_fx(const fx_block_t *fx, const uint8_t *ord,
                                       const uint8_t *lanes, uint8_t split_en, int has_tail) {
    uint8_t seq[FX_NUM_BLOCKS];
    int n = chain_run_order(seq, ord, lanes, split_en);
    int seen_time = 0;
    for (int i = 0; i < n; i++) {
        uint8_t blk = seq[i];
        uint8_t cat = fx_effective_cat(blk, fx[blk].model);
        if (cat_is_time_fx(cat)) {
            seen_time = 1;
        } else if (seen_time && !block_is_linear(blk, cat)) {
            return 0;
        }
    }
    return seen_time || has_tail;
}

#endif
