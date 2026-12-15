/* Host unit tests for Dual-ADC HDR input stitching (fw/hdr_adc.h).
 * Built & run via: sh fw/tests/run_host_tests.sh */
#include <math.h>
#include <stdio.h>
#include <stdlib.h>

#include "../hdr_adc.h"

static int g_failed;
#define CHECK(cond) do { if (!(cond)) { printf("  FAIL %s:%d  %s\n", __FILE__, __LINE__, #cond); g_failed = 1; } } while (0)

static float clip1(float x) {
    if (x > 1.0f) return 1.0f;
    if (x < -1.0f) return -1.0f;
    return x;
}

static void test_quiet_uses_low_noise_adc1l(void) {
    printf("quiet signal uses normalized ADC1L (low noise floor, unity scale)\n");
    hdr_adc_t s;
    hdr_adc_reset(&s);
    const float g = HDR_ADC_GAIN, ig = HDR_ADC_INV_GAIN;
    float prev_sig = 0.0f;
    for (int i = 0; i < 480; i++) {
        float next_sig = 0.01f * sinf(2.0f * 3.14159265f * 440.0f * (float)i / 48000.0f);
        /* Hardware delivers L[t] = G * x[t-1] and R[t] = x[t] */
        float l = prev_sig * g;
        float r = next_sig + 0.0005f; /* inject large ADC1R noise to prove L is chosen */
        float y = hdr_adc_step_cfg(&s, l, r, g, ig, 1.0f);
        if (i >= 1) CHECK(fabsf(y - prev_sig) < 1e-6f);
        prev_sig = next_sig;
    }
}

static void test_hard_strum_switches_immediately_zero_clipping(void) {
    printf("sudden hard humbucker transient switches to aligned ADC1R on sample 0 (zero clip)\n");
    hdr_adc_t s;
    hdr_adc_reset(&s);
    const float g = HDR_ADC_GAIN, ig = HDR_ADC_INV_GAIN;
    for (int i = 0; i < 100; i++) {
        float y = hdr_adc_step_cfg(&s, 0.0f, 0.0f, g, ig, 1.0f);
        CHECK(y == 0.0f);
    }
    float prev_sig = 0.0f;
    for (int i = 0; i < 480; i++) {
        float next_sig = 0.25f * sinf(2.0f * 3.14159265f * 220.0f * (float)i / 48000.0f + 0.4f);
        float l = clip1(prev_sig * g); /* hard-clipped ADC1L! */
        float r = next_sig;            /* clean ADC1R (1 sample ahead of L) */
        float y = hdr_adc_step_cfg(&s, l, r, g, ig, 1.0f);
        CHECK(fabsf(y - prev_sig) < 1e-6f);
        prev_sig = next_sig;
    }
}

static void test_crossfade_continuity_and_1_sample_alignment(void) {
    printf("slow sweep across crossfade zone aligns 1-sample lag with <1e-5 error\n");
    const float g = HDR_ADC_GAIN, ig = HDR_ADC_INV_GAIN;
    const float pols[2] = { 1.0f, -1.0f };
    for (int p = 0; p < 2; p++) {
        float pol = pols[p];
        hdr_adc_t s;
        hdr_adc_reset(&s);
        float max_err = 0.0f;
        float prev_sig = 0.0f;
        for (int i = 0; i < 16000; i++) {
            float env_amp = (i < 8000)
                ? (0.005f + 0.295f * ((float)i / 8000.0f))
                : (0.30f * expf(-4.5f * ((float)(i - 8000) / 8000.0f)));
            /* 2 kHz tone so a 1-sample mismatch would produce ~26% error! */
            float next_sig = env_amp * sinf(2.0f * 3.14159265f * 2000.0f * (float)i / 48000.0f);
            float l = clip1(pol * prev_sig * g);
            float r = next_sig;
            float y = hdr_adc_step_cfg(&s, l, r, g, ig, pol);
            float err = fabsf(y - prev_sig);
            if (err > max_err) max_err = err;
            prev_sig = next_sig;
        }
        CHECK(max_err < 1e-5f);
    }
}

static void test_dc_recovery_hold_keeps_clipped_l_out(void) {
    printf("after a clipped burst, envelope holds >= 20 ms before re-entering ADC1L\n");
    hdr_adc_t s;
    hdr_adc_reset(&s);
    const float g = HDR_ADC_GAIN, ig = HDR_ADC_INV_GAIN;
    /* One loud sample drives env to cap (1.50); feed 0 on R so r_prev settles to 0 */
    (void)hdr_adc_step_cfg(&s, 1.0f, 0.0f, g, ig, 1.0f);
    (void)hdr_adc_step_cfg(&s, 1.0f, 0.0f, g, ig, 1.0f);
    CHECK(s.env >= 0.99f);
    /* Drive env to cap with R=0.5 followed by R=0 */
    (void)hdr_adc_step_cfg(&s, 1.0f, 0.5f, g, ig, 1.0f);
    (void)hdr_adc_step_cfg(&s, 1.0f, 0.0f, g, ig, 1.0f);
    CHECK(s.env >= 1.49f);
    /* For the next 20 ms (960 samples) of silence with residual DC on L, output stays 100% R (0.0) */
    for (int i = 0; i < 960; i++) {
        float y = hdr_adc_step_cfg(&s, 0.20f, 0.0f, g, ig, 1.0f);
        CHECK(y == 0.0f);
    }
    /* After 200 ms (9600 samples) of silence, env has decayed well below HDR_ADC_LO -> back on L */
    for (int i = 0; i < 9600; i++) {
        (void)hdr_adc_step_cfg(&s, 0.0f, 0.0f, g, ig, 1.0f);
    }
    CHECK(s.env < HDR_ADC_LO);
    float y = hdr_adc_step_cfg(&s, 0.005f * g, 0.0f, g, ig, 1.0f);
    CHECK(fabsf(y - 0.005f) < 1e-6f);
}

static void test_ik129_zero_lag_blend_and_self_cal(void) {
    printf("ik129 0-lag stereo I2S blend + bounded self-calibration across board revisions\n");
    const float board_gains[2] = { 10.396f, 11.000f }; /* 0x2C (+20.34 dB) and non-0x2C (~+20.83 dB) */
    for (int b = 0; b < 2; b++) {
        float true_g = board_gains[b];
        hdr_adc_t s;
        hdr_adc_cal_t cal;
        hdr_adc_reset(&s);
        hdr_adc_cal_init(&cal, HDR_ADC_IK129_GAIN_NOM);

        /* 1. Feed 2 kHz linear playing blocks (0.15 < |hi| < 0.85) -> cal converges onto true_g */
        float hi_blk[24], lo_blk[24];
        for (int blk = 0; blk < 600; blk++) {
            for (int i = 0; i < 24; i++) {
                int idx = blk * 24 + i;
                float x = 0.045f * sinf(2.0f * 3.14159265f * 440.0f * (float)idx / 48000.0f);
                lo_blk[i] = x;
                hi_blk[i] = clip1(x * true_g);
            }
            hdr_adc_cal_update(&cal, hi_blk, lo_blk, 24,
                               HDR_ADC_IK129_POLARITY, HDR_ADC_IK129_GAIN_MIN, HDR_ADC_IK129_GAIN_MAX);
        }
        CHECK(fabsf(cal.gain - true_g) < 0.005f);
        CHECK(fabsf(cal.inv_gain - (1.0f / cal.gain)) < 1e-6f);

        /* 2. Sweep 2 kHz across crossfade at 0-sample lag -> < 1e-4 error (1-lag would be ~26%!) */
        hdr_adc_reset(&s);
        float max_err = 0.0f;
        for (int i = 0; i < 16000; i++) {
            float env_amp = (i < 8000)
                ? (0.005f + 0.25f * ((float)i / 8000.0f))
                : (0.255f * expf(-4.5f * ((float)(i - 8000) / 8000.0f)));
            float x = env_amp * sinf(2.0f * 3.14159265f * 2000.0f * (float)i / 48000.0f);
            float hi = clip1(x * true_g);
            float y = hdr_adc_step_aligned(&s, hi, x, cal.gain, cal.inv_gain, HDR_ADC_IK129_POLARITY);
            float err = fabsf(y - x);
            if (err > max_err) max_err = err;
        }
        CHECK(max_err < 1e-4f);

        /* 3. Uncorrelated / clipped / out-of-range blocks must NOT corrupt cal.gain */
        float locked_g = cal.gain;
        for (int blk = 0; blk < 40; blk++) {
            for (int i = 0; i < 24; i++) {
                int idx = blk * 24 + i;
                /* Quadrature signals (zero correlation) inside [0.15, 0.85] */
                hi_blk[i] = 0.50f * sinf(2.0f * 3.14159265f * 300.0f * (float)idx / 48000.0f);
                lo_blk[i] = 0.05f * cosf(2.0f * 3.14159265f * 300.0f * (float)idx / 48000.0f);
            }
            hdr_adc_cal_update(&cal, hi_blk, lo_blk, 24,
                               HDR_ADC_IK129_POLARITY, HDR_ADC_IK129_GAIN_MIN, HDR_ADC_IK129_GAIN_MAX);
        }
        CHECK(cal.gain == locked_g);

        /* Out-of-bounds gain (e.g. 20x) is rejected by [MIN, MAX] clamp */
        for (int blk = 0; blk < 40; blk++) {
            for (int i = 0; i < 24; i++) {
                int idx = blk * 24 + i;
                float x = 0.025f * sinf(2.0f * 3.14159265f * 440.0f * (float)idx / 48000.0f);
                lo_blk[i] = x;
                hi_blk[i] = x * 20.0f;
            }
            hdr_adc_cal_update(&cal, hi_blk, lo_blk, 24,
                               HDR_ADC_IK129_POLARITY, HDR_ADC_IK129_GAIN_MIN, HDR_ADC_IK129_GAIN_MAX);
        }
        CHECK(cal.gain == locked_g);
    }
}

int main(void) {
    test_quiet_uses_low_noise_adc1l();
    test_hard_strum_switches_immediately_zero_clipping();
    test_crossfade_continuity_and_1_sample_alignment();
    test_dc_recovery_hold_keeps_clipped_l_out();
    test_ik129_zero_lag_blend_and_self_cal();
    if (g_failed) return 1;
    printf("test_hdr_adc: OK\n");
    return 0;
}
