#include <assert.h>
#include <stdio.h>
#include "../ik125_proto.h"

static void test_pct_cc_roundtrip(void) {
    for (int p = 0; p <= 100; p++) {
        uint8_t cc = ik125_param_cc_from_pct(p);
        assert(cc <= 127u);
        assert((int)ik125_param_pct_from_cc(cc) == p);
    }
    assert(ik125_param_cc_from_pct(-5) == 0u);
    assert(ik125_param_cc_from_pct(0) == 0u);
    assert(ik125_param_cc_from_pct(100) == 127u);
    assert(ik125_param_cc_from_pct(120) == 127u);
}

static void test_slow_single_detent_exact_1pct_and_reversible(void) {
    ik125_enc_accel_t acc = { 0u, 0, 0u };
    uint8_t cc = ik125_param_cc_from_pct(55);
    uint32_t t = 100u;

    for (int expected = 56; expected <= 65; expected++) {
        t += 15u; /* 150 ms between clicks -> slow precision */
        cc = ik125_param_step(cc, +1, t, &acc);
        assert((int)ik125_param_pct_from_cc(cc) == expected);
    }
    for (int expected = 64; expected >= 55; expected--) {
        t += 15u;
        cc = ik125_param_step(cc, -1, t, &acc);
        assert((int)ik125_param_pct_from_cc(cc) == expected);
    }
}

static void test_velocity_acceleration_and_reversal_precision(void) {
    ik125_enc_accel_t acc = { 0u, 0, 0u };
    uint8_t cc = ik125_param_cc_from_pct(50);

    /* First click is always 1% precision */
    cc = ik125_param_step(cc, +1, 100u, &acc);
    assert(ik125_param_pct_from_cc(cc) == 51u);

    /* Medium cadence (60 ms gap, same dir) -> +2% */
    cc = ik125_param_step(cc, +1, 106u, &acc);
    assert(ik125_param_pct_from_cc(cc) == 53u);

    /* Fast flick (20 ms gap, same dir) -> +5% */
    cc = ik125_param_step(cc, +1, 108u, &acc);
    assert(ik125_param_pct_from_cc(cc) == 58u);

    /* Immediate direction reversal (even 20 ms later!) drops back to 1% precision */
    cc = ik125_param_step(cc, -1, 110u, &acc);
    assert(ik125_param_pct_from_cc(cc) == 57u);
}

static void test_rail_clamping_and_zero_delta(void) {
    ik125_enc_accel_t acc = { 0u, 0, 0u };
    assert(ik125_param_step(0u, -1, 10u, &acc) == 0u);
    assert(ik125_param_step(127u, +1, 20u, &acc) == 127u);
    assert(ik125_param_step(64u, 0, 30u, &acc) == 64u);
}

int main(void) {
    test_pct_cc_roundtrip();
    test_slow_single_detent_exact_1pct_and_reversible();
    test_velocity_acceleration_and_reversal_precision();
    test_rail_clamping_and_zero_delta();
    printf("test_ik125_param_step: PASS\n");
    return 0;
}
