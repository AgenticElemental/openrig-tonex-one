/* Host unit tests for fx_ringmod.c (PR #159 by @sleeping-curse):
 *   sh fw/tests/run_host_tests.sh
 * Covers sideband purity, dry unity, level endpoints, phase continuity across
 * carrier jumps, direct YIN pitch tracking (no glide on new seq) while keeping
 * 10 ms smoothing on Manual Frequency / live Ratio / Mix / Level, stale seq
 * ignored after reset and Manual -> Tracking toggle, ext[0]==0x80 safety,
 * overload clamping, NaN input recovery, and runtime 12/48-sample equivalence. */
#ifndef DSP_RUNTIME_AUDIO_MODE
#define DSP_RUNTIME_AUDIO_MODE 1
#endif

#include <math.h>
#include <stdio.h>
#include <stdlib.h>

#include "../dsp_block.h"

uint8_t  g_dsp_audio_mode   = AUDIO_MODE_HIGH_HEADROOM;
uint32_t g_dsp_block_size   = 48u;
uint32_t g_dsp_blk_per_ms   = 1u;
float    g_dsp_blk_ms_scale = 1.0f;
float    g_dsp_blk_inv      = (1.0f / 48.0f);

void dsp_audio_mode_set_vars(uint8_t mode) {
    uint8_t m = (mode == AUDIO_MODE_HIGH_HEADROOM) ? AUDIO_MODE_HIGH_HEADROOM : AUDIO_MODE_LOW_LATENCY;
    g_dsp_audio_mode   = m;
    g_dsp_block_size   = (m == AUDIO_MODE_LOW_LATENCY) ? 12u : 48u;
    g_dsp_blk_per_ms   = (m == AUDIO_MODE_LOW_LATENCY) ? 4u : 1u;
    g_dsp_blk_ms_scale = (m == AUDIO_MODE_LOW_LATENCY) ? 0.25f : 1.0f;
    g_dsp_blk_inv      = (m == AUDIO_MODE_LOW_LATENCY) ? (1.0f / 12.0f) : (1.0f / 48.0f);
}

#include "../fx_ringmod.c"

static tuner_state_t test_tuner_state;

const tuner_state_t *tuner_state(void) { return &test_tuner_state; }
void tuner_track(void) {}

#define N 48000
static float out[N];
#define EQ_N 4800
static float eq_48[EQ_N];
static float eq_12[EQ_N];
#define CHECK(c) do { if (!(c)) { printf("FAIL line %d: %s\n", __LINE__, #c); exit(1); } } while (0)
static const uint8_t manual_ext[4] = { 0, 0, 1, 0 };

static void run(fx_run_t *b, float f_in, float amp) {
    float l[DSP_MAX_BLOCK_SIZE] = { 0 };
    float r[DSP_MAX_BLOCK_SIZE] = { 0 };
    ringmod_reset_slot(0);
    for (int n = 0; n + DSP_BLOCK_SIZE <= 2 * N; n += DSP_BLOCK_SIZE) {
        for (int i = 0; i < DSP_BLOCK_SIZE; i++) {
            l[i] = r[i] = amp * (float)sin(6.283185307179586 * f_in * (n + i) / 48000.0);
        }
        ringmod_process(0, l, r, b, manual_ext);
        if (n >= N) {
            for (int i = 0; i < DSP_BLOCK_SIZE; i++) out[n - N + i] = l[i];
        }
    }
}

static fx_run_t block(float freq, float level, float mix) {
    fx_run_t b = { 0 };
    b.enabled = 1;
    b.k[0] = freq;
    b.k[2] = level;
    b.k[3] = mix;
    return b;
}

static double level(double f) {
    double re = 0, im = 0;
    for (int n = 0; n < N; n++) {
        re += out[n] * cos(6.283185307179586 * f * n / 48000.0);
        im += out[n] * sin(6.283185307179586 * f * n / 48000.0);
    }
    return 2.0 * sqrt(re * re + im * im) / N;
}

static double hz(int p) { return 20.0f * fast_exp2((float)p * (7.965784f / 127.0f)); }

static float guitar(int n) {
    double v = 0;
    for (int h = 1; h <= 8; h++) v += sin(6.283185307179586 * 82.41 * h * n / 48000.0) / h;
    return (float)(0.5 * tanh(3.0 * v));
}

static void knob_jump(int from, int to) {
    enum { AT = 24000, END = AT + 2400 }; /* multiple of 12 and 48 */
    fx_run_t b = block((float)from, 64, 127);
    float l[DSP_MAX_BLOCK_SIZE] = { 0 };
    float r[DSP_MAX_BLOCK_SIZE] = { 0 };
    double ph = 0, f = hz(from), x1 = 0, y1 = 0, prev = 0, err = 0, step = 0;
    ringmod_reset_slot(0);
    for (int n = 0; n < END; n += DSP_BLOCK_SIZE) {
        if (n == AT) b.k[0] = (float)to;
        for (int i = 0; i < DSP_BLOCK_SIZE; i++) l[i] = r[i] = guitar(n + i);
        ringmod_process(0, l, r, &b, manual_ext);
        for (int i = 0; i < DSP_BLOCK_SIZE; i++) {
            double x = guitar(n + i);
            f += (hz((int)b.k[0]) - f) / 481.0;
            y1 = x - x1 + 0.998691 * y1; x1 = x;
            double want = y1 * sin(ph);
            ph = fmod(ph + 6.283185307179586 * f / 48000.0, 6.283185307179586);
            CHECK(l[i] == r[i]);
            if (n + i > AT - 4800) {
                if (fabs(l[i] - want) > err) err = fabs(l[i] - want);
                if (fabs(l[i] - prev) > step) step = fabs(l[i] - prev);
            }
            prev = l[i];
        }
    }
    printf("ringmod: block %d, p0 %d->%d: max error %.5f, max sample step %.3f\n",
           DSP_BLOCK_SIZE, from, to, err, step);
    CHECK(err < 0.01);
}

static void run_blocks(const fx_run_t *b, const uint8_t ext[4], int samples) {
    float l[DSP_MAX_BLOCK_SIZE] = { 0 };
    float r[DSP_MAX_BLOCK_SIZE] = { 0 };
    for (int n = 0; n < samples; n += DSP_BLOCK_SIZE) {
        ringmod_process(0, l, r, b, ext);
    }
}

static void test_tracking_glide_and_ratio(void) {
    fx_run_t b = block(64, 64, 127);
    const uint8_t track_half[4] = { 0, 0, 0, 0 };
    const uint8_t track_double[4] = { 106, 0, 0, 0 }; /* ~x2 */
    const uint8_t ext_hi_bit[4] = { 0x80, 0, 0x80, 0 };

    /* Stale seq before reset must be ignored (stay at manual frequency). */
    test_tuner_state.freq_hz = 440.0f;
    test_tuner_state.seq = 10;
    ringmod_reset_slot(0);
    run_blocks(&b, track_half, 480);
    CHECK(fabs(g_rm[0].inc / RM_INC_PER_HZ - hz(64)) < 0.2);

    /* New note after reset snaps directly to 220 Hz on the first block (no extra pitch glide). */
    test_tuner_state.freq_hz = 440.0f;
    test_tuner_state.seq = 11;
    run_blocks(&b, track_half, DSP_BLOCK_SIZE);
    CHECK(fabsf(g_rm[0].inc / RM_INC_PER_HZ - 220.0f) < 0.5f);

    /* Subsequent accepted YIN estimates step directly on the first block as well. */
    test_tuner_state.freq_hz = 330.0f;
    test_tuner_state.seq = 12;
    run_blocks(&b, track_half, DSP_BLOCK_SIZE);
    CHECK(fabsf(g_rm[0].inc / RM_INC_PER_HZ - 165.0f) < 0.5f);

    test_tuner_state.freq_hz = 440.0f;
    test_tuner_state.seq = 13;
    run_blocks(&b, track_half, DSP_BLOCK_SIZE);
    CHECK(fabsf(g_rm[0].inc / RM_INC_PER_HZ - 220.0f) < 0.5f);

    /* Live Ratio change without bumping seq glides smoothly toward ~880 Hz (440 * x2). */
    run_blocks(&b, track_double, 240); /* 5 ms: strictly mid-glide */
    float mid = g_rm[0].inc / RM_INC_PER_HZ;
    CHECK(mid > 350.0f && mid < 700.0f);
    run_blocks(&b, track_double, 4800);
    CHECK(fabsf(g_rm[0].inc / RM_INC_PER_HZ - 880.0f) < 4.0f);

    /* High bit 0x80 on ext[0] / ext[2] falls back cleanly to ratio 0.5 and tracking ON. */
    run_blocks(&b, ext_hi_bit, 4800);
    CHECK(fabsf(g_rm[0].inc / RM_INC_PER_HZ - 220.0f) < 0.5f);

    /* Switching Manual -> Tracking in silence ignores tuner seq updates made while Manual. */
    run_blocks(&b, manual_ext, 4800);
    CHECK(fabs(g_rm[0].inc / RM_INC_PER_HZ - hz(64)) < 0.5);
    test_tuner_state.freq_hz = 660.0f;
    test_tuner_state.seq = 14;
    run_blocks(&b, manual_ext, 480);
    run_blocks(&b, track_half, 4800);
    CHECK(fabs(g_rm[0].inc / RM_INC_PER_HZ - hz(64)) < 0.5);
}

static void test_nan_and_clamp_recovery(void) {
    fx_run_t b = block(64, 64, 127);
    float l[DSP_MAX_BLOCK_SIZE] = { 0 };
    float r[DSP_MAX_BLOCK_SIZE] = { 0 };
    ringmod_reset_slot(0);
    l[0] = NAN;
    r[0] = INFINITY;
    ringmod_process(0, l, r, &b, manual_ext);
    for (int i = 0; i < DSP_BLOCK_SIZE; i++) {
        CHECK(isfinite(l[i]) && isfinite(r[i]));
    }
    CHECK(rm_flush(20.0f) == 16.0f && rm_flush(-20.0f) == -16.0f);
    for (int i = 0; i < DSP_BLOCK_SIZE; i++) l[i] = r[i] = 0.25f;
    ringmod_process(0, l, r, &b, manual_ext);
    for (int i = 0; i < DSP_BLOCK_SIZE; i++) {
        CHECK(isfinite(l[i]) && isfinite(r[i]));
    }
}

static void capture_eq(float dst[EQ_N]) {
    fx_run_t b = block(32, 64, 127);
    float l[DSP_MAX_BLOCK_SIZE] = { 0 };
    float r[DSP_MAX_BLOCK_SIZE] = { 0 };
    ringmod_reset_slot(0);
    for (int n = 0; n < EQ_N; n += DSP_BLOCK_SIZE) {
        if (n == EQ_N / 2) b.k[0] = 96.0f;
        for (int i = 0; i < DSP_BLOCK_SIZE; i++) l[i] = r[i] = guitar(n + i);
        ringmod_process(0, l, r, &b, manual_ext);
        for (int i = 0; i < DSP_BLOCK_SIZE; i++) dst[n + i] = l[i];
    }
}

static void run_suite(uint8_t mode) {
    dsp_audio_mode_set_vars(mode);
    fx_run_t b = block(64, 64, 127);
    double fc = 20.0 * pow(2.0, 64 * 7.965784 / 127.0);

    run(&b, 1000.0f, 0.5f);
    CHECK(fabs(level(1000 - fc) - 0.25) < 0.01 && fabs(level(1000 + fc) - 0.25) < 0.01);
    CHECK(level(1000) < 0.002);
    double h3 = level(3 * fc - 1000) / level(1000 - fc);
    printf("ringmod (blk %d): fc %.1f Hz, carrier 3rd harmonic product %.1f dB\n",
           DSP_BLOCK_SIZE, fc, 20 * log10(h3 + 1e-12));
    CHECK(h3 < 0.0025);

    b.k[3] = 0; /* dry */
    run(&b, 1000.0f, 0.5f);
    CHECK(fabs(level(1000) - 0.5) < 0.001);

    /* Level: exact end points (dry path, so only the gain acts) */
    const int lv[3] = { 0, 64, 127 };
    const double db[3] = { -12.0, 0.0, 12.0 };
    for (int i = 0; i < 3; i++) {
        b.k[2] = (float)lv[i];
        run(&b, 1000.0f, 0.2f);
        double got = 20 * log10(level(1000) / 0.2);
        printf("ringmod (blk %d): p2=%d -> %+.3f dB\n", DSP_BLOCK_SIZE, lv[i], got);
        CHECK(fabs(got - db[i]) < 0.005);
    }

    knob_jump(0, 127);
    knob_jump(127, 0);
    knob_jump(64, 96);
    test_tracking_glide_and_ratio();
    test_nan_and_clamp_recovery();
}

int main(void) {
    run_suite(AUDIO_MODE_HIGH_HEADROOM);
    capture_eq(eq_48);

    run_suite(AUDIO_MODE_LOW_LATENCY);
    capture_eq(eq_12);

    float max_diff = 0.0f;
    for (int i = 0; i < EQ_N; i++) {
        float d = fabsf(eq_48[i] - eq_12[i]);
        if (d > max_diff) max_diff = d;
    }
    printf("ringmod: 12 vs 48 equivalence max diff %.8f\n", max_diff);
    CHECK(max_diff < 1e-6f);

    puts("ringmod: OK");
    return 0;
}
