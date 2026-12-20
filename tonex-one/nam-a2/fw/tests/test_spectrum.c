/* Host tests for spectrum.c: a sine lands in its band at its level, the output ring is analysed
 * apart from the input, low notes are not lost between bins, silence reads the floor. */
#include <math.h>
#include <stdio.h>
#include <stdlib.h>

#include <string.h>
#include "../dsp_block.h"
#include "../spectrum.c"

static int g_fail;
#define CHECK(cond, ...)                                   \
    do {                                                   \
        if (!(cond)) {                                     \
            printf("FAIL %s:%d ", __FILE__, __LINE__);     \
            printf(__VA_ARGS__);                           \
            printf("\n");                                  \
            g_fail = 1;                                    \
        }                                                  \
    } while (0)

static int band_of(float hz) { return (int)floorf(64.0f * log10f(hz / 20.0f) / 3.0f); }

/* Feeds in = sine(hz, amp), out = in * out_gain for `samples` samples, DSP_BLOCK_SIZE at a time. */
static void feed(float hz, float amp, float out_gain, int samples) {
    static double ph;
    float l[DSP_BLOCK_SIZE], r[DSP_BLOCK_SIZE], ol[DSP_BLOCK_SIZE], orr[DSP_BLOCK_SIZE];
    for (int done = 0; done < samples; done += DSP_BLOCK_SIZE) {
        for (int i = 0; i < DSP_BLOCK_SIZE; i++) {
            float x = amp * (float)sin(ph);
            ph += 6.283185307179586 * hz / 48000.0;
            l[i] = r[i] = x;
            ol[i] = orr[i] = x * out_gain;
        }
        spectrum_capture(0, l, r, DSP_BLOCK_SIZE);
        spectrum_capture(1, ol, orr, DSP_BLOCK_SIZE);
    }
}

/* Power sum of bands lo..hi, in dB. */
static float sum_db(const uint8_t *b, int lo, int hi) {
    double p = 0.0;
    for (int k = lo; k <= hi; k++) p += pow(10.0, spectrum_byte_to_db(b[k]) / 10.0);
    return (float)(10.0 * log10(p));
}

int main(void) {
    uint8_t in[SPEC_BANDS], out[SPEC_BANDS];

    spectrum_reset();
    feed(1000.0f, 1.0f, 0.5f, 1920);
    CHECK(spectrum_analyse(in, out) == 0, "under 2048 samples: nothing yet");

    feed(1000.0f, 1.0f, 0.5f, 2400);
    CHECK(spectrum_analyse(in, out) == 1, "2048 samples: a spectrum");
    int k = band_of(1000.0f);
    float in_db = sum_db(in, k - 1, k + 1), out_db = sum_db(out, k - 1, k + 1);
    CHECK(fabsf(in_db) < 0.8f, "a full-scale 1 kHz sine reads 0 dBFS around its band, got %.2f", in_db);
    CHECK(fabsf(out_db + 6.02f) < 0.8f, "the output at half level reads -6 dB, got %.2f", out_db);
    CHECK(spectrum_byte_to_db(in[k]) > spectrum_byte_to_db(in[k - 6]) + 30.0f, "1 kHz stands 30 dB over the band an octave below");
    CHECK(spectrum_byte_to_db(in[k]) > spectrum_byte_to_db(in[k + 6]) + 30.0f, "and over the band an octave above");

    /* Low E (82 Hz) at -20 dBFS: under 4 bins of resolution, its energy still adds up. */
    spectrum_reset();
    feed(82.4f, 0.1f, 1.0f, 4800);
    CHECK(spectrum_analyse(in, out) == 1, "low E analysed");
    int e = band_of(82.4f);
    float e_db = sum_db(in, e - 6, e + 6);
    CHECK(fabsf(e_db + 20.0f) < 1.0f, "low E at -20 dBFS reads -20 dB over its third of an octave, got %.2f", e_db);
    int peak = 0;
    for (int i = 1; i < (int)SPEC_BANDS; i++) if (in[i] > in[peak]) peak = i;
    CHECK(abs(peak - e) <= 2, "its loudest band is its own (band %d, got %d)", e, peak);

    /* 8 kHz: the top of the range resolves too. */
    spectrum_reset();
    feed(8000.0f, 0.5f, 1.0f, 2400);
    spectrum_analyse(in, out);
    int h = band_of(8000.0f);
    float h_db = sum_db(in, h - 1, h + 1);
    CHECK(fabsf(h_db + 6.02f) < 0.8f, "8 kHz at half scale reads -6 dB, got %.2f", h_db);

    /* Silence reads the floor everywhere. */
    spectrum_reset();
    feed(1000.0f, 0.0f, 1.0f, 2400);
    spectrum_analyse(in, out);
    int floor_all = 1;
    for (int i = 0; i < (int)SPEC_BANDS; i++) floor_all &= (in[i] == 0u && out[i] == 0u);
    CHECK(floor_all, "silence: every band at the floor");

    CHECK(spectrum_db_to_byte(0.0f) == 127u && spectrum_db_to_byte(-96.0f) == 0u && spectrum_db_to_byte(5.0f) == 127u,
          "byte scale: 0 dBFS = 127, -96 dBFS = 0, clipped above");

    /* Incremental spectrum_step() matches single-shot spectrum_analyse() bit-for-bit on multi-tone. */
    spectrum_reset();
    {
        float l[DSP_BLOCK_SIZE], r[DSP_BLOCK_SIZE], ol[DSP_BLOCK_SIZE], orr[DSP_BLOCK_SIZE];
        for (int done = 0; done < 2400; done += DSP_BLOCK_SIZE) {
            for (int i = 0; i < DSP_BLOCK_SIZE; i++) {
                int n = done + i;
                float x = 0.35f * sinf(6.2831853f * 110.0f * (float)n / 48000.0f)
                        + 0.25f * sinf(6.2831853f * 1000.0f * (float)n / 48000.0f)
                        + 0.20f * sinf(6.2831853f * 6000.0f * (float)n / 48000.0f);
                l[i] = r[i] = x;
                ol[i] = orr[i] = x * 0.5f;
            }
            spectrum_capture(0, l, r, DSP_BLOCK_SIZE);
            spectrum_capture(1, ol, orr, DSP_BLOCK_SIZE);
        }
    }
    uint8_t in_inc[SPEC_BANDS], out_inc[SPEC_BANDS];
    int steps = 0;
    while (!spectrum_step(in_inc, out_inc)) {
        steps++;
        CHECK(steps < 200, "incremental spectrum_step converges");
    }
    CHECK(steps > 10, "incremental spectrum_step splits work across many steps (got %d)", steps);
    CHECK(spectrum_analyse(in, out) == 1, "single-shot analyse after incremental");
    CHECK(memcmp(in_inc, in, SPEC_BANDS) == 0 && memcmp(out_inc, out, SPEC_BANDS) == 0,
          "incremental spectrum_step matches spectrum_analyse bit-for-bit");

    /* Interleaved spectrum_capture() between spectrum_step() slices must keep both rings frozen
     * and time-aligned, matching the pre-capture single-shot frame bit-for-bit. */
    uint8_t in_ref[SPEC_BANDS], out_ref[SPEC_BANDS];
    CHECK(spectrum_analyse(in_ref, out_ref) == 1, "reference frame before interleaved capture");
    uint8_t in_frz[SPEC_BANDS], out_frz[SPEC_BANDS];
    int hold_steps = 0;
    while (!spectrum_step(in_frz, out_frz)) {
        float junk_l[DSP_BLOCK_SIZE], junk_r[DSP_BLOCK_SIZE];
        for (int i = 0; i < DSP_BLOCK_SIZE; i++) junk_l[i] = junk_r[i] = 0.99f;
        spectrum_capture(0, junk_l, junk_r, DSP_BLOCK_SIZE);
        spectrum_capture(1, junk_l, junk_r, DSP_BLOCK_SIZE);
        hold_steps++;
        CHECK(hold_steps < 200, "interleaved spectrum_step converges");
    }
    CHECK(memcmp(in_frz, in_ref, SPEC_BANDS) == 0 && memcmp(out_frz, out_ref, SPEC_BANDS) == 0,
          "ring hold prevents tearing/skew between ring 0 and ring 1 during slicing");

    /* Resetting mid-frame cleanly restarts without corrupting the next frame. */
    for (int s = 0; s < 7; s++) (void)spectrum_step(in_inc, out_inc);
    spectrum_reset();
    CHECK(spectrum_step(in_inc, out_inc) == 0, "mid-frame reset returns 0 (needs fresh SPEC_N samples)");
    feed(1000.0f, 0.5f, 0.25f, 2400);
    while (!spectrum_step(in_inc, out_inc)) {}
    CHECK(spectrum_analyse(in, out) == 1, "analyse after mid-frame reset");
    CHECK(memcmp(in_inc, in, SPEC_BANDS) == 0 && memcmp(out_inc, out, SPEC_BANDS) == 0,
          "post-reset incremental frame matches single-shot bit-for-bit");

    if (g_fail) { printf("test_spectrum: FAILED\n"); return 1; }
    printf("test_spectrum: all passed (%d steps/frame)\n", steps);
    return 0;
}
