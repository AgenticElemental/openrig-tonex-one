/* Host regression test for #181: built-in cab 160 Hz resonance from inaccurate cab_cos(0).
 *   sh fw/tests/run_host_tests.sh
 */
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#ifndef DSP_BLOCK_SIZE
#define DSP_BLOCK_SIZE 48
#endif
#include "../dsp_block.h"
#include "../cab_ir.c"
#include "still.h"

static int g_failed;
#define CHECK(cond, ...) do { \
    if (!(cond)) { g_failed++; printf("  FAIL %s:%d: ", __FILE__, __LINE__); printf(__VA_ARGS__); printf("\n"); } \
} while (0)

static double mag_db_at(const float *ir, int n, double hz) {
    double re = 0.0, im = 0.0;
    double w = 2.0 * 3.14159265358979323846 * hz / 48000.0;
    for (int i = 0; i < n; i++) {
        re += (double)ir[i] * cos(w * i);
        im -= (double)ir[i] * sin(w * i);
    }
    double mag = sqrt(re * re + im * im);
    return (mag > 1e-12) ? (20.0 * log10(mag)) : -240.0;
}

static void test_trig_accuracy(void) {
    CHECK(cab_cos(0.0f) == 1.0f, "cab_cos(0) = %.9g (expected 1.0)", (double)cab_cos(0.0f));
    CHECK(fabsf(cab_cos(PI_F) + 1.0f) < 1e-6f, "cab_cos(pi) = %.9g", (double)cab_cos(PI_F));
    float max_sin_err = 0.0f, max_cos_err = 0.0f;
    for (int i = -400; i <= 400; i++) {
        float x = (float)i * (TWO_PI / 400.0f);
        float se = fabsf(cab_sin(x) - sinf(x));
        float ce = fabsf(cab_cos(x) - cosf(x));
        if (se > max_sin_err) max_sin_err = se;
        if (ce > max_cos_err) max_cos_err = ce;
    }
    CHECK(max_sin_err < 1e-6f, "max cab_sin err = %.9g", (double)max_sin_err);
    CHECK(max_cos_err < 1e-6f, "max cab_cos err = %.9g", (double)max_cos_err);

    const double freqs[2] = { 40.0, 100.0 };
    for (int k = 0; k < 2; k++) {
        double w = 2.0 * 3.14159265358979323846 * freqs[k] / 48000.0;
        double exact = 1.0 - cos(w);
        double got = 1.0 - (double)cab_cos((float)w);
        double rel = fabs(got - exact) / exact;
        CHECK(rel < 0.005, "1-cos(w) at %.0f Hz rel err = %.6g (got %.9g exact %.9g)",
              freqs[k], rel, got, exact);
    }
}

static void test_builtin_cabs_bass_peak(void) {
    cab_ir_init();
    cab_mic_cfg_t mc;
    cab_ir_default_mic(&mc, 0);
    float ir[CAB_IR_SAMPLES];
    for (uint8_t m = 1u; m < CAB_NUM_MODELS; m++) {
        synthesize_cab_with_mics(m, &mc, ir);
        double mid_sum = 0.0;
        int mid_n = 0;
        for (int hz = 500; hz <= 2000; hz += 25) {
            mid_sum += mag_db_at(ir, CAB_IR_SAMPLES, hz);
            mid_n++;
        }
        double mid_avg = mid_sum / (double)mid_n;
        double max_bass = -240.0;
        int peak_hz = 0;
        for (int hz = 60; hz <= 500; hz += 4) {
            double db = mag_db_at(ir, CAB_IR_SAMPLES, hz) - mid_avg;
            if (db > max_bass) { max_bass = db; peak_hz = hz; }
        }
        CHECK(max_bass <= 12.0, "cab %u bass peak +%.2f dB at %d Hz (limit +12 dB)",
              (unsigned)m, max_bass, peak_hz);
    }
}

static void test_low_cut_40hz_no_resonance(void) {
    cab_ir_init();
    int16_t delta[CAB_IR_SAMPLES];
    memset(delta, 0, sizeof(delta));
    delta[0] = 16384;
    cab_ir_load_i16(0, delta, 1.0f / 16384.0f);

    /* p[0] = 33 -> 20 * 2^(33 * 3.9069 / 127) ~= 41 Hz; p[1] = 127 (LP off); p[2] = 64 (0 dB). */
    fx_block_t b;
    memset(&b, 0, sizeof(b));
    b.enabled = 1u;
    b.model = CAB_MODEL_CUSTOM;
    b.p[0] = 33u;
    b.p[1] = 127u;
    b.p[2] = 64u;
    b.p[3] = 0u;

    const int n = 4800;
    float resp[4800];
    memset(resp, 0, sizeof(resp));
    for (int off = 0; off < n; off += DSP_BLOCK_SIZE) {
        float l[DSP_MAX_BLOCK_SIZE], r[DSP_MAX_BLOCK_SIZE];
        memset(l, 0, sizeof(l));
        memset(r, 0, sizeof(r));
        if (off == 0) { l[0] = 1.0f; r[0] = 1.0f; }
        cab_ir_process(0, l, r, still(&b));
        memcpy(resp + off, l, (size_t)DSP_BLOCK_SIZE * sizeof(float));
    }
    double ref = mag_db_at(resp, n, 1000.0);
    double db40 = mag_db_at(resp, n, 40.0) - ref;
    CHECK(db40 > -6.0 && db40 < -1.0, "Low Cut ~40 Hz gain at 40 Hz = %.2f dB (expected ~-3 dB)", db40);
    double peak = -240.0;
    int peak_hz = 0;
    for (int hz = 60; hz <= 400; hz += 5) {
        double d = mag_db_at(resp, n, hz) - ref;
        if (d > peak) { peak = d; peak_hz = hz; }
    }
    CHECK(peak <= 1.0, "Low Cut ~40 Hz resonance peak +%.2f dB at %d Hz (limit +1 dB)", peak, peak_hz);
}

int main(void) {
    printf("Testing cab trig accuracy and bass response (#181)\n");
    test_trig_accuracy();
    test_builtin_cabs_bass_peak();
    test_low_cut_40hz_no_resonance();
    printf(g_failed ? "cab_bass: %d FAILED\n" : "cab_bass: ok\n", g_failed);
    return g_failed != 0;
}
