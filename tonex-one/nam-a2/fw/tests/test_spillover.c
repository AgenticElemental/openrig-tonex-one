/* Host unit tests for #100 Delay/Reverb spillover independent of destination slot positions:
 *   sh fw/tests/run_host_tests.sh
 * Covers:
 *   (a) Delay+Reverb preset -> preset with NO Delay/Reverb
 *   (b) Delay in slot X -> Delay in slot Y
 *   (c) 2 Delays -> 1 Delay
 *   (d) Trails OFF clears tails
 *   (e) Studio Plate Reverb -> Hall Reverb hands off to inst 1
 *   (f) Delay -> different model hands off to inst 1
 *   (g) 2 Reverbs / 2 Delays still assign inst 0 and inst 1.
 *   (h) Rapid A -> B -> C handoff evicts older A tail on inst 0 and keeps B on inst 1. */
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "../fx.c"
#include "../fx_plate.c"
#include "../fx_spring.c"
#include "../sw_keep.h"
#include "../spillover.h"

int g_ext_itcm = 0;
int sdram_ok(void) { return 1; }
int cold_code_ready(void) { return 1; }
void *sdram_alloc(size_t n) { return calloc(1, n); }
void comp_reset(comp_state_t *st) { memset(st, 0, sizeof *st); }
void acoustic_reset_slot(int slot_idx) { (void)slot_idx; }
void feedback_reset_slot(int slot_idx) { (void)slot_idx; }
void dyneq_reset_slot(int slot_idx) { (void)slot_idx; }

static int g_failed;
#define CHECK(cond, ...) do { if (!(cond)) { printf("  FAIL %s:%d ", __FILE__, __LINE__); printf(__VA_ARGS__); printf("\n"); g_failed = 1; } } while (0)

typedef struct {
    fx_block_t  fx[FX_NUM_BLOCKS];
    uint8_t     order[FX_NUM_BLOCKS];
    mtap_cfg_t  mtap;
} rig_t;

static fx_block_t g_last_dly[FX_TIME_INSTANCES];
static fx_block_t g_last_rev[FX_TIME_INSTANCES];
static uint8_t    g_inst_map[FX_NUM_BLOCKS];
static uint8_t    g_dly_pref;
static uint8_t    g_rev_pref;

static void setup_fx_mem(void) {
    for (int k = 0; k < FX_TIME_INSTANCES; k++) {
        free(g_dly_sdram_l[k]);
        free(g_dly_sdram_r[k]);
        free(g_rev[k].t);
        g_dly_sdram_l[k] = calloc(DELAY_SDRAM_SAMPLES, sizeof(fxs_t));
        g_dly_sdram_r[k] = calloc(DELAY_SDRAM_SAMPLES, sizeof(fxs_t));
        memset(&g_dly[k], 0, sizeof(g_dly[k]));
        memset(&g_rev[k], 0, sizeof(g_rev[k]));
        g_rev[k].t = calloc(1, sizeof(rev_tank_t));
        memset(&g_mtap[k], 0, sizeof(g_mtap[k]));
    }
    g_dly_sdram_ok = 1u;
    dly_layout_reset();
    fx_set_time_fx_level(1.0f);
    fx_set_tone_cfg(NULL);
    for (int k = 0; k < FX_TIME_INSTANCES; k++) {
        g_last_dly[k] = (fx_block_t){ 0, 2u, { 16u, 50u, 80u, 64u } };
        g_last_rev[k] = (fx_block_t){ 0, 0u, { 70u, 40u, 80u, 96u } };
    }
    g_dly_pref = 0u;
    g_rev_pref = 0u;
}

static void init_base_rig(rig_t *r) {
    memset(r, 0, sizeof(*r));
    for (int i = 0; i < FX_NUM_BLOCKS; i++) r->order[i] = (uint8_t)i;
    mtap_cfg_default(&r->mtap);
    /* Make every assignable slot non-time-FX by default (e.g. EQ/Drive/etc. bypassed). */
    r->fx[FX_DELAY].model  = (uint8_t)((FXCAT_DRIVE << 3) | 0u);
    r->fx[FX_REVERB].model = (uint8_t)((FXCAT_MOD2  << 3) | 0u);
}

static void run_block(const rig_t *r, uint8_t trails_en, float l[DSP_BLOCK_SIZE], float r_ch[DSP_BLOCK_SIZE]) {
    spillover_assign_time_fx(r->fx, &r->mtap, trails_en, g_last_dly,
                             g_dly_pref, g_rev_pref, g_inst_map);
    uint8_t dly_ran_mask = 0u, rev_ran_mask = 0u;
    for (int step = 0; step < FX_NUM_BLOCKS; step++) {
        uint8_t blk = r->order[step];
        if (blk >= FX_NUM_BLOCKS) continue;
        const fx_block_t *fb = &r->fx[blk];
        uint8_t cat = fx_effective_cat(blk, fb->model);
        uint8_t inst = g_inst_map[blk];
        if (cat != FXCAT_DELAY && cat != FXCAT_REVERB) continue;
        if (inst == TIME_INST_NONE) continue;
        if (fb->enabled) {
            if (cat == FXCAT_DELAY) {
                dly_ran_mask |= (uint8_t)(1u << inst);
                g_last_dly[inst] = *fb;
                fx_process_delay_trails(inst, l, r_ch, fb, 1);
            } else {
                rev_ran_mask |= (uint8_t)(1u << inst);
                g_last_rev[inst] = *fb;
                fx_process_reverb_trails(inst, l, r_ch, fb, 1);
            }
        }
        /* Bypassed Delay/Reverb trails drain post-chain in spillover_finish_tails() (#100). */
    }
    spillover_finish_tails(trails_en, dly_ran_mask, rev_ran_mask, l, r_ch, g_last_dly, g_last_rev);
}

static void switch_preset(const rig_t *next, uint8_t trails_en) {
    if (trails_en) {
        spillover_update_prefs(next->fx, trails_en, g_last_dly, g_last_rev,
                               &g_dly_pref, &g_rev_pref);
        spillover_assign_time_fx(next->fx, &next->mtap, trails_en, g_last_dly,
                                 g_dly_pref, g_rev_pref, g_inst_map);
        sw_keep_in_t in;
        memset(&in, 0, sizeof(in));
        for (uint8_t b = 0; b < FX_NUM_BLOCKS; b++) {
            uint8_t cat = fx_effective_cat(b, next->fx[b].model);
            int sidx = fx_slot_index(b);
            in.order[b]   = next->order[b];
            in.enabled[b] = next->fx[b].enabled;
            in.slot[b]    = (sidx >= 0) ? (uint8_t)sidx : SW_NO_SLOT;
            in.inst[b]    = (cat == FXCAT_PITCH) ? g_inst_map[b] : SW_NO_INST;
            in.kind[b]    = (cat == FXCAT_DELAY || cat == FXCAT_REVERB) ? SW_KIND_TIME : SW_KIND_PLAIN;
        }
        sw_keep_t k = sw_keep(&in);
        fx_reset_pre_time_keep(k.slots, (uint8_t)(k.rings >> 4));
    } else {
        for (int k = 0; k < FX_TIME_INSTANCES; k++) {
            memset(g_dly_sdram_l[k], 0, DELAY_SDRAM_SAMPLES * sizeof(fxs_t));
            memset(g_dly_sdram_r[k], 0, DELAY_SDRAM_SAMPLES * sizeof(fxs_t));
            memset(g_rev[k].t, 0, sizeof(rev_tank_t));
            rev_tank_t *t = g_rev[k].t;
            memset(&g_rev[k], 0, sizeof(g_rev[k]));
            g_rev[k].t = t;
        }
        dly_layout_reset();
        g_dly_pref = 0u;
        g_rev_pref = 0u;
        fx_reset_pre_time_state();
        spillover_assign_time_fx(next->fx, &next->mtap, trails_en, g_last_dly,
                                 g_dly_pref, g_rev_pref, g_inst_map);
    }
}

static void feed_burst(const rig_t *r, uint8_t trails_en, int blocks) {
    const int bpm = 48 / DSP_BLOCK_SIZE;
    for (int blk = 0; blk < blocks * bpm; blk++) {
        float l[DSP_BLOCK_SIZE], r_ch[DSP_BLOCK_SIZE];
        for (int i = 0; i < DSP_BLOCK_SIZE; i++) {
            float x = (blk < 25 * bpm) ? 0.35f * sinf(0.08f * (float)(blk * DSP_BLOCK_SIZE + i)) : 0.0f;
            l[i] = r_ch[i] = x;
        }
        run_block(r, trails_en, l, r_ch);
    }
}

static double run_silence_energy(const rig_t *r, uint8_t trails_en, int blocks, float *peak_out) {
    const int bpm = 48 / DSP_BLOCK_SIZE;
    double e = 0.0;
    float pk = 0.0f;
    for (int blk = 0; blk < blocks * bpm; blk++) {
        float l[DSP_BLOCK_SIZE], r_ch[DSP_BLOCK_SIZE];
        memset(l, 0, sizeof(l));
        memset(r_ch, 0, sizeof(r_ch));
        run_block(r, trails_en, l, r_ch);
        for (int i = 0; i < DSP_BLOCK_SIZE; i++) {
            float a = fabsf(l[i]);
            if (a > pk) pk = a;
            e += (double)l[i] * (double)l[i] + (double)r_ch[i] * (double)r_ch[i];
        }
    }
    if (peak_out) *peak_out = pk;
    return e;
}

static void test_a_delay_reverb_to_dry_preset(void) {
    printf("(a) Delay+Reverb preset -> preset with NO Delay/Reverb (trails ON)\n");
    setup_fx_mem();
    rig_t a, b;
    init_base_rig(&a);
    a.fx[FX_DELAY]  = (fx_block_t){ 1u, (uint8_t)((FXCAT_DELAY  << 3) | 2u), { 12u, 60u, 90u, 90u } };
    a.fx[FX_REVERB] = (fx_block_t){ 1u, (uint8_t)((FXCAT_REVERB << 3) | 0u), { 80u, 40u, 90u, 96u } };
    init_base_rig(&b); /* zero Delays and zero Reverbs */

    feed_burst(&a, 1u, 30);
    CHECK(fx_delay_has_tail(0) && fx_reverb_has_tail(0), "preset A built active Delay+Reverb tails");

    switch_preset(&b, 1u);
    CHECK(fx_delay_has_tail(0) && fx_reverb_has_tail(0), "switch to dry preset kept both tails");
    CHECK(g_dly[0].len >= DLY_MARGIN, "orphaned delay 0 buffer length kept (%u)", g_dly[0].len);

    float pk = 0.0f;
    double e = run_silence_energy(&b, 1u, 300, &pk);
    printf("  orphaned Delay+Reverb tail peak=%.4f energy=%.4f\n", pk, e);
    CHECK(pk > 0.01f && e > 0.01, "orphaned Delay+Reverb tails rang out cleanly");
}

static void test_b_delay_slot_x_to_slot_y(void) {
    printf("(b) Delay in slot X -> Delay in slot Y (trails ON)\n");
    setup_fx_mem();
    rig_t a, b_off, b_on;
    init_base_rig(&a);
    a.fx[FX_DELAY] = (fx_block_t){ 1u, (uint8_t)((FXCAT_DELAY << 3) | 2u), { 14u, 65u, 95u, 90u } };

    init_base_rig(&b_off);
    b_off.fx[FX_MOD] = (fx_block_t){ 0u, (uint8_t)((FXCAT_DELAY << 3) | 2u), { 40u, 20u, 40u, 64u } };

    feed_burst(&a, 1u, 30);
    CHECK(fx_delay_has_tail(0), "slot X built tail");
    switch_preset(&b_off, 1u);
    CHECK(fx_delay_has_tail(0), "slot X -> disabled slot Y kept tail");
    float pk = 0.0f;
    double e = run_silence_energy(&b_off, 1u, 250, &pk);
    printf("  slot X -> disabled slot Y tail peak=%.4f energy=%.4f\n", pk, e);
    CHECK(pk > 0.01f && e > 0.01, "outgoing slot X delay parameters rang out through inst 0");

    /* Also verify slot X -> enabled slot Y preserves ringing buffer without wiping */
    setup_fx_mem();
    init_base_rig(&b_on);
    b_on.fx[FX_MOD] = (fx_block_t){ 1u, (uint8_t)((FXCAT_DELAY << 3) | 2u), { 14u, 65u, 95u, 90u } };
    feed_burst(&a, 1u, 30);
    switch_preset(&b_on, 1u);
    CHECK(fx_delay_has_tail(0), "slot X -> enabled slot Y kept tail");
    e = run_silence_energy(&b_on, 1u, 250, &pk);
    printf("  slot X -> enabled slot Y tail peak=%.4f energy=%.4f\n", pk, e);
    CHECK(pk > 0.01f && e > 0.01, "slot X echoes continued into enabled slot Y");
}

static void test_c_two_delays_to_one_delay(void) {
    printf("(c) 2 Delays -> 1 Delay (orphaned 2nd delay tail rings out)\n");
    setup_fx_mem();
    rig_t a, b;
    init_base_rig(&a);
    /* In SLOT_BLOCKS order: FX_COMP is inst 0, FX_DELAY is inst 1. */
    a.fx[FX_COMP]  = (fx_block_t){ 1u, (uint8_t)((FXCAT_DELAY << 3) | 2u), { 8u,  10u, 20u, 90u } };
    a.fx[FX_DELAY] = (fx_block_t){ 1u, (uint8_t)((FXCAT_DELAY << 3) | 2u), { 20u, 70u, 110u, 100u } };
    init_base_rig(&b);
    b.fx[FX_DELAY] = (fx_block_t){ 1u, (uint8_t)((FXCAT_DELAY << 3) | 2u), { 8u,  0u,  0u,  90u } }; /* inst 0, mix=0 */

    feed_burst(&a, 1u, 40);
    CHECK(fx_delay_has_tail(0) && fx_delay_has_tail(1), "both delay instances have active tails");

    switch_preset(&b, 1u);
    CHECK(fx_delay_has_tail(1), "orphaned delay inst 1 tail survived switch");
    CHECK(g_dly[1].len >= DLY_MARGIN, "orphaned delay inst 1 buffer kept (%u)", g_dly[1].len);

    float pk = 0.0f;
    double e = run_silence_energy(&b, 1u, 300, &pk);
    printf("  orphaned 2nd delay tail (mix=0 on 1st delay) peak=%.4f energy=%.4f\n", pk, e);
    CHECK(pk > 0.01f && e > 0.01, "orphaned 2nd delay tail rang out cleanly");
}

static void test_d_trails_off_clears_tails(void) {
    printf("(d) Trails OFF clears tails completely\n");
    setup_fx_mem();
    rig_t a, b;
    init_base_rig(&a);
    a.fx[FX_DELAY]  = (fx_block_t){ 1u, (uint8_t)((FXCAT_DELAY  << 3) | 2u), { 14u, 70u, 100u, 90u } };
    a.fx[FX_REVERB] = (fx_block_t){ 1u, (uint8_t)((FXCAT_REVERB << 3) | 0u), { 80u, 40u, 90u,  96u } };
    init_base_rig(&b);

    feed_burst(&a, 1u, 30);
    CHECK(fx_delay_has_tail(0) && fx_reverb_has_tail(0), "tails active before switch");

    switch_preset(&b, 0u);
    CHECK(!fx_delay_has_tail(0) && !fx_reverb_has_tail(0), "trails OFF cleared delay and reverb tails");
    CHECK(g_dly[0].len == 0u, "trails OFF freed delay buffer");

    float pk = 0.0f;
    double e = run_silence_energy(&b, 0u, 100, &pk);
    CHECK(pk == 0.0f && e == 0.0, "silent output after Trails OFF switch (pk=%.6f)", pk);
}

static void test_e_reverb_model_handoff(void) {
    printf("(e) Studio Plate Reverb -> Hall Reverb hands off to inst 1 (trails ON)\n");
    setup_fx_mem();
    rig_t a, b;
    init_base_rig(&a);
    a.fx[FX_REVERB] = (fx_block_t){ 1u, (uint8_t)((FXCAT_REVERB << 3) | 1u), { 100u, 40u, 100u, 96u } }; /* Plate */
    init_base_rig(&b);
    b.fx[FX_REVERB] = (fx_block_t){ 1u, (uint8_t)((FXCAT_REVERB << 3) | 0u), { 60u,  50u, 0u,   96u } }; /* Hall, mix=0 */

    feed_burst(&a, 1u, 30);
    CHECK(fx_reverb_has_tail(0) && !fx_reverb_has_tail(1), "Plate built tail on inst 0 only");

    switch_preset(&b, 1u);
    CHECK(g_rev_pref == 1u && g_inst_map[FX_REVERB] == 1u,
          "Hall handed off to inst 1 (pref=%u, inst=%u)", g_rev_pref, g_inst_map[FX_REVERB]);
    CHECK(fx_reverb_has_tail(0), "Plate tail on inst 0 preserved");

    float pk = 0.0f;
    double e = run_silence_energy(&b, 1u, 300, &pk);
    printf("  orphaned Plate tail while Hall mix=0 on inst 1: peak=%.4f energy=%.4f\n", pk, e);
    CHECK(pk > 0.01f && e > 0.01, "Plate tail drained cleanly via spillover_finish_tails");
}

static void test_f_delay_model_handoff(void) {
    printf("(f) Delay -> different model hands off to inst 1 (trails ON)\n");
    setup_fx_mem();
    rig_t a, b;
    init_base_rig(&a);
    a.fx[FX_DELAY] = (fx_block_t){ 1u, (uint8_t)((FXCAT_DELAY << 3) | 2u), { 14u, 70u, 100u, 90u } }; /* Analog */
    init_base_rig(&b);
    b.fx[FX_DELAY] = (fx_block_t){ 1u, (uint8_t)((FXCAT_DELAY << 3) | 0u), { 10u, 20u, 0u,   90u } }; /* Digital, mix=0 */

    feed_burst(&a, 1u, 30);
    CHECK(fx_delay_has_tail(0) && !fx_delay_has_tail(1), "Delay A built tail on inst 0 only");

    switch_preset(&b, 1u);
    CHECK(g_dly_pref == 1u && g_inst_map[FX_DELAY] == 1u,
          "Delay B handed off to inst 1 (pref=%u, inst=%u)", g_dly_pref, g_inst_map[FX_DELAY]);
    CHECK(fx_delay_has_tail(0) && g_dly[0].len >= DLY_MARGIN,
          "Delay A buffer & tail on inst 0 preserved (%u)", g_dly[0].len);

    float pk = 0.0f;
    double e = run_silence_energy(&b, 1u, 300, &pk);
    printf("  orphaned Delay A tail while Delay B mix=0 on inst 1: peak=%.4f energy=%.4f\n", pk, e);
    CHECK(pk > 0.01f && e > 0.01, "Delay A tail drained cleanly via spillover_finish_tails");
}

static void test_g_dual_instances_assign_0_and_1(void) {
    printf("(g) 2 Reverbs / 2 Delays still assign inst 0 and inst 1\n");
    setup_fx_mem();
    rig_t r;
    init_base_rig(&r);
    g_dly_pref = 1u;
    g_rev_pref = 1u;
    r.fx[FX_COMP]   = (fx_block_t){ 1u, (uint8_t)((FXCAT_DELAY  << 3) | 1u), { 10u, 50u, 50u, 64u } };
    r.fx[FX_DELAY]  = (fx_block_t){ 1u, (uint8_t)((FXCAT_DELAY  << 3) | 2u), { 20u, 50u, 50u, 64u } };
    r.fx[FX_MOD]    = (fx_block_t){ 1u, (uint8_t)((FXCAT_REVERB << 3) | 0u), { 60u, 40u, 50u, 64u } };
    r.fx[FX_REVERB] = (fx_block_t){ 1u, (uint8_t)((FXCAT_REVERB << 3) | 1u), { 80u, 40u, 50u, 64u } };
    spillover_assign_time_fx(r.fx, &r.mtap, 1u, g_last_dly, g_dly_pref, g_rev_pref, g_inst_map);
    CHECK(g_inst_map[FX_COMP] == 0u && g_inst_map[FX_DELAY] == 1u, "2 Delays assigned 0 and 1");
    CHECK(g_inst_map[FX_MOD] == 0u && g_inst_map[FX_REVERB] == 1u, "2 Reverbs assigned 0 and 1");
}

static void test_h_rapid_abc_handoff(void) {
    printf("(h) Rapid A -> B -> C handoff keeps B on inst 1 and puts C on inst 0\n");
    setup_fx_mem();
    rig_t a, b, c;
    init_base_rig(&a);
    a.fx[FX_DELAY]  = (fx_block_t){ 1u, (uint8_t)((FXCAT_DELAY  << 3) | 2u), { 14u, 70u, 100u, 90u } }; /* Analog */
    a.fx[FX_REVERB] = (fx_block_t){ 1u, (uint8_t)((FXCAT_REVERB << 3) | 1u), { 100u, 40u, 100u, 96u } }; /* Plate */
    init_base_rig(&b);
    b.fx[FX_DELAY]  = (fx_block_t){ 1u, (uint8_t)((FXCAT_DELAY  << 3) | 0u), { 10u, 70u, 100u, 90u } }; /* Digital */
    b.fx[FX_REVERB] = (fx_block_t){ 1u, (uint8_t)((FXCAT_REVERB << 3) | 0u), { 90u, 40u, 100u, 96u } }; /* Hall */
    init_base_rig(&c);
    c.fx[FX_DELAY]  = (fx_block_t){ 1u, (uint8_t)((FXCAT_DELAY  << 3) | 1u), { 12u, 20u, 0u,   90u } }; /* Tape, mix=0 */
    c.fx[FX_REVERB] = (fx_block_t){ 1u, (uint8_t)((FXCAT_REVERB << 3) | 2u), { 60u, 50u, 0u,   96u } }; /* Room, mix=0 */

    feed_burst(&a, 1u, 30);
    CHECK(fx_delay_has_tail(0) && fx_reverb_has_tail(0), "Preset A built tails on inst 0");

    switch_preset(&b, 1u);
    CHECK(g_dly_pref == 1u && g_inst_map[FX_DELAY] == 1u, "Preset B delay assigned inst 1");
    CHECK(g_rev_pref == 1u && g_inst_map[FX_REVERB] == 1u, "Preset B reverb assigned inst 1");
    feed_burst(&b, 1u, 30);
    CHECK(fx_delay_has_tail(0) && fx_delay_has_tail(1), "both delay insts have tails before C");
    CHECK(fx_reverb_has_tail(0) && fx_reverb_has_tail(1), "both reverb insts have tails before C");

    switch_preset(&c, 1u);
    CHECK(g_dly_pref == 0u && g_inst_map[FX_DELAY] == 0u,
          "Preset C delay evicted older A on inst 0 (pref=%u, inst=%u)", g_dly_pref, g_inst_map[FX_DELAY]);
    CHECK(g_rev_pref == 0u && g_inst_map[FX_REVERB] == 0u,
          "Preset C reverb evicted older A on inst 0 (pref=%u, inst=%u)", g_rev_pref, g_inst_map[FX_REVERB]);
    CHECK(fx_delay_has_tail(1) && fx_reverb_has_tail(1), "Preset B tails stayed on inst 1");

    float pk = 0.0f;
    double e = run_silence_energy(&c, 1u, 300, &pk);
    printf("  Preset B tails on inst 1 while C mix=0 on inst 0: peak=%.4f energy=%.4f\n", pk, e);
    CHECK(pk > 0.01f && e > 0.01, "Preset B tails drained cleanly on inst 1");
}

static void test_i_bypassed_delay_before_closed_gate(void) {
    printf("(i) Bypassed Delay before active closed Noise Gate keeps tail post-gate (#100)\n");
    setup_fx_mem();
    rig_t a, b;
    init_base_rig(&a);
    a.fx[FX_DELAY] = (fx_block_t){ 1u, (uint8_t)((FXCAT_DELAY << 3) | 2u), { 14u, 70u, 100u, 90u } };
    init_base_rig(&b);
    b.fx[FX_DELAY] = (fx_block_t){ 0u, (uint8_t)((FXCAT_DELAY << 3) | 2u), { 40u, 20u, 40u, 64u } };
    /* Place FX_DELAY BEFORE FX_GATE in order. */
    b.order[0] = FX_DELAY;
    b.order[1] = FX_GATE;

    feed_burst(&a, 1u, 30);
    CHECK(fx_delay_has_tail(0), "preset A built active Delay tail");

    switch_preset(&b, 1u);
    CHECK(fx_delay_has_tail(0), "switch to bypassed Delay before gate kept tail");

    /* Simulate Preset B block execution: bypassed Delay runs before closed Noise Gate
     * (which zeros the buffer on silent guitar sidechain), then spillover_finish_tails()
     * drains post-gate at the end of the chain. */
    float pk = 0.0f;
    double e = 0.0;
    const int bpm = 48 / DSP_BLOCK_SIZE;
    for (int blk = 0; blk < 250 * bpm; blk++) {
        float l[DSP_BLOCK_SIZE], r_ch[DSP_BLOCK_SIZE];
        memset(l, 0, sizeof(l));
        memset(r_ch, 0, sizeof(r_ch));
        spillover_assign_time_fx(b.fx, &b.mtap, 1u, g_last_dly, g_dly_pref, g_rev_pref, g_inst_map);
        uint8_t dly_ran_mask = 0u, rev_ran_mask = 0u;
        for (int step = 0; step < FX_NUM_BLOCKS; step++) {
            uint8_t blk_id = b.order[step];
            const fx_block_t *fb = &b.fx[blk_id];
            uint8_t cat = fx_effective_cat(blk_id, fb->model);
            uint8_t inst = g_inst_map[blk_id];
            if (blk_id == FX_GATE) {
                /* Closed Noise Gate kills everything before it. */
                memset(l, 0, sizeof(l));
                memset(r_ch, 0, sizeof(r_ch));
                continue;
            }
            if ((cat == FXCAT_DELAY || cat == FXCAT_REVERB) && inst != TIME_INST_NONE && fb->enabled) {
                if (cat == FXCAT_DELAY) { dly_ran_mask |= (uint8_t)(1u << inst); fx_process_delay_trails(inst, l, r_ch, fb, 1); }
                else                    { rev_ran_mask |= (uint8_t)(1u << inst); fx_process_reverb_trails(inst, l, r_ch, fb, 1); }
            }
        }
        spillover_finish_tails(1u, dly_ran_mask, rev_ran_mask, l, r_ch, g_last_dly, g_last_rev);
        for (int i = 0; i < DSP_BLOCK_SIZE; i++) {
            float av = fabsf(l[i]);
            if (av > pk) pk = av;
            e += (double)l[i] * (double)l[i] + (double)r_ch[i] * (double)r_ch[i];
        }
    }
    printf("  post-gate bypassed Delay tail peak=%.4f energy=%.4f\n", pk, e);
    CHECK(pk > 0.01f && e > 0.01, "delay tail survived untouched after closed Noise Gate");
}

int main(void) {
    test_a_delay_reverb_to_dry_preset();
    test_b_delay_slot_x_to_slot_y();
    test_c_two_delays_to_one_delay();
    test_d_trails_off_clears_tails();
    test_e_reverb_model_handoff();
    test_f_delay_model_handoff();
    test_g_dual_instances_assign_0_and_1();
    test_h_rapid_abc_handoff();
    test_i_bypassed_delay_before_closed_gate();
    printf(g_failed ? "test_spillover: FAILED\n" : "test_spillover: all passed\n");
    return g_failed;
}
