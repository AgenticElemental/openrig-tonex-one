/* Host regression tests for click-free volume, level, and mix sweeps (#170):
 *   sh fw/tests/run_host_tests.sh
 * Measures peak treble through a 6-pole 5 kHz high-pass filter on a held 227 Hz sine
 * during 15-CC step sweeps (matching expression pedal jumps) at DSP_BLOCK_SIZE = 48 and 12. */
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#ifndef DSP_BLOCK_SIZE
#define DSP_BLOCK_SIZE 48
#endif
#define NOTE_HZ 227.0
#define PI 3.14159265358979

#include "../fx.h"
volatile uint32_t g_beat_phase = 0u;
volatile uint32_t g_beat_inc = 0u;
volatile uint8_t  g_beat_held = 0u;
uint8_t           g_fx_beat_cycles[FX_ASSIGNABLE_SLOTS];

#include "../fx.c"
#include "../fx_plate.c"
#include "../fx_spring.c"
#include "../fx_twin.c"
#include "../comp.c"
#include "../amp_sim.c"
#include "../fx_v16.c"
#include "../fx_run.h"

int g_ext_itcm = 1;
static uint8_t g_mock_sdram[4u * 1024u * 1024u];
static size_t  g_mock_off = 0u;
int sdram_ok(void) { return 1; }
int cold_code_ready(void) { return 1; }
void *sdram_alloc(size_t bytes) {
    size_t p = (g_mock_off + 31u) & ~31u;
    if (p + bytes > sizeof(g_mock_sdram)) return NULL;
    g_mock_off = p + bytes;
    return &g_mock_sdram[p];
}
void acoustic_reset_slot(int s) { (void)s; }
void acoustic_set_ext_p(int s, uint8_t d, uint8_t a) { (void)s; (void)d; (void)a; }
void feedback_reset_slot(int s) { (void)s; }
void dyneq_reset_slot(int s) { (void)s; }

static int g_failed = 0;
#define CHECK(cond, ...) do { \
    if (!(cond)) { g_failed++; printf("  FAIL %s:%d: ", __FILE__, __LINE__); printf(__VA_ARGS__); printf("\n"); } \
} while (0)

static fxs_t g_dl[96128], g_dr[96128];
static float g_pmem[PLATE_SLOW_SAMPLES];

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

static void init_time(void) {
    fx_tone_cfg_t t;
    fx_tone_default(&t);
    fx_set_tone_cfg(&t);
    memset(g_dly, 0, sizeof(g_dly));
    g_dly[0].buf_l = g_dl;
    g_dly[0].buf_r = g_dr;
    g_dly[0].dir = 1;
    g_dly[0].len = g_dly[0].max_len = 96128u;
    memset(g_rev, 0, sizeof(g_rev));
    memset(&g_rev_ram, 0, sizeof(g_rev_ram));
    memset(g_pmem, 0, sizeof(g_pmem));
    g_rev[0].t = &REVRAM->rev_a;
    g_rev[0].plate_mem = g_pmem;
}

static double run_knob_pass(int kind, fx_block_t b, int param, int step_cc, int held_cc) {
    fx_reset_slot_state(0);
    amp_sim_reset(0);
    init_time();
    fx_v16_reset_all();
    fx_v16_set_preset_flags(0u);
    b.p[param] = (held_cc >= 0) ? (uint8_t)held_cc : 0u;
    fx_run_t r;
    fx_run_set(&r, &b);
    double z[6] = { 0 }, x1[6] = { 0 }, pk = 0.0, note = 0.0;
    const int settle = 48000 / DSP_BLOCK_SIZE;
    const int step = 1200 / DSP_BLOCK_SIZE;
    const int nsteps = 127 / step_cc + 2;
    long t = 0;
    for (int blk = 0; blk < settle + (nsteps * 2) * step; blk++) {
        if (held_cc < 0 && blk >= settle && (blk - settle) % step == 0) {
            int k = (blk - settle) / step;
            int cc = (k < nsteps) ? (k * step_cc) : ((2 * nsteps - 1 - k) * step_cc);
            if (cc < 0) cc = 0;
            if (cc > 127) cc = 127;
            b.p[param] = (uint8_t)cc;
        }
        fx_run_follow(&r, &b);
        float l[DSP_BLOCK_SIZE], rr[DSP_BLOCK_SIZE];
        for (int i = 0; i < DSP_BLOCK_SIZE; i++) {
            l[i] = rr[i] = 0.10f * (float)sin(2.0 * PI * NOTE_HZ * (double)t++ / 48000.0);
        }
        switch (kind) {
        case 0: amp_sim_process(0, l, rr, &r); break;
        case 1: fx_process_reverb_trails(0, l, rr, &r, 1); break;
        case 2: fx_process_drive(0, l, rr, &r); break;
        case 3: fx_process_drive2(0, l, rr, &r); break;
        case 4: fx_v16_begin_block(); fx_v16_process_aw_galactic(0, l, rr, &r); break;
        case 5: fx_v16_begin_block(); fx_v16_process_aw_cybercity(0, l, rr, &r); break;
        case 6: fx_v16_begin_block(); fx_v16_process_lofi_delay(0, l, rr, &r); break;
        case 7: fx_v16_begin_block(); fx_v16_process_lofi_reverb(0, l, rr, &r); break;
        default: break;
        }
        for (int i = 0; i < DSP_BLOCK_SIZE; i++) {
            double v = hpf6_step(z, x1, l[i]);
            if (blk > settle / 2) {
                if (fabs(v) > pk) pk = fabs(v);
                if (fabs(l[i]) > note) note = fabs(l[i]);
            }
        }
    }
    return 20.0 * log10((pk + 1e-12) / (note + 1e-12));
}

static void sweep_knob(const char *name, int kind, fx_block_t b, int param, int step_cc, double limit_db) {
    double rel = run_knob_pass(kind, b, param, step_cc, -1);
    printf("  [B=%2d] %-28s %6.1f dB vs note (limit %.1f)\n", DSP_BLOCK_SIZE, name, rel, limit_db);
    CHECK(rel < limit_db, "%s clicked at %.1f dB vs note", name, rel);
}

/* For effects with Q15/LoFi inherent treble floors, verify sweep does not exceed held-still baseline by >= 6 dB (or stays < -95 dB). */
static void sweep_knob_vs_still(const char *name, int kind, fx_block_t b, int param, int step_cc) {
    double still_db = -240.0;
    for (int cc = 0; cc <= 127; cc = (cc == 126) ? 127 : cc + 21) {
        double h = run_knob_pass(kind, b, param, step_cc, cc);
        if (h > still_db) still_db = h;
    }
    double rel = run_knob_pass(kind, b, param, step_cc, -1);
    printf("  [B=%2d] %-28s %6.1f dB vs note (%+5.1f dB over still %.1f)\n",
           DSP_BLOCK_SIZE, name, rel, rel - still_db, still_db);
    CHECK(rel < still_db + 6.0 || rel < -95.0,
          "%s clicked at %.1f dB vs note (still %.1f dB)", name, rel, still_db);
}

static void check_eq10_level(int step_cc) {
    fx_reset_slot_state(0);
    eq_ext_cfg_t c;
    fx_eq_ext_default(&c);
    c.level_cc = 0u;
    fx_set_eq_ext_block(0, &c);
    fx_block_t b = { 1, 5, { 64, 64, 64, 64 } };
    fx_run_t r;
    fx_run_set(&r, &b);
    double z[6] = { 0 }, x1[6] = { 0 }, pk = 0.0, note = 0.0;
    const int settle = 48000 / DSP_BLOCK_SIZE;
    const int step = 1200 / DSP_BLOCK_SIZE;
    const int nsteps = 127 / step_cc + 2;
    long t = 0;
    for (int blk = 0; blk < settle + (nsteps * 2) * step; blk++) {
        if (blk >= settle && (blk - settle) % step == 0) {
            int k = (blk - settle) / step;
            int cc = (k < nsteps) ? (k * step_cc) : ((2 * nsteps - 1 - k) * step_cc);
            if (cc < 0) cc = 0;
            if (cc > 127) cc = 127;
            c.level_cc = (uint8_t)cc;
            fx_set_eq_ext_block(0, &c);
        }
        float l[DSP_BLOCK_SIZE], rr[DSP_BLOCK_SIZE];
        for (int i = 0; i < DSP_BLOCK_SIZE; i++) {
            l[i] = rr[i] = 0.10f * (float)sin(2.0 * PI * NOTE_HZ * (double)t++ / 48000.0);
        }
        fx_process_eq(0, l, rr, &r);
        for (int i = 0; i < DSP_BLOCK_SIZE; i++) {
            double v = hpf6_step(z, x1, l[i]);
            if (blk > settle / 2) {
                if (fabs(v) > pk) pk = fabs(v);
                if (fabs(l[i]) > note) note = fabs(l[i]);
            }
        }
    }
    double rel = 20.0 * log10((pk + 1e-12) / (note + 1e-12));
    printf("  [B=%2d] %-28s %6.1f dB vs note (limit -95.0)\n", DSP_BLOCK_SIZE, "EQ10 level_cc (2-stg)", rel);
    CHECK(rel < -95.0, "EQ10 level_cc clicked at %.1f dB vs note", rel);
}

static void check_two_stage_gain_slew(int step_cc) {
    /* Mirrors Input Trim (g_in_trim_slew) and per-block Output Level (g_blk_vol_slew) 2-stage 0.008f slew. */
    double z[6] = { 0 }, x1[6] = { 0 }, pk = 0.0, note = 0.0;
    float s1 = 0.0f, s2 = 0.0f, tgt = 0.0f;
    const int settle = 48000 / DSP_BLOCK_SIZE;
    const int step = 1200 / DSP_BLOCK_SIZE;
    const int nsteps = 127 / step_cc + 2;
    long t = 0;
    for (int blk = 0; blk < settle + (nsteps * 2) * step; blk++) {
        if (blk >= settle && (blk - settle) % step == 0) {
            int k = (blk - settle) / step;
            int cc = (k < nsteps) ? (k * step_cc) : ((2 * nsteps - 1 - k) * step_cc);
            if (cc < 0) cc = 0;
            if (cc > 127) cc = 127;
            tgt = fx_curve_out_vol((uint8_t)(cc ? cc : 1));
        }
        const float eps = 1e-6f + 3e-5f * tgt;
        int cnst = (f_abs(tgt - s1) < eps && f_abs(tgt - s2) < eps);
        if (cnst) s1 = s2 = tgt;
        for (int i = 0; i < DSP_BLOCK_SIZE; i++) {
            if (!cnst) {
                s1 += 0.008f * (tgt - s1);
                s2 += 0.008f * (s1 - s2);
            }
            float x = 0.10f * (float)sin(2.0 * PI * NOTE_HZ * (double)t++ / 48000.0);
            float y = x * s2;
            double v = hpf6_step(z, x1, y);
            if (blk > settle / 2) {
                if (fabs(v) > pk) pk = fabs(v);
                if (fabs(y) > note) note = fabs(y);
            }
        }
        if (f_abs(tgt - s1) < eps && f_abs(tgt - s2) < eps) s1 = s2 = tgt;
    }
    double rel = 20.0 * log10((pk + 1e-12) / (note + 1e-12));
    printf("  [B=%2d] %-28s %6.1f dB vs note (limit -110.0)\n", DSP_BLOCK_SIZE, "2-stg 0.008f out_vol", rel);
    CHECK(rel < -110.0, "2-stage 0.008f clicked at %.1f dB vs note", rel);

    /* Exact settle check ascending to unity, and descending from boost (ULP stall check) */
    const struct { float start; float target; const char *label; } cases[] = {
        { 0.125f, 1.0f,   "ascending -18dB->0dB" },
        { 3.98f,  1.0f,   "descending +12dB->0dB" },
        { 17.78f, 3.162f, "input trim +15dB->0dB" },
    };
    for (size_t c = 0; c < sizeof(cases) / sizeof(cases[0]); c++) {
        s1 = s2 = cases[c].start;
        tgt = cases[c].target;
        const float eps = 1e-6f + 3e-5f * tgt;
        for (int blk = 0; blk < 4000 / DSP_BLOCK_SIZE; blk++) {
            for (int i = 0; i < DSP_BLOCK_SIZE; i++) {
                s1 += 0.008f * (tgt - s1);
                s2 += 0.008f * (s1 - s2);
            }
            if (f_abs(tgt - s1) < eps && f_abs(tgt - s2) < eps) {
                s1 = s2 = tgt;
                break;
            }
        }
        CHECK(s1 == tgt && s2 == tgt, "2-stage slew %s failed to settle exactly (s1=%.7f s2=%.7f tgt=%.7f)",
              cases[c].label, s1, s2, tgt);
    }
}

static void check_nam_k_glide_curve(int step_cc) {
    /* Mirrors nam_gain_of_k feeding run_nam_block's dsp_gain_step linear ramp. */
    fx_block_t b = { 1, 0, { 0, 0, 127, 0 } };
    fx_run_t r;
    fx_run_set(&r, &b);
    float g_cur = 0.0f;
    double z[6] = { 0 }, x1[6] = { 0 }, pk = 0.0, note = 0.0;
    const int settle = 48000 / DSP_BLOCK_SIZE;
    const int step = 1200 / DSP_BLOCK_SIZE;
    const int nsteps = 127 / step_cc + 2;
    long t = 0;
    for (int blk = 0; blk < settle + (nsteps * 2) * step; blk++) {
        if (blk >= settle && (blk - settle) % step == 0) {
            int k = (blk - settle) / step;
            int cc = (k < nsteps) ? (k * step_cc) : ((2 * nsteps - 1 - k) * step_cc);
            if (cc < 0) cc = 0;
            if (cc > 127) cc = 127;
            b.p[1] = (uint8_t)cc;
        }
        fx_run_follow(&r, &b);
        float to = r.k[1] * (2.0f / 127.0f);
        float g_end = dsp_gain_step(g_cur, to);
        float dg = (g_end - g_cur) * DSP_BLK_INV;
        for (int i = 0; i < DSP_BLOCK_SIZE; i++) {
            g_cur += dg;
            float x = 0.10f * (float)sin(2.0 * PI * NOTE_HZ * (double)t++ / 48000.0);
            float y = x * g_cur;
            double v = hpf6_step(z, x1, y);
            if (blk > settle / 2) {
                if (fabs(v) > pk) pk = fabs(v);
                if (fabs(y) > note) note = fabs(y);
            }
        }
        g_cur = g_end;
    }
    double rel = 20.0 * log10((pk + 1e-12) / (note + 1e-12));
    printf("  [B=%2d] %-28s %6.1f dB vs note (limit -110.0)\n", DSP_BLOCK_SIZE, "NAM k[] + dsp_gain_step", rel);
    CHECK(rel < -110.0, "NAM k[] glide clicked at %.1f dB vs note", rel);
}

int main(void) {
    printf("test_volume_smooth (DSP_BLOCK_SIZE=%d)\n", DSP_BLOCK_SIZE);
    CHECK(fx_v16_init(), "fx_v16_init failed");

    sweep_knob("AmpSim Twin Gain",     0, (fx_block_t){ 1, 1, { 16, 40, 64, 64 } }, 0, 15, -95.0);
    sweep_knob("AmpSim Twin Master",   0, (fx_block_t){ 1, 1, { 16, 40, 64, 64 } }, 1, 15, -95.0);
    sweep_knob_vs_still("AmpSim Plexi Master", 0, (fx_block_t){ 1, 6, { 64, 40, 64, 64 } }, 1, 15);
    sweep_knob("AmpSim Twin Level",    0, (fx_block_t){ 1, 1, { 16, 40, 64, 64 } }, 3, 15, -95.0);
    sweep_knob_vs_still("Hall Reverb Mix",    1, (fx_block_t){ 1, 0, { 64, 64, 64, 64 } }, 2, 15);
    sweep_knob_vs_still("Spring Reverb Mix",  1, (fx_block_t){ 1, 2, { 64, 64, 64, 64 } }, 2, 15);
    sweep_knob("Plate Reverb Mix",     1, (fx_block_t){ 1, 5, { 64, 64, 64, 64 } }, 2, 15, -95.0);
    sweep_knob("Drive TS808 Level",    2, (fx_block_t){ 1, 0, { 10, 64, 64,  0 } }, 2, 15, -95.0);
    sweep_knob("Drive2 RC Boost Vol",  3, (fx_block_t){ 1, 0, { 10, 64, 64, 64 } }, 2, 15, -95.0);
    sweep_knob_vs_still("Galactic Mix",       4, (fx_block_t){ 1, 0, { 64, 64,  0, 64 } }, 3, 15);
    sweep_knob("CyberCity Mix",        5, (fx_block_t){ 1, 0, { 64, 64,  0, 64 } }, 3, 15, -95.0);
    sweep_knob_vs_still("LoFi Delay Mix",     6, (fx_block_t){ 1, 0, { 20, 40, 10, 64 } }, 3, 15);
    sweep_knob_vs_still("LoFi Reverb Mix",    7, (fx_block_t){ 1, 0, { 64,  0,  0, 64 } }, 3, 15);
    check_eq10_level(15);
    check_two_stage_gain_slew(15);
    check_nam_k_glide_curve(15);

    if (g_failed) {
        printf("test_volume_smooth: %d check(s) FAILED\n", g_failed);
        return 1;
    }
    printf("test_volume_smooth: all passed\n");
    return 0;
}
