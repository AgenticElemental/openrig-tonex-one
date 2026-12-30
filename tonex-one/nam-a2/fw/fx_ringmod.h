/* Ring modulator (FXCAT_FILTER / FXFLT_RINGMOD): sine carrier.
 * p0 = manual carrier 20 Hz .. 5 kHz (log), p1 = unused, p2 = level -12..+12 dB (64 = 0 dB), p3 = mix.
 * Extended settings: ext[0] = tracking ratio (0 = 0.5), ext[1] = reserved, ext[2] = tracking (0 = on). */
#ifndef TONEX_FX_RINGMOD_H
#define TONEX_FX_RINGMOD_H

#include "cold.h"
#include "fx.h"

COLD_TEXT void ringmod_reset_slot(int sidx);
COLD_TEXT void ringmod_process(int sidx, float l[DSP_MAX_BLOCK_SIZE], float r[DSP_MAX_BLOCK_SIZE],
                               const fx_run_t *b, const uint8_t ext[4]);

#endif
