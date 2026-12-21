#include "nam_a2full_q15.h"
#include <string.h>

#if defined(__GNUC__) && defined(__ARM_ARCH_7EM__)
#define Q15_HOT_SEC __attribute__((section(".itcm"), noinline))
#else
#define Q15_HOT_SEC
#endif

static const uint8_t k_q15_dil[NAM_A2Q15_LAYERS] = {
    1, 3, 7, 17, 41, 101, 239,
    1, 3, 7, 17, 41, 101, 239,
    1, 13,
    1, 3, 7, 17, 41, 101, 239
};

static const uint8_t k_q15_taps[NAM_A2Q15_LAYERS] = {
    6, 6, 6, 6, 6, 6, 6,
    6, 6, 6, 6, 6, 6, 6,
    15, 15,
    6, 6, 6, 6, 6, 6, 6
};

static const uint16_t k_q15_w_off[NAM_A2Q15_LAYERS] = {
       0,  192,  384,  576,  768,  960, 1152,
    1344, 1536, 1728, 1920, 2112, 2304, 2496,
    2688, 3168,
    3648, 3840, 4032, 4224, 4416, 4608, 4800
};

static inline int16_t q15_round_clamp_w(float v) {
    float r = (v >= 0.0f) ? (v + 0.5f) : (v - 0.5f);
    int32_t iv = (int32_t)r;
    if (iv > 32767) iv = 32767;
    if (iv < -32767) iv = -32767;
    return (int16_t)iv;
}

static inline int32_t q15_round_i32_d(double v) {
    double r = (v >= 0.0) ? (v + 0.5) : (v - 0.5);
    if (r > 2147483647.0) return 2147483647;
    if (r < -2147483647.0) return -2147483647;
    return (int32_t)r;
}

static inline int16_t q15_ssat15(int32_t v) {
#if defined(__GNUC__) && defined(__ARM_ARCH_7EM__)
    int32_t r;
    __asm__("ssat %0, #15, %1" : "=r"(r) : "r"(v));
    return (int16_t)r;
#else
    if (v > 16383) return 16383;
    if (v < -16384) return -16384;
    return (int16_t)v;
#endif
}

static inline int16_t q15_round_clamp_x15(float v) {
#if defined(__GNUC__) && defined(__ARM_ARCH_7EM__) && defined(__ARM_FP)
    float tmp;
    int32_t iv;
    __asm__("vcvtr.s32.f32 %0, %2\n\t"
            "vmov %1, %0\n\t"
            "ssat %1, #16, %1"
            : "=&t"(tmp), "=r"(iv)
            : "t"(v));
    if (iv == -32768) iv = -32767;
    return (int16_t)iv;
#else
    return q15_round_clamp_w(v);
#endif
}

static inline int16_t q14_round_clamp_x(float v) {
#if defined(__GNUC__) && defined(__ARM_ARCH_7EM__) && defined(__ARM_FP)
    float tmp;
    int32_t iv;
    __asm__("vcvtr.s32.f32 %0, %2\n\t"
            "vmov %1, %0\n\t"
            "ssat %1, #15, %1"
            : "=&t"(tmp), "=r"(iv)
            : "t"(v));
    return (int16_t)iv;
#else
    float r = (v >= 0.0f) ? (v + 0.5f) : (v - 0.5f);
    return q15_ssat15((int32_t)r);
#endif
}

static inline int32_t q15_lrelu_i32(int32_t y, int32_t slope_q32) {
#if defined(__GNUC__) && defined(__ARM_ARCH_7EM__)
    __asm__("cmp %0, #0\n\t"
            "it lt\n\t"
            "smmulrlt %0, %0, %1"
            : "+r"(y) : "r"(slope_q32) : "cc");
    return y;
#else
    if (y < 0) {
        int64_t p = (int64_t)y * (int64_t)slope_q32 + (1LL << 31);
        return (int32_t)(p >> 32);
    }
    return y;
#endif
}

static inline int32_t q15_smmlar(int32_t a, int32_t b, int32_t acc) {
#if defined(__GNUC__) && defined(__ARM_ARCH_7EM__)
    int32_t r;
    __asm__("smmlar %0, %1, %2, %3" : "=r"(r) : "r"(a), "r"(b), "r"(acc));
    return r;
#else
    int64_t p = (int64_t)a * (int64_t)b + (1LL << 31);
    return acc + (int32_t)(p >> 32);
#endif
}

static inline int32_t q15_smmulr(int32_t a, int32_t b) {
#if defined(__GNUC__) && defined(__ARM_ARCH_7EM__)
    int32_t r;
    __asm__("smmulr %0, %1, %2" : "=r"(r) : "r"(a), "r"(b));
    return r;
#else
    int64_t p = (int64_t)a * (int64_t)b + (1LL << 31);
    return (int32_t)(p >> 32);
#endif
}

static inline int32_t q15_smlawb(int32_t a, int16_t b, int32_t acc) {
#if defined(__GNUC__) && defined(__ARM_ARCH_7EM__)
    int32_t r;
    __asm__("smlawb %0, %1, %2, %3" : "=r"(r) : "r"(a), "r"((int32_t)b), "r"(acc));
    return r;
#else
    return acc + (int32_t)(((int64_t)a * (int64_t)b) >> 16);
#endif
}

static inline int32_t q15_f2q24(float x) {
#if defined(__GNUC__) && defined(__ARM_ARCH_7EM__) && defined(__ARM_FP)
    float tmp;
    int32_t iv;
    __asm__("vcvtr.s32.f32 %0, %2\n\t"
            "vmov %1, %0"
            : "=&t"(tmp), "=r"(iv)
            : "t"(x * 16777216.0f));
    return iv;
#else
    double v = (double)x * 16777216.0;
    return q15_round_i32_d(v);
#endif
}

static inline int16_t q15_ssat16_sym(int32_t v) {
#if defined(__GNUC__) && defined(__ARM_ARCH_7EM__)
    int32_t r;
    __asm__("ssat %0, #16, %1" : "=r"(r) : "r"(v));
    if (r == -32768) r = -32767;
    return (int16_t)r;
#else
    if (v > 32767) return 32767;
    if (v < -32767) return -32767;
    return (int16_t)v;
#endif
}

static inline uint32_t q15_pkhbt_sat(int32_t lo, int32_t hi) {
#if defined(__GNUC__) && defined(__ARM_ARCH_7EM__)
    uint32_t a, b, r;
    __asm__("ssat %0, #15, %3\n\t"
            "ssat %1, #15, %4\n\t"
            "pkhbt %2, %0, %1, lsl #16"
            : "=&r"(a), "=&r"(b), "=r"(r)
            : "r"(lo), "r"(hi));
    return r;
#else
    return ((uint32_t)(uint16_t)q15_ssat15(hi) << 16) | (uint32_t)(uint16_t)q15_ssat15(lo);
#endif
}

static inline uint32_t pack_i16x2(int16_t lo, int16_t hi) {
    return ((uint32_t)(uint16_t)hi << 16) | (uint32_t)(uint16_t)lo;
}

static inline float q15_fabs(float x) {
    return (x < 0.0f) ? -x : x;
}

int nam_a2full_q15_load_weights(nam_a2full_q15_weights_t *dst, const float *raw_w, int num_weights,
                                const float in_peaks[23], const float act_peaks[23],
                                float head_peak, float margin) {
    if (!dst || !raw_w || num_weights != NAM_A2Q15_NUM_WEIGHTS) return -1;
    if (margin < 1.0f) margin = 1.5f;
    const float *src = raw_w;

    float rechan_raw[8];
    for (int o = 0; o < 8; o++) rechan_raw[o] = *src++;

    const double x_qmax = 16383.0;
    const double w_l1_cap = 130000.0;

    double x_rng[23], a_rng[23];
    for (int l = 0; l < NAM_A2Q15_LAYERS; l++) {
        double xr = (in_peaks ? (double)in_peaks[l] : 2.0) * (double)margin;
        double ar = (act_peaks ? (double)act_peaks[l] : 2.0) * (double)margin;
        if (xr < 1e-4) xr = 1e-4;
        if (ar < 1e-4) ar = 1e-4;
        x_rng[l] = xr;
        a_rng[l] = ar;
    }
    for (int o = 0; o < 8; o++) {
        dst->rechan_m[o] = q15_round_i32_d((double)rechan_raw[o] * (x_qmax / x_rng[0]) * 256.0);
    }
    double head_rng = ((head_peak > 1e-4f) ? (double)head_peak : 4.0) * (double)margin;
    const double head_acc_unit = 4194304.0; /* 2^22: leaves 8 extra fractional bits over Q14 (>> 8 -> Q14) */
    double h_q14_to_f = head_rng / 16384.0;

    float tmp_conv[8 * 15 * 8];
    float tmp_lw[8 * 8];
    float cb[8], mx[8], lb[8];

    for (int l = 0; l < NAM_A2Q15_LAYERS; l++) {
        const int K = (int)k_q15_taps[l];
        for (int o = 0; o < 8; o++)
            for (int j = 0; j < 8; j++)
                for (int k = 0; k < K; k++)
                    tmp_conv[(o * K + k) * 8 + j] = *src++;
        for (int o = 0; o < 8; o++) cb[o] = *src++;
        for (int o = 0; o < 8; o++) mx[o] = *src++;
        for (int o = 0; o < 8; o++)
            for (int j = 0; j < 8; j++)
                tmp_lw[o * 8 + j] = *src++;
        for (int o = 0; o < 8; o++) lb[o] = *src++;

        double x_scale = x_rng[l] / x_qmax;
        double a_scale = a_rng[l] / x_qmax;
        double y_unit  = x_qmax / a_rng[l]; /* Y_EXTRA = 0: SMMULR directly outputs rounded Q14 */

        int16_t qconv[8 * 15 * 8];
        int16_t qlw[8 * 8];
        int32_t cb_acc_l[8], mx_acc_l[8], cm_pos_l[8], cm_xor_l[8];
        int32_t lm_l[8], lbq32_l[8];
        const int X_EXTRA = 6;
        for (int o = 0; o < 8; o++) {
            float wmax = 1e-12f, wl1 = 1e-12f;
            for (int i = 0; i < K * 8; i++) {
                float av = q15_fabs(tmp_conv[o * K * 8 + i]);
                if (av > wmax) wmax = av;
                wl1 += av;
            }
            double qs = 32767.0 / (double)wmax;
            if (qs * (double)wl1 > w_l1_cap) qs = w_l1_cap / (double)wl1;
            double est_c = (double)wl1 * x_rng[l] + (double)q15_fabs(cb[o]) + 2.0 * (double)q15_fabs(mx[o]);
            double qcap1 = (1.9e9 * x_scale) / (est_c + 1e-12);
            double qcap2 = (2.0e9 * x_scale) / ((double)q15_fabs(mx[o]) * 2.0 + 1e-12);
            if (qs > qcap1) qs = qcap1;
            if (qs > qcap2) qs = qcap2;
            for (int i = 0; i < K * 8; i++) {
                qconv[o * K * 8 + i] = q15_round_clamp_w((float)((double)tmp_conv[o * K * 8 + i] * qs));
            }
            cb_acc_l[o] = q15_round_i32_d((double)cb[o] * (qs / x_scale));
            mx_acc_l[o] = q15_round_i32_d((double)mx[o] * (qs / x_scale) * 2.0);
            int32_t cmp = q15_round_i32_d((x_scale / qs) * y_unit * 4294967296.0);
            int32_t cmn = q15_round_i32_d((x_scale / qs) * y_unit * 0.01 * 4294967296.0);
            cm_pos_l[o] = cmp;
            cm_xor_l[o] = (int32_t)((uint32_t)cmn ^ (uint32_t)cmp);

            float lwmax = 1e-12f, lwl1 = 1e-12f;
            for (int j = 0; j < 8; j++) {
                float av = q15_fabs(tmp_lw[o * 8 + j]);
                if (av > lwmax) lwmax = av;
                lwl1 += av;
            }
            double lqs = 32767.0 / (double)lwmax;
            if (lqs * (double)lwl1 > w_l1_cap) lqs = w_l1_cap / (double)lwl1;
            if (l < NAM_A2Q15_LAYERS - 1) {
                for (int j = 0; j < 8; j++) {
                    qlw[o * 8 + j] = q15_round_clamp_w((float)((double)tmp_lw[o * 8 + j] * lqs));
                }
                double nx_unit = (x_qmax * (double)(1 << X_EXTRA)) / x_rng[l + 1];
                lm_l[o]    = q15_round_i32_d((a_scale / lqs) * nx_unit * 4294967296.0);
                lbq32_l[o] = q15_round_i32_d((double)lb[o] * nx_unit) + (1 << (X_EXTRA - 1));
            } else {
                for (int j = 0; j < 8; j++) qlw[o * 8 + j] = 0;
                lm_l[o]    = 0;
                lbq32_l[o] = 0;
            }
        }
        int32_t hmul_w_l = q15_round_i32_d(
            (a_rng[l] / x_qmax) * (head_acc_unit / head_rng) * 65536.0);
        int32_t rmul_w_l = (l < NAM_A2Q15_LAYERS - 1)
            ? q15_round_i32_d((x_rng[l] / x_rng[l + 1]) * (double)(1 << X_EXTRA) * 65536.0)
            : 0;
        for (int og = 0; og < 2; og++) {
            int32_t *ce = dst->conv_ep[l][og];
            int32_t *le = dst->lw_ep[l][og];
            for (int i = 0; i < 4; i++) {
                int o = og * 4 + i;
                ce[i * 2]          = cb_acc_l[o];
                ce[i * 2 + 1]      = mx_acc_l[o];
                ce[8 + i * 2]      = cm_pos_l[o];
                ce[8 + i * 2 + 1]  = cm_xor_l[o];
                le[i * 2]          = lm_l[o];
                le[i * 2 + 1]      = lbq32_l[o];
            }
            ce[16] = hmul_w_l;
            ce[17] = 0;
            le[8]  = rmul_w_l;
            le[9]  = 0;
        }

        uint32_t *cw_dst = dst->conv_w + k_q15_w_off[l];
        uint32_t *lw_dst = dst->lw_w + l * 32;
        for (int og = 0; og < 2; og++) {
            int o0 = og * 4, o1 = o0 + 1, o2 = o0 + 2, o3 = o0 + 3;
            for (int k = 0; k < K; k++) {
                const int16_t *p0 = qconv + (o0 * K + k) * 8;
                const int16_t *p1 = qconv + (o1 * K + k) * 8;
                const int16_t *p2 = qconv + (o2 * K + k) * 8;
                const int16_t *p3 = qconv + (o3 * K + k) * 8;
                for (int j = 0; j < 4; j++) {
                    *cw_dst++ = pack_i16x2(p0[j * 2], p0[j * 2 + 1]);
                    *cw_dst++ = pack_i16x2(p1[j * 2], p1[j * 2 + 1]);
                    *cw_dst++ = pack_i16x2(p2[j * 2], p2[j * 2 + 1]);
                    *cw_dst++ = pack_i16x2(p3[j * 2], p3[j * 2 + 1]);
                }
            }
            const int16_t *l0 = qlw + o0 * 8;
            const int16_t *l1 = qlw + o1 * 8;
            const int16_t *l2 = qlw + o2 * 8;
            const int16_t *l3 = qlw + o3 * 8;
            for (int j = 0; j < 4; j++) {
                *lw_dst++ = pack_i16x2(l0[j * 2], l0[j * 2 + 1]);
                *lw_dst++ = pack_i16x2(l1[j * 2], l1[j * 2 + 1]);
                *lw_dst++ = pack_i16x2(l2[j * 2], l2[j * 2 + 1]);
                *lw_dst++ = pack_i16x2(l3[j * 2], l3[j * 2 + 1]);
            }
        }
    }

    float tmp_hw[16 * 8];
    float hwmax = 1e-12f, hwl1 = 1e-12f;
    for (int j = 0; j < 8; j++) {
        for (int k = 0; k < 16; k++) {
            float v = *src++;
            tmp_hw[k * 8 + j] = v;
            float av = q15_fabs(v);
            if (av > hwmax) hwmax = av;
            hwl1 += av;
        }
    }
    float hqs = 32767.0f / hwmax;
    if (hqs * hwl1 > w_l1_cap) hqs = w_l1_cap / hwl1;
    for (int k = 0; k < 16; k++) {
        for (int j = 0; j < 4; j++) {
            int16_t w0 = q15_round_clamp_w(tmp_hw[k * 8 + j * 2 + 0] * hqs);
            int16_t w1 = q15_round_clamp_w(tmp_hw[k * 8 + j * 2 + 1] * hqs);
            dst->head_w_q15[k * 4 + j] = pack_i16x2(w0, w1);
        }
    }
    float head_b = *src++;
    float head_scale = *src++;
    dst->head_out_scale = (float)((double)head_scale * h_q14_to_f / (double)hqs);
    dst->head_out_bias  = head_b * head_scale;
    return 0;
}

void nam_a2full_q15_reset(nam_a2full_q15_t *inst) {
    memset(inst->st, 0, sizeof(*inst->st));
}

void nam_a2full_q15_bind(nam_a2full_q15_t *inst, const nam_a2full_q15_weights_t *w, nam_a2full_q15_state_t *st) {
    inst->w  = w;
    inst->st = st;
    int16_t *p = st->rb;
    for (int l = 0; l < NAM_A2Q15_LAYERS; l++) {
        int cols = ((int)k_q15_taps[l] - 1) * (int)k_q15_dil[l] + NAM_A2Q15_MAX_BLK;
        inst->rb_ptr[l] = p;
        inst->cols[l]   = cols;
        p += (cols + NAM_A2Q15_MAX_BLK) * NAM_A2Q15_CH;
    }
}

void nam_a2full_q15_init(nam_a2full_q15_t *inst, const nam_a2full_q15_weights_t *w, nam_a2full_q15_state_t *st) {
    nam_a2full_q15_bind(inst, w, st);
    nam_a2full_q15_reset(inst);
}

typedef struct {
    const int16_t *const *taps_base; /* +0 */
    const uint32_t       *wp;        /* +4 */
    const int32_t        *ep;        /* +8: conv_ep[l][og] (17 ints) */
    const uint32_t       *x_q15;     /* +12: packed [x0 | x1<<16] per pair */
    int32_t              *hnew_i;    /* +16 */
    uint32_t             *act_q;     /* +20 */
    int32_t               n_pairs;   /* +24 */
    int32_t               K;         /* +28 */
} q15_conv_ctx_t;

typedef struct {
    const uint32_t *act_q;   /* +0 */
    const uint32_t *wp;      /* +4 */
    const int32_t  *ep;      /* +8: lw_ep[l][og] (12 ints) */
    const int16_t  *cur_f;   /* +12 */
    uint32_t       *dst_u32; /* +16 */
    int32_t         n_pairs; /* +20 */
} q15_1x1_ctx_t;

#if defined(__GNUC__) && defined(__ARM_ARCH_7EM__) && defined(__thumb2__)

/* 2-frame x 4-output software-pipelined SMLAD/SMUAD macros (pure 32-bit LDRs, >=2-cyc load-use). */
#define Q15_2F4O_GRP_SMUAD(WOFF, NX) \
    "smuad  r4,  r2, r12\n\t" \
    "ldr    lr,  [r1, #" #WOFF "+4]\n\t" \
    "smuad  r5,  r3, r12\n\t" \
    "ldr    r12, [r1, #" #WOFF "+8]\n\t" \
    "smuad  r6,  r2, lr\n\t" \
    "smuad  r7,  r3, lr\n\t" \
    "ldr    lr,  [r1, #" #WOFF "+12]\n\t" \
    "smuad  r8,  r2, r12\n\t" \
    "smuad  r9,  r3, r12\n\t" \
    "ldr    r12, [r1, #" #WOFF "+16]\n\t" \
    "smuad  r10, r2, lr\n\t" \
    "ldr    r2,  [r0, #" #NX "]\n\t" \
    "smuad  r11, r3, lr\n\t" \
    "ldr    r3,  [r0, #" #NX "+16]\n\t"

#define Q15_2F4O_GRP(WOFF, NX) \
    "smlad  r4,  r2, r12, r4\n\t" \
    "ldr    lr,  [r1, #" #WOFF "+4]\n\t" \
    "smlad  r5,  r3, r12, r5\n\t" \
    "ldr    r12, [r1, #" #WOFF "+8]\n\t" \
    "smlad  r6,  r2, lr,  r6\n\t" \
    "smlad  r7,  r3, lr,  r7\n\t" \
    "ldr    lr,  [r1, #" #WOFF "+12]\n\t" \
    "smlad  r8,  r2, r12, r8\n\t" \
    "smlad  r9,  r3, r12, r9\n\t" \
    "ldr    r12, [r1, #" #WOFF "+16]\n\t" \
    "smlad  r10, r2, lr,  r10\n\t" \
    "ldr    r2,  [r0, #" #NX "]\n\t" \
    "smlad  r11, r3, lr,  r11\n\t" \
    "ldr    r3,  [r0, #" #NX "+16]\n\t"

/* Biased-by-(-4) tap group with pre-indexed writeback on j=2: reads [orig+28], leaves r0 = (orig+32)-4! */
#define Q15_2F4O_GRP_B4_WB(WOFF) \
    "smlad  r4,  r2, r12, r4\n\t" \
    "ldr    lr,  [r1, #" #WOFF "+4]\n\t" \
    "smlad  r5,  r3, r12, r5\n\t" \
    "ldr    r12, [r1, #" #WOFF "+8]\n\t" \
    "smlad  r6,  r2, lr,  r6\n\t" \
    "smlad  r7,  r3, lr,  r7\n\t" \
    "ldr    lr,  [r1, #" #WOFF "+12]\n\t" \
    "smlad  r8,  r2, r12, r8\n\t" \
    "smlad  r9,  r3, r12, r9\n\t" \
    "ldr    r12, [r1, #" #WOFF "+16]\n\t" \
    "smlad  r10, r2, lr,  r10\n\t" \
    "ldr    r2,  [r0, #16]\n\t" \
    "smlad  r11, r3, lr,  r11\n\t" \
    "ldr    r3,  [r0, #32]!\n\t"

#define Q15_2F4O_TAP_SWITCH_WB(WOFF, CUR_S, NEXT_S) \
    "smlad  r4,  r2, r12, r4\n\t" \
    "ldr    lr,  [r1, #" #WOFF "+4]\n\t" \
    "smlad  r5,  r3, r12, r5\n\t" \
    "ldr    r12, [r1, #" #WOFF "+8]\n\t" \
    "smlad  r6,  r2, lr,  r6\n\t" \
    "vmov   " #CUR_S ", r0\n\t" \
    "smlad  r7,  r3, lr,  r7\n\t" \
    "ldr    lr,  [r1, #" #WOFF "+12]\n\t" \
    "smlad  r8,  r2, r12, r8\n\t" \
    "vmov   r0,  " #NEXT_S "\n\t" \
    "smlad  r9,  r3, r12, r9\n\t" \
    "ldr    r12, [r1, #" #WOFF "+16]\n\t" \
    "smlad  r10, r2, lr,  r10\n\t" \
    "ldr    r2,  [r0, #4]\n\t" \
    "smlad  r11, r3, lr,  r11\n\t" \
    "ldr    r3,  [r0, #20]\n\t"

#define Q15_2F4O_FINAL_WB(WOFF, CUR_S) \
    "smlad  r4,  r2, r12, r4\n\t" \
    "ldr    lr,  [r1, #" #WOFF "+4]\n\t" \
    "smlad  r5,  r3, r12, r5\n\t" \
    "ldr    r12, [r1, #" #WOFF "+8]\n\t" \
    "smlad  r6,  r2, lr,  r6\n\t" \
    "vmov   " #CUR_S ", r0\n\t" \
    "smlad  r7,  r3, lr,  r7\n\t" \
    "ldr    lr,  [r1, #" #WOFF "+12]\n\t" \
    "smlad  r8,  r2, r12, r8\n\t" \
    "vmov   r0,  s7\n\t" \
    "smlad  r9,  r3, r12, r9\n\t" \
    "smlad  r10, r2, lr,  r10\n\t" \
    "smlad  r11, r3, lr,  r11\n\t"

#define Q15_2F4O_TAP_NEXT_WB(W0, W1, W2, W3, CUR_S, NEXT_S) \
    Q15_2F4O_GRP(W0, 8) \
    Q15_2F4O_GRP(W1, 12) \
    Q15_2F4O_GRP_B4_WB(W2) \
    Q15_2F4O_TAP_SWITCH_WB(W3, CUR_S, NEXT_S)

#define Q15_2F4O_TAP_LAST_WB(W0, W1, W2, W3, CUR_S) \
    Q15_2F4O_GRP(W0, 8) \
    Q15_2F4O_GRP(W1, 12) \
    Q15_2F4O_GRP_B4_WB(W2) \
    Q15_2F4O_FINAL_WB(W3, CUR_S)

#define Q15_2F4O_TAP_SWITCH(WOFF, NEXT_SREG) \
    "smlad  r4,  r2, r12, r4\n\t" \
    "ldr    lr,  [r1, #" #WOFF "+4]\n\t" \
    "smlad  r5,  r3, r12, r5\n\t" \
    "ldr    r12, [r1, #" #WOFF "+8]\n\t" \
    "smlad  r6,  r2, lr,  r6\n\t" \
    "vmov   r0,  " #NEXT_SREG "\n\t" \
    "smlad  r7,  r3, lr,  r7\n\t" \
    "ldr    lr,  [r1, #" #WOFF "+12]\n\t" \
    "smlad  r8,  r2, r12, r8\n\t" \
    "smlad  r9,  r3, r12, r9\n\t" \
    "ldr    r12, [r1, #" #WOFF "+16]\n\t" \
    "smlad  r10, r2, lr,  r10\n\t" \
    "ldr    r2,  [r0, #0]\n\t" \
    "smlad  r11, r3, lr,  r11\n\t" \
    "ldr    r3,  [r0, #16]\n\t"

#define Q15_2F4O_TAP_NEXT(W0, W1, W2, W3, NEXT_SREG) \
    Q15_2F4O_GRP(W0, 4) \
    Q15_2F4O_GRP(W1, 8) \
    Q15_2F4O_GRP(W2, 12) \
    Q15_2F4O_TAP_SWITCH(W3, NEXT_SREG)

/* Pre-SMLAD conv accumulator initialization with EVEN/ODD paired DTCM loads (zero bank conflicts). */
#define Q15_CONV_PREINIT() \
    "vmov   r12, s8\n\t" \
    "vmov   r0,  s7\n\t" \
    "ldr    r1,  [r12], #4\n\t" \
    "vmov   s8,  r12\n\t" \
    "ldr    r4,  [r0, #0]\n\t" \
    "ldr    r2,  [r0, #4]\n\t" \
    "ldr    r6,  [r0, #8]\n\t" \
    "ldr    r3,  [r0, #12]\n\t" \
    "smlawt r5,  r2, r1, r4\n\t" \
    "ldr    r8,  [r0, #16]\n\t" \
    "smlawb r4,  r2, r1, r4\n\t" \
    "ldr    lr,  [r0, #20]\n\t" \
    "smlawt r7,  r3, r1, r6\n\t" \
    "ldr    r10, [r0, #24]\n\t" \
    "smlawb r6,  r3, r1, r6\n\t" \
    "ldr    r12, [r0, #28]\n\t" \
    "smlawt r9,  lr, r1, r8\n\t" \
    "smlawb r8,  lr, r1, r8\n\t" \
    "smlawt r11, r12, r1, r10\n\t" \
    "smlawb r10, r12, r1, r10\n\t"

/* SLOTHY/jnk0le M7-scheduled conv epilogue: expects r0 = s7 on entry; uses STRD x4 for
 * unpaired hnew_i stores and folds s11 pair-loop decrement (sets Z) under the final 4 SMLAWB/T. */
#define Q15_CONV_EPILOGUE_BODY() \
    /* Phase 1a: o0 (r4,r5) & o1 (r6,r7) branchless cm_pos/cm_xor select + SMMULR */ \
    "ldr    r1,  [r0, #32]\n\t" \
    "ldr    r2,  [r0, #36]\n\t" \
    "ldr    r3,  [r0, #40]\n\t" \
    "ldr    lr,  [r0, #44]\n\t" \
    "and    r12, r2, r4, asr #31\n\t" \
    "eor    r12, r1, r12\n\t" \
    "and    r0,  r2, r5, asr #31\n\t" \
    "smmulr r4,  r4, r12\n\t" \
    "eor    r0,  r1, r0\n\t" \
    "and    r12, lr, r6, asr #31\n\t" \
    "smmulr r5,  r5, r0\n\t" \
    "eor    r12, r3, r12\n\t" \
    "and    r0,  lr, r7, asr #31\n\t" \
    "smmulr r6,  r6, r12\n\t" \
    "eor    r0,  r3, r0\n\t" \
    "vmov   r12, s7\n\t" \
    "smmulr r7,  r7, r0\n\t" \
    /* Phase 1b: o2 (r8,r9) & o3 (r10,r11) — dual-issue ssat(r4..r7) with EVEN/ODD loads */ \
    "ldr    r1,  [r12, #48]\n\t" \
    "ssat   r4,  #15, r4\n\t" \
    "ldr    r2,  [r12, #52]\n\t" \
    "ssat   r6,  #15, r6\n\t" \
    "ldr    r3,  [r12, #56]\n\t" \
    "ssat   r5,  #15, r5\n\t" \
    "ldr    lr,  [r12, #60]\n\t" \
    "ssat   r7,  #15, r7\n\t" \
    "and    r12, r2, r8,  asr #31\n\t" \
    "pkhbt  r4,  r4, r6,  lsl #16\n\t" \
    "eor    r12, r1, r12\n\t" \
    "and    r0,  r2, r9,  asr #31\n\t" \
    "smmulr r8,  r8, r12\n\t" \
    "eor    r0,  r1, r0\n\t" \
    "and    r12, lr, r10, asr #31\n\t" \
    "smmulr r9,  r9, r0\n\t" \
    "eor    r12, r3, r12\n\t" \
    "and    r0,  lr, r11, asr #31\n\t" \
    "smmulr r10, r10, r12\n\t" \
    "eor    r0,  r3, r0\n\t" \
    "pkhbt  r5,  r5, r7,  lsl #16\n\t" \
    "vmov   r12, s10\n\t" \
    "smmulr r11, r11, r0\n\t" \
    "ssat   r8,  #15, r8\n\t" \
    /* Phase 2+3: Overlapped act_q pack/store + Frame-0/1 hnew_i SMLAWB/T + STRD x4 + s11 dec */ \
    "vmov   r0,  s9\n\t" \
    "str    r4,  [r12, #0]\n\t" \
    "ssat   r10, #15, r10\n\t" \
    "str    r5,  [r12, #16]\n\t" \
    "pkhbt  r8,  r8, r10, lsl #16\n\t" \
    "vmov   r1,  s13\n\t" \
    "ldr    r2,  [r0, #0]\n\t" \
    "ldr    r3,  [r0, #4]\n\t" \
    "ldr    r6,  [r0, #8]\n\t" \
    "ldr    r7,  [r0, #12]\n\t" \
    "ssat   r9,  #15, r9\n\t" \
    "str    r8,  [r12, #4]\n\t" \
    "smlawb r2,  r1, r4, r2\n\t" \
    "ssat   r11, #15, r11\n\t" \
    "smlawt r3,  r1, r4, r3\n\t" \
    "ldr    r4,  [r0, #32]\n\t" \
    "smlawb r6,  r1, r8, r6\n\t" \
    "ldr    r10, [r0, #36]\n\t" \
    "smlawt r7,  r1, r8, r7\n\t" \
    "pkhbt  r9,  r9, r11, lsl #16\n\t" \
    "str    r9,  [r12, #20]\n\t" \
    "add    r12, r12, #32\n\t" \
    "ldr    r8,  [r0, #40]\n\t" \
    "ldr    r11, [r0, #44]\n\t" \
    "strd   r2,  r3,  [r0, #0]\n\t" \
    "strd   r6,  r7,  [r0, #8]\n\t" \
    "smlawb r4,  r1, r5, r4\n\t" \
    "vmov   r2,  s11\n\t" \
    "smlawt r10, r1, r5, r10\n\t" \
    "vmov   s10, r12\n\t" \
    "smlawb r8,  r1, r9, r8\n\t" \
    "subs   r2,  r2, #1\n\t" \
    "smlawt r11, r1, r9, r11\n\t" \
    "vmov   s11, r2\n\t" \
    "strd   r4,  r10, [r0, #32]\n\t" \
    "strd   r8,  r11, [r0, #40]\n\t" \
    "add    r0,  r0, #64\n\t" \
    "vmov   s9,  r0\n\t"

/* Full-layer K=6 conv (loops og=0..1 inside ASM to halve call overhead). */
__attribute__((section(".itcm"), naked, noinline))
static void q15_conv_og_k6_m7(const q15_conv_ctx_t *ctx __attribute__((unused))) {
    __asm__ volatile(
        ".p2align 3\n\t"
        "push   {r0, r4-r11, lr}\n\t"
        "movs   r1, #2\n\t"        "vmov s14, r1\n\t"   /* og_rem = 2 */
        "ldr    r1, [r0, #4]\n\t"  "vmov s6,  r1\n\t"   /* wp */
        "ldr    r2, [r0, #8]\n\t"  "vmov s7,  r2\n\t"   /* ep */
        "ldr    r3, [r2, #64]\n\t" "vmov s13, r3\n\t"   /* hmul_w (shared across og0/og1) */
        "ldr    r1, [r0, #16]\n\t" "vmov s9,  r1\n\t"   /* hnew_i */
        "ldr    r1, [r0, #20]\n\t" "vmov s10, r1\n\t"   /* act_q */
        "0:\n\t"
        "ldr    r0, [sp, #0]\n\t"
        "ldr    r1, [r0, #0]\n\t"
        "ldmia  r1, {r2-r7}\n\t"
        "sub    r2, r2, #4\n\t" "sub r3, r3, #4\n\t" "sub r4, r4, #4\n\t"
        "sub    r5, r5, #4\n\t" "sub r6, r6, #4\n\t" "sub r7, r7, #4\n\t"
        "vmov   d0, r2, r3\n\t" "vmov d1, r4, r5\n\t" "vmov d2, r6, r7\n\t"
        "ldr    r1, [r0, #12]\n\t" "vmov s8,  r1\n\t"   /* x_q15 */
        "ldr    r1, [r0, #24]\n\t" "vmov s11, r1\n\t"   /* n_pairs */
        "1:\n\t"
        Q15_CONV_PREINIT()
        "vmov   r1, s6\n\t"
        "vmov   r0, s0\n\t"
        "ldr    r12, [r1, #0]\n\t"
        "ldr    r2,  [r0, #4]\n\t"
        "ldr    r3,  [r0, #20]\n\t"
        Q15_2F4O_TAP_NEXT_WB(  0,  16,  32,  48, s0, s1)
        Q15_2F4O_TAP_NEXT_WB( 64,  80,  96, 112, s1, s2)
        Q15_2F4O_TAP_NEXT_WB(128, 144, 160, 176, s2, s3)
        Q15_2F4O_TAP_NEXT_WB(192, 208, 224, 240, s3, s4)
        Q15_2F4O_TAP_NEXT_WB(256, 272, 288, 304, s4, s5)
        Q15_2F4O_TAP_LAST_WB(320, 336, 352, 368, s5)
        Q15_CONV_EPILOGUE_BODY()
        "bne.w  1b\n\t"
        "vmov   r2, s14\n\t"
        "subs   r2, r2, #1\n\t"
        "beq    2f\n\t"
        "vmov   s14, r2\n\t"
        "ldr    r0, [sp, #0]\n\t"
        "ldr    r1, [r0, #4]\n\t"  "add r1, r1, #384\n\t" "vmov s6,  r1\n\t"
        "ldr    r1, [r0, #8]\n\t"  "add r1, r1, #72\n\t"  "vmov s7,  r1\n\t"
        "ldr    r1, [r0, #16]\n\t" "add r1, r1, #16\n\t"  "vmov s9,  r1\n\t"
        "ldr    r1, [r0, #20]\n\t" "add r1, r1, #8\n\t"   "vmov s10, r1\n\t"
        "b.w    0b\n\t"
        "2:\n\t"
        "add    sp, sp, #4\n\t"
        "pop    {r4-r11, pc}\n\t"
    );
}

/* Full-layer 3-tap-unrolled (5x3 = 15 taps) K=15 conv (loops og=0..1 inside ASM). */
__attribute__((section(".itcm"), naked, noinline))
static void q15_conv_og_kn_m7(const q15_conv_ctx_t *ctx __attribute__((unused))) {
    __asm__ volatile(
        ".p2align 3\n\t"
        "push   {r0, r4-r11, lr}\n\t"
        "movs   r1, #2\n\t"        "vmov s14, r1\n\t"   /* og_rem = 2 */
        "ldr    r1, [r0, #0]\n\t"  "vmov s0,  r1\n\t"   /* taps_base */
        "ldr    r1, [r0, #4]\n\t"  "vmov s6,  r1\n\t"   /* wp */
        "ldr    r2, [r0, #8]\n\t"  "vmov s7,  r2\n\t"   /* ep */
        "ldr    r3, [r2, #64]\n\t" "vmov s13, r3\n\t"   /* hmul_w */
        "ldr    r1, [r0, #16]\n\t" "vmov s9,  r1\n\t"   /* hnew_i */
        "ldr    r1, [r0, #20]\n\t" "vmov s10, r1\n\t"   /* act_q */
        "0:\n\t"
        "ldr    r0, [sp, #0]\n\t"
        "ldr    r1, [r0, #12]\n\t" "vmov s8,  r1\n\t"   /* x_q15 */
        "ldr    r1, [r0, #24]\n\t" "vmov s11, r1\n\t"   /* n_pairs */
        "movs   r2, #0\n\t"        "vmov s3,  r2\n\t"   /* f_byte_off */
        "1:\n\t"
        Q15_CONV_PREINIT()
        "vmov   r2,  s0\n\t"
        "movs   r1,  #5\n\t"
        "vmov   s5,  r1\n\t"
        "vmov   r3,  s3\n\t"
        "ldr    r0,  [r2, #0]\n\t"
        "ldr    lr,  [r2, #4]\n\t"
        "ldr    r12, [r2, #8]\n\t"
        "add    r2,  r2, #12\n\t"
        "vmov   s1,  r2\n\t"
        "add    r0,  r0, r3\n\t"
        "add    lr,  lr, r3\n\t"
        "add    r12, r12, r3\n\t"
        "vmov   s2,  lr\n\t"
        "vmov   s4,  r12\n\t"
        "vmov   r1,  s6\n\t"
        "ldr    r12, [r1, #0]\n\t"
        "ldr    r2,  [r0, #0]\n\t"
        "ldr    r3,  [r0, #16]\n\t"
        "3:\n\t"
        Q15_2F4O_TAP_NEXT(  0,  16,  32,  48, s2)
        Q15_2F4O_TAP_NEXT( 64,  80,  96, 112, s4)
        Q15_2F4O_GRP(128, 4)
        Q15_2F4O_GRP(144, 8)
        Q15_2F4O_GRP(160, 12)
        "smlad  r4,  r2, r12, r4\n\t"
        "ldr    lr,  [r1, #180]\n\t"
        "smlad  r5,  r3, r12, r5\n\t"
        "ldr    r12, [r1, #184]\n\t"
        "smlad  r6,  r2, lr,  r6\n\t"
        "vmov   r0,  s5\n\t"
        "smlad  r7,  r3, lr,  r7\n\t"
        "ldr    lr,  [r1, #188]\n\t"
        "smlad  r8,  r2, r12, r8\n\t"
        "subs   r0,  r0, #1\n\t"
        "smlad  r9,  r3, r12, r9\n\t"
        "vmov   s5,  r0\n\t"
        "smlad  r10, r2, lr,  r10\n\t"
        "add.w  r1,  r1, #192\n\t"
        "smlad  r11, r3, lr,  r11\n\t"
        "beq    4f\n\t"
        "vmov   r2,  s1\n\t"
        "vmov   r3,  s3\n\t"
        "ldr    r0,  [r2, #0]\n\t"
        "ldr    lr,  [r2, #4]\n\t"
        "ldr    r12, [r2, #8]\n\t"
        "add    r2,  r2, #12\n\t"
        "vmov   s1,  r2\n\t"
        "add    r0,  r0, r3\n\t"
        "add    lr,  lr, r3\n\t"
        "add    r12, r12, r3\n\t"
        "vmov   s2,  lr\n\t"
        "vmov   s4,  r12\n\t"
        "ldr    r12, [r1, #0]\n\t"
        "ldr    r2,  [r0, #0]\n\t"
        "ldr    r3,  [r0, #16]\n\t"
        "b      3b\n\t"
        "4:\n\t"
        "vmov   r0, s7\n\t"
        Q15_CONV_EPILOGUE_BODY()
        "beq    5f\n\t"
        "vmov   r3, s3\n\t"
        "add    r3, r3, #32\n\t"
        "vmov   s3, r3\n\t"
        "b.w    1b\n\t"
        "5:\n\t"
        "vmov   r2, s14\n\t"
        "subs   r2, r2, #1\n\t"
        "beq    2f\n\t"
        "vmov   s14, r2\n\t"
        "ldr    r0, [sp, #0]\n\t"
        "ldr    r1, [r0, #4]\n\t"  "add.w r1, r1, #960\n\t" "vmov s6,  r1\n\t"
        "ldr    r1, [r0, #8]\n\t"  "add   r1, r1, #72\n\t"  "vmov s7,  r1\n\t"
        "ldr    r1, [r0, #16]\n\t" "add   r1, r1, #16\n\t"  "vmov s9,  r1\n\t"
        "ldr    r1, [r0, #20]\n\t" "add   r1, r1, #8\n\t"   "vmov s10, r1\n\t"
        "b.w    0b\n\t"
        "2:\n\t"
        "add    sp, sp, #4\n\t"
        "pop    {r4-r11, pc}\n\t"
    );
}

/* Full-layer SMUAD-seeded 1x1 + Two-Phase MAC Reorder (SMMLAR x8 then SMLAWB/T x8),
 * EVEN/ODD paired DTCM loads, STR paired with SSAT/PKHBT (never MAC), og=0..1 inside ASM. */
__attribute__((section(".itcm"), naked, noinline))
static void q15_1x1_og_m7(const q15_1x1_ctx_t *ctx __attribute__((unused))) {
    __asm__ volatile(
        ".p2align 3\n\t"
        "push   {r0, r4-r11, lr}\n\t"
        "movs   r1, #2\n\t"        "vmov s7, r1\n\t"    /* og_rem = 2 */
        "ldr    r1, [r0, #4]\n\t"  "vmov s1, r1\n\t"    /* wp */
        "ldr    r2, [r0, #8]\n\t"  "vmov s2, r2\n\t"    /* ep */
        "ldr    r3, [r2, #32]\n\t" "vmov s6, r3\n\t"    /* rmul_w (shared across og0/og1) */
        "ldr    r1, [r0, #12]\n\t" "vmov s3, r1\n\t"    /* cur_f */
        "ldr    r1, [r0, #16]\n\t" "vmov s4, r1\n\t"    /* dst_u32 */
        "0:\n\t"
        "ldr    r0, [sp, #0]\n\t"
        "ldr    r1, [r0, #0]\n\t"  "vmov s0, r1\n\t"    /* act_q */
        "ldr    r1, [r0, #20]\n\t" "vmov s5, r1\n\t"    /* n_pairs */
        "1:\n\t"
        "vmov   r1,  s1\n\t"
        "vmov   r0,  s0\n\t"
        "ldr    r12, [r1, #0]\n\t"
        "ldr    r2,  [r0, #0]\n\t"
        "ldr    r3,  [r0, #16]\n\t"
        Q15_2F4O_GRP_SMUAD(0, 4)
        Q15_2F4O_GRP(16, 8)
        Q15_2F4O_GRP(32, 12)
        "smlad  r4,  r2, r12, r4\n\t"
        "ldr    lr,  [r1, #52]\n\t"
        "smlad  r5,  r3, r12, r5\n\t"
        "ldr    r12, [r1, #56]\n\t"
        "smlad  r6,  r2, lr,  r6\n\t"
        "add    r0,  r0, #32\n\t"
        "smlad  r7,  r3, lr,  r7\n\t"
        "ldr    lr,  [r1, #60]\n\t"
        "smlad  r8,  r2, r12, r8\n\t"
        "vmov   s0,  r0\n\t"
        "smlad  r9,  r3, r12, r9\n\t"
        "vmov   r0,  s2\n\t"
        "smlad  r10, r2, lr,  r10\n\t"
        "smlad  r11, r3, lr,  r11\n\t"
        /* Phase A: SMMLAR acc, acc, lm, b+32 (ZERO vmov reloads, EVEN/ODD paired LDRs!) */
        "ldr    r1,  [r0, #0]\n\t"    /* lm0 (E) */
        "ldr    r2,  [r0, #4]\n\t"    /* b0  (O) */
        "ldr    r3,  [r0, #8]\n\t"    /* lm1 (E) */
        "ldr    lr,  [r0, #12]\n\t"   /* b1  (O) */
        "smmlar r4,  r4,  r1,  r2\n\t"
        "ldr    r12, [r0, #16]\n\t"   /* lm2 (E) */
        "smmlar r5,  r5,  r1,  r2\n\t"
        "ldr    r1,  [r0, #20]\n\t"   /* b2  (O) */
        "smmlar r6,  r6,  r3,  lr\n\t"
        "ldr    r2,  [r0, #24]\n\t"   /* lm3 (E) */
        "smmlar r7,  r7,  r3,  lr\n\t"
        "ldr    r3,  [r0, #28]\n\t"   /* b3  (O) */
        "smmlar r8,  r8,  r12, r1\n\t"
        "vmov   r0,  s3\n\t"          /* cur_f (fetched 3 insns early!) */
        "smmlar r9,  r9,  r12, r1\n\t"
        "vmov   r1,  s6\n\t"          /* rmul_w */
        "smmlar r10, r10, r2,  r3\n\t"
        "ldr    r12, [r0, #16]\n\t"   /* cur_f1[o0,o1] (E) */
        "smmlar r11, r11, r2,  r3\n\t"
        "ldr    lr,  [r0, #20]\n\t"   /* cur_f1[o2,o3] (O) */
        /* Phase B: SMLAWB/T + overlapped s3/s4/s5 updates + SSAT/PKHBT + STR behind SSAT/PKHBT! */
        "ldr    r2,  [r0, #0]\n\t"    /* cur_f0[o0,o1] (E) */
        "ldr    r3,  [r0, #4]\n\t"    /* cur_f0[o2,o3] (O) */
        "add    r0,  r0, #32\n\t"
        "smlawb r4,  r1,  r2,  r4\n\t"
        "vmov   s3,  r0\n\t"
        "smlawt r6,  r1,  r2,  r6\n\t"
        "vmov   r0,  s4\n\t"          /* dst_u32 (fetched way early!) */
        "smlawb r8,  r1,  r3,  r8\n\t"
        "ssat   r4,  #15, r4,  asr #6\n\t"
        "smlawt r10, r1,  r3,  r10\n\t"
        "ssat   r6,  #15, r6,  asr #6\n\t"
        "smlawb r5,  r1,  r12, r5\n\t"
        "ssat   r8,  #15, r8,  asr #6\n\t"
        "smlawt r7,  r1,  r12, r7\n\t"
        "pkhbt  r4,  r4,  r6,  lsl #16\n\t"
        "smlawb r9,  r1,  lr,  r9\n\t"
        "ssat   r10, #15, r10, asr #6\n\t"
        "smlawt r11, r1,  lr,  r11\n\t"
        "ssat   r5,  #15, r5,  asr #6\n\t"
        "pkhbt  r8,  r8,  r10, lsl #16\n\t"
        "str    r4,  [r0, #0]\n\t"
        "ssat   r7,  #15, r7,  asr #6\n\t"
        "vmov   r2,  s5\n\t"
        "ssat   r9,  #15, r9,  asr #6\n\t"
        "str    r8,  [r0, #4]\n\t"
        "pkhbt  r5,  r5,  r7,  lsl #16\n\t"
        "subs   r2,  r2,  #1\n\t"
        "ssat   r11, #15, r11, asr #6\n\t"
        "str    r5,  [r0, #16]\n\t"
        "pkhbt  r9,  r9,  r11, lsl #16\n\t"
        "vmov   s5,  r2\n\t"
        "str    r9,  [r0, #20]\n\t"
        "add    r0,  r0,  #32\n\t"
        "vmov   s4,  r0\n\t"
        "bne.w  1b\n\t"
        "vmov   r2,  s7\n\t"
        "subs   r2,  r2, #1\n\t"
        "beq    2f\n\t"
        "vmov   s7,  r2\n\t"
        "ldr    r0,  [sp, #0]\n\t"
        "ldr    r1,  [r0, #4]\n\t"  "add r1, r1, #64\n\t" "vmov s1, r1\n\t"
        "ldr    r1,  [r0, #8]\n\t"  "add r1, r1, #40\n\t" "vmov s2, r1\n\t"
        "ldr    r1,  [r0, #12]\n\t" "add r1, r1, #8\n\t"  "vmov s3, r1\n\t"
        "ldr    r1,  [r0, #16]\n\t" "add r1, r1, #8\n\t"  "vmov s4, r1\n\t"
        "b.w    0b\n\t"
        "2:\n\t"
        "add    sp,  sp, #4\n\t"
        "pop    {r4-r11, pc}\n\t"
    );
}

/* 4-frame Q14 16-tap x 8-ch SMLAD head convolution (256 SMLADs -> ~300 cyc). */
__attribute__((section(".itcm"), naked, noinline))
static void q15_head_4f_m7(const int16_t *hp __attribute__((unused)),
                           const uint32_t *hw __attribute__((unused)),
                           int32_t out_i[4] __attribute__((unused))) {
    __asm__ volatile(
        ".p2align 3\n\t"
        "push   {r2, r4-r11, lr}\n\t"
        "movs   r4, #0\n\t"
        "movs   r5, #0\n\t"
        "movs   r6, #0\n\t"
        "movs   r7, #0\n\t"
        "movs   r12, #16\n\t"
        "1:\n\t"
        "ldmia  r1!, {r8, r9, r10, r11}\n\t"
        "ldr    r2, [r0, #0]\n\t"  "ldr r3, [r0, #16]\n\t"
        "smlad  r4, r2, r8, r4\n\t" "ldr lr, [r0, #32]\n\t"
        "smlad  r5, r3, r8, r5\n\t" "ldr r2, [r0, #48]\n\t"
        "smlad  r6, lr, r8, r6\n\t" "ldr r3, [r0, #4]\n\t"
        "smlad  r7, r2, r8, r7\n\t" "ldr lr, [r0, #20]\n\t"
        "smlad  r4, r3, r9, r4\n\t" "ldr r2, [r0, #36]\n\t"
        "smlad  r5, lr, r9, r5\n\t" "ldr r3, [r0, #52]\n\t"
        "smlad  r6, r2, r9, r6\n\t" "ldr lr, [r0, #8]\n\t"
        "smlad  r7, r3, r9, r7\n\t" "ldr r2, [r0, #24]\n\t"
        "smlad  r4, lr, r10, r4\n\t" "ldr r3, [r0, #40]\n\t"
        "smlad  r5, r2, r10, r5\n\t" "ldr lr, [r0, #56]\n\t"
        "smlad  r6, r3, r10, r6\n\t" "ldr r2, [r0, #12]\n\t"
        "smlad  r7, lr, r10, r7\n\t" "ldr r3, [r0, #28]\n\t"
        "smlad  r4, r2, r11, r4\n\t" "ldr lr, [r0, #44]\n\t"
        "smlad  r5, r3, r11, r5\n\t" "ldr r2, [r0, #60]\n\t"
        "smlad  r6, lr, r11, r6\n\t" "add r0, r0, #16\n\t"
        "smlad  r7, r2, r11, r7\n\t" "subs r12, r12, #1\n\t"
        "bne    1b\n\t"
        "ldr    r2, [sp, #0]\n\t"
        "stmia  r2!, {r4-r7}\n\t"
        "add    sp, sp, #4\n\t"
        "pop    {r4-r11, pc}\n\t"
    );
}

#else

static void q15_conv_og_kn_m7(const q15_conv_ctx_t *ctx) {
    for (int og = 0; og < 2; og++) {
        const int32_t *ep = ctx->ep + og * 18;
        const int32_t hmul_w = ep[16];
        const uint32_t *wp0 = ctx->wp + og * ctx->K * 16;
        for (int pr = 0; pr < ctx->n_pairs; pr++) {
            uint32_t xp15 = ctx->x_q15[pr];
            int16_t xv[2] = { (int16_t)(xp15 & 0xFFFFu), (int16_t)(xp15 >> 16) };
            int32_t a[8];
            for (int o = 0; o < 4; o++) {
                a[o * 2 + 0] = q15_smlawb(ep[o * 2 + 1], xv[0], ep[o * 2]);
                a[o * 2 + 1] = q15_smlawb(ep[o * 2 + 1], xv[1], ep[o * 2]);
            }
            const uint32_t *wp = wp0;
            for (int k = 0; k < ctx->K; k++) {
                const int16_t *xp = ctx->taps_base[k] + pr * 16;
                for (int j = 0; j < 4; j++) {
                    uint32_t w0 = *wp++, w1 = *wp++, w2 = *wp++, w3 = *wp++;
                    int16_t wl[4] = { (int16_t)(w0 & 0xFFFFu), (int16_t)(w1 & 0xFFFFu), (int16_t)(w2 & 0xFFFFu), (int16_t)(w3 & 0xFFFFu) };
                    int16_t wh[4] = { (int16_t)(w0 >> 16),     (int16_t)(w1 >> 16),     (int16_t)(w2 >> 16),     (int16_t)(w3 >> 16) };
                    for (int f = 0; f < 2; f++) {
                        int16_t xl = xp[f * 8 + j * 2], xh = xp[f * 8 + j * 2 + 1];
                        for (int o = 0; o < 4; o++) a[o * 2 + f] += (int32_t)wl[o] * xl + (int32_t)wh[o] * xh;
                    }
                }
            }
            int16_t yq[2][4];
            for (int o = 0; o < 4; o++) {
                int32_t cmp = ep[8 + o * 2], cmx = ep[8 + o * 2 + 1];
                for (int f = 0; f < 2; f++) {
                    int32_t av = a[o * 2 + f];
                    int32_t m = cmp ^ (cmx & (av >> 31));
                    yq[f][o] = q15_ssat15(q15_smmulr(av, m));
                }
            }
            for (int f = 0; f < 2; f++) {
                int32_t *hf = ctx->hnew_i + (pr * 2 + f) * 8 + og * 4;
                uint32_t *aq = ctx->act_q + (pr * 2 + f) * 4 + og * 2;
                aq[0] = pack_i16x2(yq[f][0], yq[f][1]);
                aq[1] = pack_i16x2(yq[f][2], yq[f][3]);
                for (int o = 0; o < 4; o++) hf[o] = q15_smlawb(hmul_w, yq[f][o], hf[o]);
            }
        }
    }
}

static void q15_conv_og_k6_m7(const q15_conv_ctx_t *ctx) { q15_conv_og_kn_m7(ctx); }

static void q15_1x1_og_m7(const q15_1x1_ctx_t *ctx) {
    for (int og = 0; og < 2; og++) {
        const int32_t *ep = ctx->ep + og * 10;
        const int32_t rmul_w = ep[8];
        const uint32_t *wp0 = ctx->wp + og * 16;
        for (int pr = 0; pr < ctx->n_pairs; pr++) {
            int32_t a[8] = { 0 };
            const uint32_t *wp = wp0;
            const int16_t *xp = (const int16_t *)(ctx->act_q + pr * 8);
            for (int j = 0; j < 4; j++) {
                uint32_t w0 = *wp++, w1 = *wp++, w2 = *wp++, w3 = *wp++;
                int16_t wl[4] = { (int16_t)(w0 & 0xFFFFu), (int16_t)(w1 & 0xFFFFu), (int16_t)(w2 & 0xFFFFu), (int16_t)(w3 & 0xFFFFu) };
                int16_t wh[4] = { (int16_t)(w0 >> 16),     (int16_t)(w1 >> 16),     (int16_t)(w2 >> 16),     (int16_t)(w3 >> 16) };
                for (int f = 0; f < 2; f++) {
                    int16_t xl = xp[f * 8 + j * 2], xh = xp[f * 8 + j * 2 + 1];
                    for (int o = 0; o < 4; o++) a[o * 2 + f] += (int32_t)wl[o] * xl + (int32_t)wh[o] * xh;
                }
            }
            for (int f = 0; f < 2; f++) {
                const int16_t *cf = ctx->cur_f + (pr * 2 + f) * 8 + og * 4;
                uint32_t *dp = ctx->dst_u32 + (pr * 2 + f) * 4 + og * 2;
                int32_t n[4];
                for (int o = 0; o < 4; o++) {
                    n[o] = q15_smlawb(rmul_w, cf[o], q15_smmlar(a[o * 2 + f], ep[o * 2], ep[o * 2 + 1]));
                }
                dp[0] = q15_pkhbt_sat(n[0] >> 6, n[1] >> 6);
                dp[1] = q15_pkhbt_sat(n[2] >> 6, n[3] >> 6);
            }
        }
    }
}

static void q15_head_4f_m7(const int16_t *hp, const uint32_t *hw, int32_t out_i[4]) {
    int32_t a[4] = { 0, 0, 0, 0 };
    for (int k = 0; k < 16; k++) {
        for (int j = 0; j < 4; j++) {
            uint32_t ww = hw[k * 4 + j];
            int16_t wl = (int16_t)(ww & 0xFFFFu), wh = (int16_t)(ww >> 16);
            for (int f = 0; f < 4; f++) {
                const int16_t *x = hp + (k + f) * 8 + j * 2;
                a[f] += (int32_t)wl * x[0] + (int32_t)wh * x[1];
            }
        }
    }
    memcpy(out_i, a, sizeof(a));
}

#endif

#ifdef HILLCLIMB_TURBO_BENCH
uint32_t g_q15_prof[5];
#endif
#ifdef Q15_STAGE_PROF
static inline uint32_t q15_dwt(void) { return *(volatile uint32_t *)0xE0001004u; }
#define Q15_T0(v) uint32_t v = q15_dwt()
#define Q15_ACC(idx, v) do { g_q15_prof[idx] += (q15_dwt() - (v)); } while (0)
#else
#define Q15_T0(v) ((void)0)
#define Q15_ACC(idx, v) ((void)0)
#endif

static inline void q15_copy16(int16_t *dst, const int16_t *src) {
#if defined(__GNUC__) && defined(__ARM_ARCH_7EM__)
    uint32_t t0, t1, t2, t3;
    __asm__ volatile(
            "ldrd %0, %1, [%4, #0]\n\t"
            "ldrd %2, %3, [%4, #8]\n\t"
            "strd %0, %1, [%5, #0]\n\t"
            "strd %2, %3, [%5, #8]"
            : "=&r"(t0), "=&r"(t1), "=&r"(t2), "=&r"(t3)
            : "r"(src), "r"(dst)
            : "memory");
#else
    uint32_t *d = (uint32_t *)dst;
    const uint32_t *s = (const uint32_t *)src;
    d[0] = s[0]; d[1] = s[1]; d[2] = s[2]; d[3] = s[3];
#endif
}

Q15_HOT_SEC void nam_a2full_q15_process(nam_a2full_q15_t *inst, const float *in, float *out, int num_frames) {
    const nam_a2full_q15_weights_t *const w = inst->w;
    nam_a2full_q15_state_t *const st = inst->st;
    uint32_t x_q15_u32[(NAM_A2Q15_MAX_BLK + 2) / 2] __attribute__((aligned(8)));
    int32_t hnew_i[(NAM_A2Q15_MAX_BLK + 2) * 8] __attribute__((aligned(8)));
    uint32_t act_q_u32[(NAM_A2Q15_MAX_BLK + 2) * 4] __attribute__((aligned(8)));
    const int n_pairs = (num_frames + 1) >> 1;
    memset(hnew_i, 0, (size_t)(n_pairs * 2) * 8 * sizeof(int32_t));

    {
        Q15_T0(t_re);
        int16_t *const rb0 = inst->rb_ptr[0];
        const int cols0 = inst->cols[0];
        int col = st->wp[0];
        int16_t *const x15_s = (int16_t *)x_q15_u32;
        const int32_t rm0 = w->rechan_m[0], rm1 = w->rechan_m[1];
        const int32_t rm2 = w->rechan_m[2], rm3 = w->rechan_m[3];
        const int32_t rm4 = w->rechan_m[4], rm5 = w->rechan_m[5];
        const int32_t rm6 = w->rechan_m[6], rm7 = w->rechan_m[7];
        for (int f = 0; f < num_frames; f++) {
            int32_t xq24 = q15_f2q24(in[f]);
            x15_s[f] = q15_ssat16_sym((xq24 + 256) >> 9);
            uint32_t *dst32 = (uint32_t *)(rb0 + col * 8);
            dst32[0] = q15_pkhbt_sat(q15_smmulr(xq24, rm0), q15_smmulr(xq24, rm1));
            dst32[1] = q15_pkhbt_sat(q15_smmulr(xq24, rm2), q15_smmulr(xq24, rm3));
            dst32[2] = q15_pkhbt_sat(q15_smmulr(xq24, rm4), q15_smmulr(xq24, rm5));
            dst32[3] = q15_pkhbt_sat(q15_smmulr(xq24, rm6), q15_smmulr(xq24, rm7));
            if (col < NAM_A2Q15_MAX_BLK) q15_copy16(rb0 + (col + cols0) * 8, (const int16_t *)dst32);
            if (++col == cols0) col = 0;
        }
        if (num_frames & 1) x15_s[num_frames] = 0;
        Q15_ACC(0, t_re);
    }

    for (int l = 0; l < NAM_A2Q15_LAYERS; l++) {
        const int K = (int)k_q15_taps[l];
        const int D = (int)k_q15_dil[l];
        const int cols = inst->cols[l];
        int16_t *const rb = inst->rb_ptr[l];
        const int wp0 = st->wp[l];
        int next_wp = wp0 + num_frames;
        if (next_wp >= cols) next_wp -= cols;
        st->wp[l] = next_wp;

        const int16_t *taps_base[15];
        for (int k = 0; k < K; k++) {
            int c = wp0 - (K - 1 - k) * D;
            if (c < 0) c += cols;
            taps_base[k] = rb + c * 8;
        }

        q15_conv_ctx_t cctx;
        cctx.taps_base = taps_base;
        cctx.wp        = w->conv_w + k_q15_w_off[l];
        cctx.ep        = w->conv_ep[l][0];
        cctx.x_q15     = x_q15_u32;
        cctx.hnew_i    = hnew_i;
        cctx.act_q     = act_q_u32;
        cctx.n_pairs   = n_pairs;
        cctx.K         = K;
        Q15_T0(t_c);
        if (K == 6) q15_conv_og_k6_m7(&cctx);
        else        q15_conv_og_kn_m7(&cctx);
        Q15_ACC(1, t_c);

        if (l < NAM_A2Q15_LAYERS - 1) {
            int16_t *const rb_nxt = inst->rb_ptr[l + 1];
            const int cols_nxt    = inst->cols[l + 1];
            const int col_nxt     = st->wp[l + 1];
            q15_1x1_ctx_t lctx;
            lctx.act_q   = act_q_u32;
            lctx.wp      = w->lw_w + l * 32;
            lctx.ep      = w->lw_ep[l][0];
            lctx.cur_f   = taps_base[K - 1];
            lctx.dst_u32 = (uint32_t *)(rb_nxt + col_nxt * 8);
            lctx.n_pairs = n_pairs;
            Q15_T0(t_1);
            q15_1x1_og_m7(&lctx);
            Q15_ACC(3, t_1);

            Q15_T0(t_m);
            const int end_c = col_nxt + num_frames;
            if (end_c > cols_nxt) {
                const int ov = end_c - cols_nxt;
                for (int i = 0; i < ov; i++) {
                    q15_copy16(rb_nxt + i * 8, rb_nxt + (cols_nxt + i) * 8);
                }
            }
            if (col_nxt < NAM_A2Q15_MAX_BLK) {
                int m_end = (end_c < NAM_A2Q15_MAX_BLK) ? end_c : NAM_A2Q15_MAX_BLK;
                for (int c = col_nxt; c < m_end; c++) {
                    q15_copy16(rb_nxt + (c + cols_nxt) * 8, rb_nxt + c * 8);
                }
            }
            Q15_ACC(4, t_m);
        }
    }

    /* Circular Q14 head buffer + 4-frame SMLAD head convolution (zero hbuf shift!). */
    Q15_T0(t_hd);
    {
        const int hcols = NAM_A2Q15_HBUF_COLS;
        int hwp = st->h_wp;
        int16_t *const hbuf = st->hbuf_q;
        uint32_t *hdst = (uint32_t *)(hbuf + hwp * 8);
        for (int f = 0; f < num_frames; f++) {
            const int32_t *hi = hnew_i + f * 8;
            hdst[0] = q15_pkhbt_sat((hi[0] + 128) >> 8, (hi[1] + 128) >> 8);
            hdst[1] = q15_pkhbt_sat((hi[2] + 128) >> 8, (hi[3] + 128) >> 8);
            hdst[2] = q15_pkhbt_sat((hi[4] + 128) >> 8, (hi[5] + 128) >> 8);
            hdst[3] = q15_pkhbt_sat((hi[6] + 128) >> 8, (hi[7] + 128) >> 8);
            hdst += 4;
        }
        const int end_h = hwp + num_frames;
        if (end_h > hcols) {
            const int ov = end_h - hcols;
            for (int i = 0; i < ov; i++) q15_copy16(hbuf + i * 8, hbuf + (hcols + i) * 8);
        }
        if (hwp < NAM_A2Q15_MAX_BLK) {
            int m_end = (end_h < NAM_A2Q15_MAX_BLK) ? end_h : NAM_A2Q15_MAX_BLK;
            for (int c = hwp; c < m_end; c++) q15_copy16(hbuf + (c + hcols) * 8, hbuf + c * 8);
        }
        int next_hwp = end_h;
        if (next_hwp >= hcols) next_hwp -= hcols;
        st->h_wp = next_hwp;

        int start = hwp - 15;
        if (start < 0) start += hcols;
        const float hsc = w->head_out_scale;
        const float hbi = w->head_out_bias;
        const uint32_t *const hw = w->head_w_q15;
        int f = 0;
        for (; f + 4 <= num_frames; f += 4) {
            int s = start + f;
            if (s >= hcols) s -= hcols;
            int32_t a4[4] __attribute__((aligned(8)));
            /* Need 19 contiguous cols (15 + 4); mirror guarantees [0..hcols+MAX_BLK) when s+19 <= hcols+MAX_BLK. */
            if (s + 19 <= hcols + NAM_A2Q15_MAX_BLK) {
                q15_head_4f_m7(hbuf + s * 8, hw, a4);
                out[f + 0] = (float)a4[0] * hsc + hbi;
                out[f + 1] = (float)a4[1] * hsc + hbi;
                out[f + 2] = (float)a4[2] * hsc + hbi;
                out[f + 3] = (float)a4[3] * hsc + hbi;
            } else {
                for (int t = 0; t < 4; t++) {
                    int stt = s + t;
                    if (stt >= hcols) stt -= hcols;
                    int32_t acc = 0;
                    for (int k = 0; k < 16; k++) {
                        int idx = stt + k;
                        if (idx >= hcols) idx -= hcols;
                        const int16_t *x = hbuf + idx * 8;
                        for (int j = 0; j < 4; j++) {
                            uint32_t ww = hw[k * 4 + j];
                            acc += (int32_t)(int16_t)(ww & 0xFFFFu) * x[j * 2]
                                 + (int32_t)(int16_t)(ww >> 16)     * x[j * 2 + 1];
                        }
                    }
                    out[f + t] = (float)acc * hsc + hbi;
                }
            }
        }
        for (; f < num_frames; f++) {
            int stt = start + f;
            if (stt >= hcols) stt -= hcols;
            int32_t acc = 0;
            for (int k = 0; k < 16; k++) {
                int idx = stt + k;
                if (idx >= hcols) idx -= hcols;
                const int16_t *x = hbuf + idx * 8;
                for (int j = 0; j < 4; j++) {
                    uint32_t ww = hw[k * 4 + j];
                    acc += (int32_t)(int16_t)(ww & 0xFFFFu) * x[j * 2]
                         + (int32_t)(int16_t)(ww >> 16)     * x[j * 2 + 1];
                }
            }
            out[f] = (float)acc * hsc + hbi;
        }
    }
    Q15_ACC(2, t_hd);
}

void nam_a2full_q15_prewarm(nam_a2full_q15_t *inst) {
    float zero[NAM_A2Q15_MAX_BLK];
    float out[NAM_A2Q15_MAX_BLK];
    memset(zero, 0, sizeof(zero));
    int done = 0;
    while (done < NAM_A2Q15_PREWARM_SAMPLES) {
        int n = NAM_A2Q15_PREWARM_SAMPLES - done;
        if (n > NAM_A2Q15_MAX_BLK) n = NAM_A2Q15_MAX_BLK;
        nam_a2full_q15_process(inst, zero, out, n);
        done += n;
    }
}
