/* Host unit tests for the TONEX Pedal start-up text (fw/ik125_proto.h).
 * Built & run via: sh fw/tests/run_host_tests.sh */
#include <assert.h>
#include <stdio.h>
#include <string.h>
#include "../ik125_proto.h"

static const uint8_t k_released[IK125_NUM_BTNS] = { 1u, 1u, 1u, 1u, 1u, 1u };

static void test_runs_out_once(void) {
    uint8_t left = IK125_BOOT_TEXT_TICKS;
    unsigned ticks = 0u;
    while ((left = ik125_boot_text_step(left, k_released, 0)) > 0u) ticks++;
    assert(ticks + 1u == IK125_BOOT_TEXT_TICKS);
    for (int i = 0; i < 1000; i++) assert((left = ik125_boot_text_step(left, k_released, 0)) == 0u);
}

static void test_any_button_ends_it(void) {
    for (unsigned b = 0u; b < IK125_NUM_BTNS; b++) {
        uint8_t btns[IK125_NUM_BTNS];
        memcpy(btns, k_released, sizeof(btns));
        btns[b] = 0u;
        uint8_t left = ik125_boot_text_step(IK125_BOOT_TEXT_TICKS, btns, 0);
        assert(left == 0u);
        assert(ik125_boot_text_step(left, k_released, 0) == 0u); /* releasing it does not bring the text back */
    }
}

static void test_tuner_or_readout_ends_it(void) {
    assert(ik125_boot_text_step(IK125_BOOT_TEXT_TICKS, k_released, 1) == 0u);
}

_Static_assert(sizeof(IK125_BOOT_TEXT) - 1u <= 8u,
               "IK125_BOOT_TEXT must fit without scrolling");

int main(void) {
    test_runs_out_once();
    test_any_button_ends_it();
    test_tuner_or_readout_ends_it();
    printf("test_ik125_boot_text: OK\n");
    return 0;
}
