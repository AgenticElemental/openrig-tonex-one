#ifndef TONEX_NAM_A2FULL_Q15_H
#define TONEX_NAM_A2FULL_Q15_H

#include <stdint.h>

#ifndef NAM_A2Q15_MAX_BLK
#define NAM_A2Q15_MAX_BLK 24
#endif

#define NAM_A2Q15_CH              8
#define NAM_A2Q15_LAYERS          23
#define NAM_A2Q15_PREWARM_SAMPLES 6347
#define NAM_A2Q15_NUM_WEIGHTS     12146

/* Sum of base lookback columns across all 23 layers:
 * 3 * (5+15+35+85+205+505+1195) + 14 + 182 = 6331, plus 2*MAX_BLK per layer for frame + mirror. */
#define NAM_A2Q15_RB_COLS_TOTAL   (6331 + 23 * 2 * NAM_A2Q15_MAX_BLK)
#define NAM_A2Q15_HBUF_COLS       (15 + NAM_A2Q15_MAX_BLK)

typedef struct __attribute__((aligned(8))) {
    /* Packed [og=0..1][k=0..K-1][j=0..3][4] as uint32_t quads (o0..o3) for 2f4o SMLAD */
    uint32_t conv_w[21 * 6 * 32 + 2 * 15 * 32]; /* 19,968 B */
    uint32_t lw_w[23 * 32];                     /*  2,944 B */
    /* Packed per-(layer, og) epilogue/pre-init constants (8-byte aligned, EVEN/ODD paired for M7 dual-issue):
     * conv_ep[l][og] = { cb0,mx0, cb1,mx1, cb2,mx2, cb3,mx3, cmp0,cmx0, cmp1,cmx1, cmp2,cmx2, cmp3,cmx3, hmul_w, 0 }
     * lw_ep[l][og]   = { lm0,lb0+32, lm1,lb1+32, lm2,lb2+32, lm3,lb3+32, rmul_w, 0 } */
    int32_t  conv_ep[23][2][18];                /*  3,312 B */
    int32_t  lw_ep[23][2][10];                  /*  1,840 B */
    int32_t  rechan_m[8];                       /*     32 B: SMMULR(x_q24, rechan_m[c]) -> Q14 */
    uint32_t head_w_q15[16 * 4];                /*    256 B: packed [k=0..15][j=0..3] int16x2 */
    float    head_out_scale;                    /*      4 B: head_scale * h_to_f / h_w_qs */
    float    head_out_bias;                     /*      4 B: head_b * head_scale */
} nam_a2full_q15_weights_t;

typedef struct __attribute__((aligned(8))) {
    int16_t rb[NAM_A2Q15_RB_COLS_TOTAL * NAM_A2Q15_CH];
    int16_t hbuf_q[(NAM_A2Q15_HBUF_COLS + NAM_A2Q15_MAX_BLK) * NAM_A2Q15_CH];
    int     wp[NAM_A2Q15_LAYERS];
    int     h_wp;
} nam_a2full_q15_state_t;

typedef struct {
    const nam_a2full_q15_weights_t *w;
    nam_a2full_q15_state_t         *st;
    int16_t                        *rb_ptr[NAM_A2Q15_LAYERS];
    int                             cols[NAM_A2Q15_LAYERS];
} nam_a2full_q15_t;

/* Quantize raw FP32 A2-Full weights (12,146 floats, namb order) into pure-integer Q15 SMLAD/SMMLAR
 * layout using provided per-layer activation peaks + head sum peak. Returns 0 on success. */
int  nam_a2full_q15_load_weights(nam_a2full_q15_weights_t *dst, const float *raw_w, int num_weights,
                                 const float in_peaks[23], const float act_peaks[23],
                                 float head_peak, float margin);

void nam_a2full_q15_bind(nam_a2full_q15_t *inst, const nam_a2full_q15_weights_t *w, nam_a2full_q15_state_t *st);
void nam_a2full_q15_init(nam_a2full_q15_t *inst, const nam_a2full_q15_weights_t *w, nam_a2full_q15_state_t *st);
void nam_a2full_q15_reset(nam_a2full_q15_t *inst);
void nam_a2full_q15_prewarm(nam_a2full_q15_t *inst);
void nam_a2full_q15_process(nam_a2full_q15_t *inst, const float *in, float *out, int num_frames);

#endif /* TONEX_NAM_A2FULL_Q15_H */
