/* Host unit tests for per-preset 180 deg output polarity invert (out_phase.h).
 * Built at both DSP_BLOCK_SIZE = 48 and DSP_BLOCK_SIZE = 12 by run_host_tests.sh. */
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

#ifndef DSP_BLOCK_SIZE
#define DSP_BLOCK_SIZE 48
#endif
#define NOTE_HZ 227.0
#define PI      3.14159265358979323846

#include "../out_phase.h"
#include "../preset_store.h"
#include "../param_sysex.h"
#include "../controller_proto.h"
#include "../midi_map.h"

static int g_failed = 0;
#define CHECK(cond, ...) do { \
    if (!(cond)) { g_failed++; printf("  FAIL %s:%d: ", __FILE__, __LINE__); printf(__VA_ARGS__); printf("\n"); } \
} while (0)

static double hpf6_step(double z[6], double x1[6], double v) {
    const double a = 1.0 / (1.0 + 2.0 * PI * 5000.0 / 48000.0);
    for (int k = 0; k < 6; k++) {
        double y = a * (z[k] + v - x1[k]);
        x1[k] = v;
        z[k] = y;
        v = y;
    }
    return v;
}

static void test_normal_passthrough_bit_exact(void) {
    float pos = 0.0f;
    float l[DSP_BLOCK_SIZE], r[DSP_BLOCK_SIZE];
    float orig_l[DSP_BLOCK_SIZE], orig_r[DSP_BLOCK_SIZE];
    for (int i = 0; i < DSP_BLOCK_SIZE; i++) {
        l[i] = orig_l[i] = sinf((float)i * 0.13f);
        r[i] = orig_r[i] = cosf((float)i * 0.17f);
    }
    out_phase_apply_block(&pos, l, r, DSP_BLOCK_SIZE, 0);
    CHECK(pos == 0.0f, "pos stays 0.0f");
    CHECK(memcmp(l, orig_l, sizeof(l)) == 0 && memcmp(r, orig_r, sizeof(r)) == 0,
          "normal polarity is bit-exact pass-through");
}

static void test_invert_ramp_and_settle(void) {
    float pos = 0.0f;
    float prev_l = 1.0f;
    float max_step = 0.0f;
    int total_samples = 0;
    /* Smootherstep peak slope is 1.875 on [0,1], so |dg/du| max = 3.75 -> max per-sample step = 3.75/240. */
    const float max_allowed_step = 3.75f * OUT_PHASE_STEP + 1e-5f;

    while (total_samples < 300) {
        float l[DSP_BLOCK_SIZE], r[DSP_BLOCK_SIZE];
        for (int i = 0; i < DSP_BLOCK_SIZE; i++) {
            l[i] = 1.0f;
            r[i] = -0.5f;
        }
        out_phase_apply_block(&pos, l, r, DSP_BLOCK_SIZE, 1);
        for (int i = 0; i < DSP_BLOCK_SIZE; i++) {
            CHECK(isfinite(l[i]) && isfinite(r[i]), "finite samples during ramp");
            float d = fabsf(l[i] - prev_l);
            if (d > max_step) max_step = d;
            prev_l = l[i];
            if (total_samples + i >= OUT_PHASE_RAMP_SAMPLES) {
                CHECK(l[i] == -1.0f && r[i] == 0.5f,
                      "exact settled inversion at sample %d: l=%g r=%g", total_samples + i, l[i], r[i]);
            }
        }
        total_samples += DSP_BLOCK_SIZE;
    }
    CHECK(pos == 1.0f, "pos settles exactly to 1.0f (got %g)", pos);
    CHECK(max_step <= max_allowed_step, "ramp max step %g <= %g", max_step, max_allowed_step);

    /* Settled fast path: exact negation on arbitrary stereo waveform */
    float l[DSP_BLOCK_SIZE], r[DSP_BLOCK_SIZE];
    for (int i = 0; i < DSP_BLOCK_SIZE; i++) {
        l[i] = 0.37f * sinf((float)i * 0.21f);
        r[i] = -0.61f * cosf((float)i * 0.11f);
    }
    float ref_l[DSP_BLOCK_SIZE], ref_r[DSP_BLOCK_SIZE];
    memcpy(ref_l, l, sizeof(l));
    memcpy(ref_r, r, sizeof(r));
    out_phase_apply_block(&pos, l, r, DSP_BLOCK_SIZE, 1);
    for (int i = 0; i < DSP_BLOCK_SIZE; i++) {
        CHECK(l[i] == -ref_l[i] && r[i] == -ref_r[i], "exact bit-sign flip at i=%d", i);
    }

    /* Ramp back to normal 0.0f */
    total_samples = 0;
    prev_l = -1.0f;
    max_step = 0.0f;
    while (total_samples < 300) {
        float bl[DSP_BLOCK_SIZE], br[DSP_BLOCK_SIZE];
        for (int i = 0; i < DSP_BLOCK_SIZE; i++) { bl[i] = 1.0f; br[i] = 1.0f; }
        out_phase_apply_block(&pos, bl, br, DSP_BLOCK_SIZE, 0);
        for (int i = 0; i < DSP_BLOCK_SIZE; i++) {
            float d = fabsf(bl[i] - prev_l);
            if (d > max_step) max_step = d;
            prev_l = bl[i];
            if (total_samples + i >= OUT_PHASE_RAMP_SAMPLES) {
                CHECK(bl[i] == 1.0f && br[i] == 1.0f, "exact return to +1.0f at %d", total_samples + i);
            }
        }
        total_samples += DSP_BLOCK_SIZE;
    }
    CHECK(pos == 0.0f, "pos settles exactly back to 0.0f (got %g)", pos);
    CHECK(max_step <= max_allowed_step, "return ramp max step %g <= %g", max_step, max_allowed_step);
}

static void test_mid_ramp_reversal_and_nan_heal(void) {
    float pos = 0.0f;
    float l[DSP_BLOCK_SIZE], r[DSP_BLOCK_SIZE];
    for (int k = 0; k < 2; k++) {
        for (int i = 0; i < DSP_BLOCK_SIZE; i++) { l[i] = 1.0f; r[i] = 1.0f; }
        out_phase_apply_block(&pos, l, r, DSP_BLOCK_SIZE, 1);
    }
    CHECK(pos > 0.0f && pos < 1.0f, "mid-ramp pos in (0, 1): got %g", pos);
    float last_l = l[DSP_BLOCK_SIZE - 1];

    /* Reverse target mid-ramp and ensure smooth monotonic return */
    for (int k = 0; k < 30; k++) {
        for (int i = 0; i < DSP_BLOCK_SIZE; i++) { l[i] = 1.0f; r[i] = 1.0f; }
        out_phase_apply_block(&pos, l, r, DSP_BLOCK_SIZE, 0);
        for (int i = 0; i < DSP_BLOCK_SIZE; i++) {
            CHECK(l[i] >= last_l - 1e-6f, "monotonic return during mid-ramp reversal");
            last_l = l[i];
        }
    }
    CHECK(pos == 0.0f, "mid-ramp reversal settles back to 0.0f (got %g)", pos);

    /* NaN and +/-Inf states must self-heal immediately even under -O2 -ffast-math */
    const uint32_t bad_bits[3] = { 0x7FC00000u, 0x7F800000u, 0xFF800000u };
    for (int b = 0; b < 3; b++) {
        union { uint32_t u; float f; } v = { bad_bits[b] };
        pos = v.f;
        for (int i = 0; i < DSP_BLOCK_SIZE; i++) { l[i] = 0.5f; r[i] = -0.25f; }
        out_phase_apply_block(&pos, l, r, DSP_BLOCK_SIZE, 0);
        CHECK(out_phase_is_finite(pos) && pos == 0.0f, "bad bits 0x%08X self-heal to 0.0f (got %g)", bad_bits[b], pos);
        for (int i = 0; i < DSP_BLOCK_SIZE; i++) {
            CHECK(out_phase_is_finite(l[i]) && out_phase_is_finite(r[i]), "finite output after heal (case %d)", b);
        }
    }
}

static void test_sine_hpf_click_free(void) {
    /* Hold a continuous 227 Hz sine wave and flip polarity normal -> inverted -> normal.
     * Measure peak treble through a 6-pole 5 kHz HPF (matching test_volume_smooth.c). */
    float pos = 0.0f;
    double z_l[6] = { 0 }, x1_l[6] = { 0 };
    double z_r[6] = { 0 }, x1_r[6] = { 0 };
    double pk = 0.0, note = 0.0;
    const int settle = 24000 / DSP_BLOCK_SIZE;
    const int flip_on = settle + 4800 / DSP_BLOCK_SIZE;
    const int flip_off = flip_on + 9600 / DSP_BLOCK_SIZE;
    const int total_blks = flip_off + 9600 / DSP_BLOCK_SIZE;
    long t = 0;

    for (int blk = 0; blk < total_blks; blk++) {
        int inv = (blk >= flip_on && blk < flip_off) ? 1 : 0;
        float l[DSP_BLOCK_SIZE], r[DSP_BLOCK_SIZE];
        for (int i = 0; i < DSP_BLOCK_SIZE; i++) {
            float s = 0.5f * (float)sin(2.0 * PI * NOTE_HZ * (double)t++ / 48000.0);
            l[i] = s;
            r[i] = -s;
        }
        out_phase_apply_block(&pos, l, r, DSP_BLOCK_SIZE, inv);
        for (int i = 0; i < DSP_BLOCK_SIZE; i++) {
            double vl = fabs(hpf6_step(z_l, x1_l, l[i]));
            double vr = fabs(hpf6_step(z_r, x1_r, r[i]));
            if (blk >= settle) {
                if (vl > pk) pk = vl;
                if (vr > pk) pk = vr;
                if (fabs(l[i]) > note) note = fabs(l[i]);
            }
        }
    }
    double rel_db = 20.0 * log10((pk + 1e-12) / (note + 1e-12));
    printf("  [B=%2d] Phase invert 227 Hz sine flip: %6.1f dB treble vs note\n", DSP_BLOCK_SIZE, rel_db);
    CHECK(rel_db < -95.0, "phase invert flip clicked at %.1f dB vs note (limit -95.0 dB)", rel_db);
}

static void test_wire_and_flag_constants(void) {
    CHECK(PRESET_V2_FLAG_PHASE_INV == 0x0008u, "PRESET_V2_FLAG_PHASE_INV == 0x0008");
    CHECK((PRESET_V2_FLAG_PHASE_INV & (PRESET_V2_FLAG_LOG_MIX | PRESET_V2_FLAG_UNITY_DRIVE | PRESET_V2_FLAG_MTAP_LOUD)) == 0u,
          "PRESET_V2_FLAG_PHASE_INV is disjoint from existing v2 flags");
    CHECK(PARAM_OUT_PHASE_INV == 47u, "PARAM_OUT_PHASE_INV == 47");
    CHECK(PARAM_LAST == PARAM_OUT_PHASE_INV, "PARAM_LAST == PARAM_OUT_PHASE_INV");
    CHECK(PROTO_PARAM_COUNT == (PARAM_LAST - PARAM_FIRST + 1u), "PROTO_PARAM_COUNT matches PARAM_LAST");
    CHECK(PROTO_FEAT_OUT_PHASE_INV == 0x0100u, "PROTO_FEAT_OUT_PHASE_INV == 0x0100");
    CHECK(MM_ACT_TOGGLE_PHASE_INV == 29u, "MM_ACT_TOGGLE_PHASE_INV == 29");
}

int main(void) {
    test_normal_passthrough_bit_exact();
    test_invert_ramp_and_settle();
    test_mid_ramp_reversal_and_nan_heal();
    test_sine_hpf_click_free();
    test_wire_and_flag_constants();
    if (g_failed) {
        printf("test_out_phase_invert (B=%d): %d FAILED\n", DSP_BLOCK_SIZE, g_failed);
        return 1;
    }
    printf("test_out_phase_invert (B=%d): ALL PASSED\n", DSP_BLOCK_SIZE);
    return 0;
}
