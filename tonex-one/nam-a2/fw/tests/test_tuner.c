/* Host test: the tuner reads true pitch (v1.3.53). Before, its log2 polynomial put G strings 7
 * cents sharp and low / high E 3 cents sharp, so tuning to the pedal left them flat. */
#include <math.h>
#include <stdio.h>
#include <stdlib.h>

#ifndef M_PI /* -std=c11 hides it in glibc */
#define M_PI 3.14159265358979323846
#endif

#include "../tuner.c"

static int fails;

#define CHECK(cond, ...)                                  \
    do {                                                  \
        if (!(cond)) {                                    \
            printf("FAIL %s:%d: ", __FILE__, __LINE__);   \
            printf(__VA_ARGS__);                          \
            printf("\n");                                 \
            fails++;                                      \
        }                                                 \
    } while (0)

/* Plays a sine into a fresh tuner for `blocks_ms` ms and returns its reading. */
static tuner_state_t play(double hz, double amp, int blocks_ms) {
    tuner_init();
    tuner_set_active(1);
    float blk[DSP_MAX_BLOCK_SIZE];
    double ph = 0.0, inc = 2.0 * M_PI * hz / 48000.0;
    for (int b = 0; b < blocks_ms * (int)DSP_BLK_PER_MS; b++) {
        for (int i = 0; i < DSP_BLOCK_SIZE; i++) {
            blk[i] = (float)(amp * sin(ph));
            ph += inc;
            if (ph > 2.0 * M_PI) ph -= 2.0 * M_PI;
        }
        tuner_process_48(blk);
    }
    return *tuner_state();
}

static void log2_is_exact(void) {
    double worst = 0.0;
    for (int i = 0; i <= 20000; i++) {
        double x = (38.0 / 440.0) * pow(1350.0 / 38.0, i / 20000.0);
        double err = fabs((double)tuner_log2f((float)x) - log2(x));
        if (err > worst) worst = err;
    }
    CHECK(worst * 1200.0 < 0.001, "log2 off by %.4f cents", worst * 1200.0);
    printf("log2 worst error %.5f cents over 38..1350 Hz\n", worst * 1200.0);
}

static void open_strings_read_zero(void) {
    static const struct { const char *name; double hz; int note; } s[] = {
        { "E2", 82.4069, 40 }, { "A2", 110.0, 45 }, { "D3", 146.8324, 50 },
        { "G3", 195.9977, 55 }, { "G#3", 207.6523, 56 }, { "B3", 246.9417, 59 }, { "E4", 329.6276, 64 },
    };
    for (unsigned i = 0; i < sizeof s / sizeof s[0]; i++) {
        tuner_state_t t = play(s[i].hz, 0.3, 600);
        CHECK(t.locked && t.midi_note == s[i].note, "%s: note %d", s[i].name, t.midi_note);
        CHECK(t.cents >= -1 && t.cents <= 1, "%s: %d cents", s[i].name, t.cents);
        printf("%-4s %3d cents\n", s[i].name, t.cents);
    }
}

static void detuned_reads_its_offset(void) {
    static const int offs[] = { -40, -20, -7, 7, 20, 40 };
    for (unsigned i = 0; i < sizeof offs / sizeof offs[0]; i++) {
        double hz = 195.9977 * pow(2.0, offs[i] / 1200.0); /* G3, the string that read sharpest */
        tuner_state_t t = play(hz, 0.3, 600);
        CHECK(t.locked && t.midi_note == 55, "G3 %+d: note %d", offs[i], t.midi_note);
        CHECK(abs(t.cents - offs[i]) <= 1, "G3 %+d: read %d", offs[i], t.cents);
    }
}

static void background_tracks_full_range_and_gates_noise(void) {
    static const struct { const char *name; double hz; } notes[] = {
        { "E1", 41.2034 }, { "C2", 65.4064 }, { "E2", 82.4069 }, { "A2", 110.0 },
        { "C3", 130.8128 }, { "G3", 195.9977 }, { "C4", 261.6256 }, { "A4", 440.0 },
    };
    for (unsigned k = 0; k < sizeof notes / sizeof notes[0]; k++) {
        tuner_init();
        float blk[DSP_MAX_BLOCK_SIZE];
        double ph = 0.0, inc = 2.0 * M_PI * notes[k].hz / 48000.0;
        for (int b = 0; b < 300 * (int)DSP_BLK_PER_MS; b++) {
            tuner_track();
            for (int i = 0; i < DSP_BLOCK_SIZE; i++) {
                double s = (0.5 * sin(ph) + 1.0 * sin(2.0 * ph) + 0.8 * sin(3.0 * ph) + 0.4 * sin(4.0 * ph)) / 2.2;
                blk[i] = (float)(0.25 * s);
                ph += inc;
                if (ph > 2.0 * M_PI) ph -= 2.0 * M_PI;
            }
            tuner_process_48(blk);
        }
        tuner_state_t t = *tuner_state();
        CHECK(t.locked && !t.active, "bg %s: locked=%d active=%d", notes[k].name, t.locked, t.active);
        double err_cents = t.locked ? fabs(1200.0 * log2((double)t.freq_hz / notes[k].hz)) : 9999.0;
        CHECK(err_cents < 2.0, "bg %s: freq %.2f Hz (err %.2f cents)", notes[k].name, t.freq_hz, err_cents);
    }

    /* Low-level noise below the -74 dBFS gate stays unlocked */
    tuner_init();
    float blk[DSP_MAX_BLOCK_SIZE];
    double ph = 0.0, inc = 2.0 * M_PI * 65.4064 / 48000.0;
    for (int b = 0; b < 250 * (int)DSP_BLK_PER_MS; b++) {
        tuner_track();
        for (int i = 0; i < DSP_BLOCK_SIZE; i++) {
            blk[i] = (float)(0.0001 * sin(ph));
            ph += inc;
            if (ph > 2.0 * M_PI) ph -= 2.0 * M_PI;
        }
        tuner_process_48(blk);
    }
    CHECK(!tuner_state()->locked, "bg quiet: expected unlocked, got %.2f Hz", tuner_state()->freq_hz);

    /* Quiet notes (~-63 dBFS RMS) lock cleanly in both active and background modes */
    tuner_state_t tq = play(110.0, 0.001, 600);
    CHECK(tq.locked && tq.midi_note == 45 && abs(tq.cents) <= 2,
          "active quiet A2: locked=%d note=%d cents=%d", tq.locked, tq.midi_note, tq.cents);
    tuner_init();
    ph = 0.0;
    inc = 2.0 * M_PI * 65.4064 / 48000.0;
    for (int b = 0; b < 300 * (int)DSP_BLK_PER_MS; b++) {
        tuner_track();
        for (int i = 0; i < DSP_BLOCK_SIZE; i++) {
            blk[i] = (float)(0.001 * sin(ph));
            ph += inc;
            if (ph > 2.0 * M_PI) ph -= 2.0 * M_PI;
        }
        tuner_process_48(blk);
    }
    tuner_state_t tqb = *tuner_state();
    double qerr = tqb.locked ? fabs(1200.0 * log2((double)tqb.freq_hz / 65.4064)) : 9999.0;
    CHECK(tqb.locked && qerr < 2.0, "bg quiet C2: locked=%d freq=%.2f Hz (err %.2f cents)", tqb.locked, tqb.freq_hz, qerr);
}

static void background_note_transitions_fast_and_direct(void) {
    static const struct {
        const char *name;
        double f1, f2;
        int gap_ms, tail_ms, max_lat_ms;
    } cases[] = {
        { "C2->150ms->C3", 65.4064, 130.8128, 150, 0, 65 },
        { "C3->150ms->C2", 130.8128, 65.4064, 150, 0, 85 },
        { "C2->150ms->C4", 65.4064, 261.6256, 150, 0, 60 },
        { "C4->150ms->C2", 261.6256, 65.4064, 150, 0, 85 },
        { "C2->40ms+30ms_tail->C3", 65.4064, 130.8128, 40, 30, 70 },
    };
    const int t1_end = 400;
    for (unsigned c = 0; c < sizeof cases / sizeof cases[0]; c++) {
        tuner_init();
        float blk[DSP_MAX_BLOCK_SIZE];
        double ph1 = 0.0, ph2 = 0.0;
        int t2_start = t1_end + cases[c].gap_ms;
        int total_ms = t2_start + 300;
        uint16_t last_seq = tuner_state()->seq;
        int first_good_ms = -1;
        for (int b = 0; b < total_ms * (int)DSP_BLK_PER_MS; b++) {
            tuner_track();
            for (int i = 0; i < DSP_BLOCK_SIZE; i++) {
                int sidx = b * DSP_BLOCK_SIZE + i;
                double t = (double)sidx / 48000.0;
                double ms_f = t * 1000.0;
                double x = 0.0;
                if (ms_f < (double)(t1_end + cases[c].tail_ms)) {
                    double env = (ms_f < (double)t1_end)
                        ? exp(-t * 1.5)
                        : exp(-(ms_f - (double)t1_end) / (cases[c].tail_ms > 0 ? cases[c].tail_ms / 3.0 : 1.0)) * exp(-0.6);
                    if (ms_f < 5.0) env *= ms_f / 5.0;
                    double s = (sin(ph1) + 0.55 * sin(2.0 * ph1) + 0.30 * sin(3.0 * ph1) + 0.15 * sin(4.0 * ph1)) / 1.7;
                    x += 0.35 * env * s;
                    ph1 += 2.0 * M_PI * cases[c].f1 / 48000.0;
                    if (ph1 > 2.0 * M_PI) ph1 -= 2.0 * M_PI;
                }
                if (ms_f >= (double)t2_start) {
                    double dt = t - (double)t2_start / 1000.0;
                    double env = exp(-dt * 1.5);
                    if (dt < 0.004) env *= dt / 0.004;
                    double s = (sin(ph2) + 0.55 * sin(2.0 * ph2) + 0.30 * sin(3.0 * ph2) + 0.15 * sin(4.0 * ph2)) / 1.7;
                    x += 0.35 * env * s;
                    ph2 += 2.0 * M_PI * cases[c].f2 / 48000.0;
                    if (ph2 > 2.0 * M_PI) ph2 -= 2.0 * M_PI;
                }
                blk[i] = (float)x;
            }
            tuner_process_48(blk);
            const tuner_state_t *ts = tuner_state();
            if (ts->seq != last_seq) {
                last_seq = ts->seq;
                int ms = b / (int)DSP_BLK_PER_MS;
                if (ms >= t2_start) {
                    double r1 = fabs((double)ts->freq_hz - cases[c].f1) / cases[c].f1;
                    double r2 = fabs((double)ts->freq_hz - cases[c].f2) / cases[c].f2;
                    CHECK(r1 < 0.03 || r2 < 0.03, "%s at %+d ms: bogus %.2f Hz",
                          cases[c].name, ms - t2_start, ts->freq_hz);
                    if (r2 < 0.03 && first_good_ms < 0) first_good_ms = ms - t2_start;
                }
            }
        }
        CHECK(first_good_ms >= 0 && first_good_ms <= cases[c].max_lat_ms,
              "%s: lock latency %d ms (limit %d ms)", cases[c].name, first_good_ms, cases[c].max_lat_ms);
        printf("bg %-24s locked at %2d ms (limit %d ms)\n", cases[c].name, first_good_ms, cases[c].max_lat_ms);
    }
}

int main(void) {
    log2_is_exact();
    open_strings_read_zero();
    detuned_reads_its_offset();
    background_tracks_full_range_and_gates_noise();
    background_note_transitions_fast_and_direct();
    if (fails) {
        printf("test_tuner: %d failed\n", fails);
        return 1;
    }
    printf("test_tuner: all passed\n");
    return 0;
}
