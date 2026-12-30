/* Host unit tests for vol_split.h (issue #171):
 *   sh fw/tests/run_host_tests.sh
 * Toggling a nonlinear block placed after Delay/Reverb must not flip the
 * pre/post preset volume split while a Delay/Reverb tank still holds audio
 * recorded at the previous gain. */
#include <math.h>
#include <stdio.h>
#include <string.h>

#include "../vol_split.h"

#define VOL_POST_GAIN 2.0f

static int g_failed;
#define CHECK(cond) do { if (!(cond)) { printf("  FAIL %s:%d  %s\n", __FILE__, __LINE__, #cond); g_failed = 1; } } while (0)

static void init_default_chain(fx_block_t fx[FX_NUM_BLOCKS], uint8_t ord[FX_NUM_BLOCKS], uint8_t lanes[FX_NUM_BLOCKS]) {
    static const uint8_t DEF_ORDER[FX_NUM_BLOCKS] = {
        FX_GATE, FX_COMP, FX_PITCH, FX_FILTER, FX_DRIVE, FX_NAM2, FX_NAM1,
        FX_CAB1, FX_CAB2, FX_EQ, FX_MOD, FX_MOD2, FX_DELAY, FX_REVERB
    };
    memset(fx, 0, sizeof(fx_block_t) * FX_NUM_BLOCKS);
    memcpy(ord, DEF_ORDER, FX_NUM_BLOCKS);
    lanes[FX_GATE]   = LANE_PRE;
    lanes[FX_COMP]   = LANE_PRE;
    lanes[FX_PITCH]  = LANE_PRE;
    lanes[FX_FILTER] = LANE_PRE;
    lanes[FX_DRIVE]  = LANE_PRE;
    lanes[FX_NAM1]   = LANE_A;
    lanes[FX_CAB1]   = LANE_A;
    lanes[FX_EQ]     = LANE_A;
    lanes[FX_NAM2]   = LANE_B;
    lanes[FX_CAB2]   = LANE_B;
    lanes[FX_MOD]    = LANE_POST;
    lanes[FX_MOD2]   = LANE_POST;
    lanes[FX_DELAY]  = LANE_POST;
    lanes[FX_REVERB] = LANE_POST;
}

static void move_to_end(uint8_t ord[FX_NUM_BLOCKS], uint8_t blk) {
    int pos = -1;
    for (int i = 0; i < FX_NUM_BLOCKS; i++) {
        if (ord[i] == blk) { pos = i; break; }
    }
    if (pos < 0) return;
    for (int i = pos; i < FX_NUM_BLOCKS - 1; i++) ord[i] = ord[i + 1];
    ord[FX_NUM_BLOCKS - 1] = blk;
}

static void test_default_serial_chain(void) {
    printf("default serial chain stays pre-time regardless of enables\n");
    fx_block_t fx[FX_NUM_BLOCKS];
    uint8_t ord[FX_NUM_BLOCKS], lanes[FX_NUM_BLOCKS];
    init_default_chain(fx, ord, lanes);
    fx[FX_DRIVE].model = (uint8_t)((FXCAT_DRIVE2 << 3) | FXDRV2_TAPE);

    CHECK(volume_before_time_fx(fx, ord, lanes, 0u, 0) == 1);
    fx[FX_NAM1].enabled = 1u;
    fx[FX_DRIVE].enabled = 1u;
    fx[FX_COMP].enabled = 1u;
    fx[FX_DELAY].enabled = 1u;
    fx[FX_REVERB].enabled = 1u;
    CHECK(volume_before_time_fx(fx, ord, lanes, 0u, 0) == 1);
    fx[FX_DELAY].enabled = 0u;
    fx[FX_REVERB].enabled = 0u;
    CHECK(volume_before_time_fx(fx, ord, lanes, 0u, 0) == 1);
}

static void test_post_reverb_nonlinear_invariant(void) {
    printf("post-Reverb nonlinear blocks stay output-side both ON and OFF\n");
    const uint8_t nonlinear_blks[3] = { FX_DRIVE, FX_COMP, FX_FILTER };
    const uint8_t nonlinear_models[3] = {
        (uint8_t)((FXCAT_DRIVE2 << 3) | FXDRV2_TAPE),
        (uint8_t)((FXCAT_DRIVE << 3) | 0u),
        (uint8_t)((FXCAT_COMP << 3) | 0u)
    };
    for (int k = 0; k < 3; k++) {
        fx_block_t fx[FX_NUM_BLOCKS];
        uint8_t ord[FX_NUM_BLOCKS], lanes[FX_NUM_BLOCKS];
        init_default_chain(fx, ord, lanes);
        uint8_t blk = nonlinear_blks[k];
        fx[blk].model = nonlinear_models[k];
        fx[FX_REVERB].enabled = 1u;
        move_to_end(ord, blk);

        fx[blk].enabled = 1u;
        int on_val = volume_before_time_fx(fx, ord, lanes, 0u, 1);
        fx[blk].enabled = 0u;
        int off_val = volume_before_time_fx(fx, ord, lanes, 0u, 1);
        fx[blk].enabled = 1u;
        int on_again = volume_before_time_fx(fx, ord, lanes, 0u, 1);
        CHECK(on_val == 0);
        CHECK(off_val == 0);
        CHECK(on_again == 0);
    }
}

static void test_post_reverb_linear_stays_pre(void) {
    printf("post-Reverb linear blocks stay pre-time both ON and OFF\n");
    const uint8_t linear_blks[5] = { FX_EQ, FX_MOD, FX_MOD2, FX_CAB1, FX_CAB2 };
    for (int k = 0; k < 5; k++) {
        fx_block_t fx[FX_NUM_BLOCKS];
        uint8_t ord[FX_NUM_BLOCKS], lanes[FX_NUM_BLOCKS];
        init_default_chain(fx, ord, lanes);
        uint8_t blk = linear_blks[k];
        fx[FX_REVERB].enabled = 1u;
        move_to_end(ord, blk);

        fx[blk].enabled = 0u;
        CHECK(volume_before_time_fx(fx, ord, lanes, 0u, 0) == 1);
        fx[blk].enabled = 1u;
        CHECK(volume_before_time_fx(fx, ord, lanes, 0u, 0) == 1);
    }
}

static void test_split_mode_post_lane(void) {
    printf("split mode LANE_POST Tape Cassette stays output-side ON and OFF\n");
    fx_block_t fx[FX_NUM_BLOCKS];
    uint8_t ord[FX_NUM_BLOCKS], lanes[FX_NUM_BLOCKS];
    init_default_chain(fx, ord, lanes);
    fx[FX_REVERB].enabled = 1u;
    CHECK(volume_before_time_fx(fx, ord, lanes, 1u, 0) == 1);

    fx[FX_DRIVE].model = (uint8_t)((FXCAT_DRIVE2 << 3) | FXDRV2_TAPE);
    lanes[FX_DRIVE] = LANE_POST;
    move_to_end(ord, FX_DRIVE);

    fx[FX_DRIVE].enabled = 1u;
    CHECK(volume_before_time_fx(fx, ord, lanes, 1u, 1) == 0);
    fx[FX_DRIVE].enabled = 0u;
    CHECK(volume_before_time_fx(fx, ord, lanes, 1u, 1) == 0);
    fx[FX_DRIVE].enabled = 1u;
    CHECK(volume_before_time_fx(fx, ord, lanes, 1u, 1) == 0);
}

static void test_dry_preset_follows_has_tail(void) {
    printf("dry chain without Delay/Reverb follows has_tail\n");
    fx_block_t fx[FX_NUM_BLOCKS];
    uint8_t ord[FX_NUM_BLOCKS], lanes[FX_NUM_BLOCKS];
    init_default_chain(fx, ord, lanes);
    fx[FX_DELAY].model = (uint8_t)((FXCAT_EQ << 3) | 0u);
    fx[FX_REVERB].model = (uint8_t)((FXCAT_MOD << 3) | 0u);
    CHECK(volume_before_time_fx(fx, ord, lanes, 0u, 0) == 0);
    CHECK(volume_before_time_fx(fx, ord, lanes, 0u, 1) == 1);
    fx[FX_DRIVE].enabled = 1u;
    CHECK(volume_before_time_fx(fx, ord, lanes, 0u, 0) == 0);
    CHECK(volume_before_time_fx(fx, ord, lanes, 0u, 1) == 1);
}

static void test_post_reverb_toggle_no_tank_jump(void) {
    printf("toggling post-Reverb Tape Cassette produces zero tank output jump\n");
    fx_block_t fx[FX_NUM_BLOCKS];
    uint8_t ord[FX_NUM_BLOCKS], lanes[FX_NUM_BLOCKS];
    init_default_chain(fx, ord, lanes);
    fx[FX_REVERB].enabled = 1u;
    fx[FX_DRIVE].model = (uint8_t)((FXCAT_DRIVE2 << 3) | FXDRV2_TAPE);
    fx[FX_DRIVE].enabled = 1u;
    move_to_end(ord, FX_DRIVE);

    const float og = 0.5f;
    const float noise_in = 0.01f;
    const float pole = 0.999f;
    float tank = 0.0f;
    float sp_s = volume_before_time_fx(fx, ord, lanes, 0u, 1) ? 1.0f : 0.0f;
    float steady_out = 0.0f;
    float max_delta = 0.0f;

    for (int i = 0; i < 20000; i++) {
        if (i == 10000) fx[FX_DRIVE].enabled = 0u;
        if (i == 15000) fx[FX_DRIVE].enabled = 1u;
        float split_tgt = volume_before_time_fx(fx, ord, lanes, 0u, 1) ? 1.0f : 0.0f;
        sp_s += 0.002f * (split_tgt - sp_s);
        float pre = 1.0f + sp_s * (og * (1.0f / VOL_POST_GAIN) - 1.0f);
        float post = (pre > 1e-6f) ? (og / pre) : VOL_POST_GAIN;
        tank = tank * pole + (noise_in * pre) * (1.0f - pole);
        float out = tank * post;
        if (i < 10000) {
            CHECK(fabsf(pre - 1.0f) < 1e-6f);
            CHECK(fabsf(post - og) < 1e-6f);
            if (i == 9999) steady_out = out;
        } else {
            CHECK(fabsf(pre - 1.0f) < 1e-6f);
            CHECK(fabsf(post - og) < 1e-6f);
            float d = fabsf(out - steady_out);
            if (d > max_delta) max_delta = d;
        }
    }
    CHECK(max_delta < 1e-6f);
}

static void test_duplicate_ord_bounds_safe(void) {
    printf("malformed duplicate chain order stays within FX_NUM_BLOCKS\n");
    uint8_t ord[FX_NUM_BLOCKS], lanes[FX_NUM_BLOCKS], seq[FX_NUM_BLOCKS];
    for (int i = 0; i < FX_NUM_BLOCKS; i++) {
        ord[i] = FX_DRIVE;
        lanes[i] = LANE_PRE;
    }
    int n = chain_run_order(seq, ord, lanes, 0u);
    CHECK(n == FX_NUM_BLOCKS);
    n = chain_run_order(seq, ord, lanes, 1u);
    CHECK(n == FX_NUM_BLOCKS);
}

int main(void) {
    test_default_serial_chain();
    test_post_reverb_nonlinear_invariant();
    test_post_reverb_linear_stays_pre();
    test_split_mode_post_lane();
    test_dry_preset_follows_has_tail();
    test_post_reverb_toggle_no_tank_jump();
    test_duplicate_ord_bounds_safe();
    printf(g_failed ? "test_vol_split: FAILED\n" : "test_vol_split: all passed\n");
    return g_failed;
}
