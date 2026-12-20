/* Host unit tests for Per-Preset Envelope / Level Trigger (fw/env_trig.c, v1.4.4). */
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "../env_trig.h"
#include "../env_trig.c"
#include "../preset_store.h"

_Static_assert(sizeof(env_trig_cfg_t) == ENV_TRIG_WIRE_LEN, "env_trig_cfg_t wire len");
_Static_assert(sizeof(preset_v2_t) == 2048u, "preset_v2_t must stay 2048 bytes");

static int g_fails = 0;
#define CHECK(cond, msg) do { \
    if (!(cond)) { fprintf(stderr, "FAIL: %s\n", msg); g_fails++; } \
} while (0)

static void run_tone(const env_trig_cfg_t *cfg, float amp, int ms, env_trig_out_t *out) {
    const int bpm = 48 / DSP_BLOCK_SIZE;
    float buf[DSP_BLOCK_SIZE];
    for (int blk = 0; blk < ms * bpm; blk++) {
        for (int i = 0; i < DSP_BLOCK_SIZE; i++) {
            int n = blk * DSP_BLOCK_SIZE + i;
            buf[i] = amp * sinf(2.0f * 3.14159265f * 220.0f * (float)n / 48000.0f);
        }
        env_trig_process_block(cfg, buf, out);
    }
}

static void test_disabled_default(void) {
    env_trig_reset();
    env_trig_cfg_t c = { 0 };
    env_trig_out_t o;
    run_tone(&c, 0.8f, 20, &o);
    CHECK(o.enabled == 0u, "disabled: enabled == 0");
    CHECK(o.active == 0u, "disabled: active == 0");
    CHECK(env_trig_take_meter_cc() == 0u, "disabled: meter == 0");
    printf("  disabled default: OK\n");
}

static void test_sanitize(void) {
    env_trig_cfg_t c;
    memset(&c, 0xFF, sizeof(c));
    env_trig_sanitize(&c);
    CHECK((c.flags & 0xF0u) == 0u, "sanitize flags masked & 0x0F");
    CHECK(c.target_kind == 0u, "sanitize invalid target_kind -> 0");
    CHECK(c.target_blk == 0u, "sanitize invalid target_blk -> 0");
    CHECK(c.target_param <= 3u, "sanitize target_param <= 3");
    CHECK(c.thresh_cc <= 127u && c.sens_cc <= 127u && c.attack_cc <= 127u &&
          c.release_cc <= 127u && c.min_cc <= 127u && c.max_cc <= 127u,
          "sanitize 7-bit CCs");
    CHECK(c.rsv == 0u, "sanitize rsv == 0");
    printf("  sanitize: OK\n");
}

static void test_momentary_block_enable(void) {
    env_trig_reset();
    env_trig_cfg_t c = {
        .flags = ENV_FLAG_ENABLED,
        .target_kind = ENV_TGT_BLOCK_ENABLE,
        .target_blk = FX_DRIVE,
        .target_param = 0u,
        .thresh_cc = 85u, /* ~ -20 dBFS (0.10) */
        .sens_cc = 25u,   /* ~ 98 ms hold */
        .attack_cc = 0u,  /* 1 ms */
        .release_cc = 0u, /* 20 ms */
        .min_cc = 0u,
        .max_cc = 127u,
        .rsv = 0u
    };
    env_trig_out_t o;
    /* Loud hit opens smoothly. */
    run_tone(&c, 0.5f, 30, &o);
    CHECK(o.enabled == 1u && o.active == 1u, "momentary: opened on loud hit");
    CHECK(o.gate_env[DSP_BLOCK_SIZE - 1] > 0.99f, "momentary: converged to 1.0");
    CHECK(env_trig_take_meter_cc() >= 120u, "momentary: meter near 127");

    /* Drop inside 4 dB hysteresis band (-22 dBFS ~ 0.08): stays open! */
    run_tone(&c, 0.08f, 150, &o);
    CHECK(o.gate_env[DSP_BLOCK_SIZE - 1] > 0.99f, "momentary: holds open inside hysteresis band");

    /* Drop far below thresh - 4 dB: holds briefly, then closes smoothly. */
    run_tone(&c, 0.0f, 300, &o);
    CHECK(o.active == 0u && o.gate_env[DSP_BLOCK_SIZE - 1] == 0.0f, "momentary: closed cleanly");

    /* Invert mode: quiet -> 1.0, loud -> 0.0. */
    env_trig_reset();
    c.flags = ENV_FLAG_ENABLED | ENV_FLAG_INVERT;
    run_tone(&c, 0.0f, 20, &o);
    CHECK(o.gate_env[DSP_BLOCK_SIZE - 1] == 1.0f, "momentary invert: quiet -> 1.0");
    run_tone(&c, 0.5f, 40, &o);
    CHECK(o.gate_env[DSP_BLOCK_SIZE - 1] == 0.0f, "momentary invert: loud -> 0.0");
    printf("  momentary block_enable (+hysteresis +invert): OK\n");
}

static void test_latch_block_enable(void) {
    env_trig_reset();
    env_trig_cfg_t c = {
        .flags = ENV_FLAG_ENABLED | ENV_FLAG_LATCH,
        .target_kind = ENV_TGT_BLOCK_ENABLE,
        .target_blk = FX_DELAY,
        .thresh_cc = 85u, /* ~ -20 dBFS */
        .attack_cc = 0u,
        .release_cc = 0u
    };
    env_trig_out_t o;
    /* 1st hit -> latches ON (1). */
    run_tone(&c, 0.5f, 25, &o);
    CHECK(o.gate_env[DSP_BLOCK_SIZE - 1] > 0.99f, "latch: 1st hit turns ON");

    /* Rapid quiet (< 60 ms) + 2nd hit must NOT double-flip. */
    run_tone(&c, 0.0f, 20, &o);
    run_tone(&c, 0.5f, 25, &o);
    CHECK(o.gate_env[DSP_BLOCK_SIZE - 1] > 0.99f, "latch: rapid hit inside 60 ms debounce stays ON");

    /* Quiet > 60 ms re-arms (note: env decay time lets env drop below -26 dBFS first). */
    run_tone(&c, 0.0f, 180, &o);
    CHECK(o.gate_env[DSP_BLOCK_SIZE - 1] > 0.99f, "latch: stays ON while quiet");

    /* 2nd hit -> latches OFF (0). */
    run_tone(&c, 0.5f, 40, &o);
    CHECK(o.gate_env[DSP_BLOCK_SIZE - 1] < 0.25f, "latch: 2nd hit turns OFF");

    env_trig_reset();
    run_tone(&c, 0.0f, 10, &o);
    CHECK(o.active == 0u && o.gate_env[DSP_BLOCK_SIZE - 1] == 0.0f, "reset clears latch state");
    printf("  latch block_enable (+60 ms debounce +reset): OK\n");
}

static void test_param_and_split(void) {
    env_trig_reset();
    env_trig_cfg_t c = {
        .flags = ENV_FLAG_ENABLED,
        .target_kind = ENV_TGT_BLOCK_PARAM,
        .target_blk = FX_MOD,
        .target_param = 2u,
        .thresh_cc = 64u, /* ~ -30 dBFS */
        .sens_cc = 32u,   /* ~ 13.6 dB range */
        .attack_cc = 0u,
        .release_cc = 0u,
        .min_cc = 20u,
        .max_cc = 100u
    };
    env_trig_out_t o;
    run_tone(&c, 0.0f, 20, &o);
    CHECK(o.mod_cc == 20u, "param: quiet -> min_cc (20)");
    run_tone(&c, 0.6f, 40, &o);
    CHECK(o.mod_cc >= 99u && o.mod_cc <= 100u, "param: loud -> max_cc (100)");
    CHECK(env_trig_take_meter_cc() >= 120u, "param: meter near 127");

    /* Reversed range (min > max) + split blend. */
    env_trig_reset();
    c.target_kind = ENV_TGT_SPLIT_BLEND;
    c.min_cc = 120u;
    c.max_cc = 10u;
    run_tone(&c, 0.0f, 20, &o);
    CHECK(o.mod_cc == 120u, "split reversed: quiet -> min_cc (120)");
    run_tone(&c, 0.6f, 40, &o);
    CHECK(o.mod_cc <= 11u && o.mod_cc >= 10u, "split reversed: loud -> max_cc (10)");

    /* Invert flips endpoints. */
    env_trig_reset();
    c.flags = ENV_FLAG_ENABLED | ENV_FLAG_INVERT;
    run_tone(&c, 0.0f, 20, &o);
    CHECK(o.mod_cc == 10u, "split reversed+invert: quiet -> 10");
    run_tone(&c, 0.6f, 40, &o);
    CHECK(o.mod_cc >= 119u && o.mod_cc <= 120u, "split reversed+invert: loud -> 120");
    printf("  param & split_blend (+reversed +invert): OK\n");
}

static void test_slow_attack_snaps_to_one(void) {
    env_trig_reset();
    env_trig_cfg_t c = {
        .flags = ENV_FLAG_ENABLED,
        .target_kind = ENV_TGT_BLOCK_ENABLE,
        .target_blk = FX_DRIVE,
        .thresh_cc = 64u,
        .sens_cc = 0u,
        .attack_cc = 127u, /* slowest 250 ms attack */
        .release_cc = 0u,
        .min_cc = 0u,
        .max_cc = 127u
    };
    env_trig_out_t o;
    run_tone(&c, 0.8f, 3000, &o);
    CHECK(o.gate_env[DSP_BLOCK_SIZE - 1] == 1.0f, "slow 250 ms attack snaps cleanly to exact 1.0f");

    env_trig_reset();
    c.target_kind = ENV_TGT_SPLIT_BLEND;
    run_tone(&c, 0.8f, 3000, &o);
    CHECK(o.mod_env[DSP_BLOCK_SIZE - 1] == 127.0f && o.mod_val_f == 127.0f,
          "slow 250 ms attack snaps mod_env cleanly to exact 127.0f");
    printf("  slow 250 ms attack endpoint snap: OK\n");
}

int main(void) {
    printf("test_env_trig (DSP_BLOCK_SIZE=%d)\n", DSP_BLOCK_SIZE);
    test_disabled_default();
    test_sanitize();
    test_momentary_block_enable();
    test_latch_block_enable();
    test_param_and_split();
    test_slow_attack_snaps_to_one();
    if (g_fails) {
        fprintf(stderr, "test_env_trig: %d FAILURES\n", g_fails);
        return 1;
    }
    printf("test_env_trig: ALL PASSED\n");
    return 0;
}
