#include <assert.h>
#include <math.h>
#include <stdio.h>
#include <stdint.h>
#include "../exp_pedal.h"

static void run_ticks(exp_pedal_t *e, int plug, uint16_t tip, uint16_t ring, int n, int *emits, float *last_out) {
    for (int i = 0; i < n; i++) {
        float pos = -1.0f;
        if (exp_pedal_step(e, plug, tip, ring, 1u, &pos)) {
            if (emits) (*emits)++;
            if (last_out) *last_out = pos;
        }
    }
}

int main(void) {
    exp_pedal_t e;
    exp_pedal_init(&e);

    /* 1. Empty jack with floating drift up to ~2130 must never connect or emit. */
    int emits = 0;
    float out = -1.0f;
    run_ticks(&e, 0, 2130u, 2130u, 100, &emits, &out);
    assert(e.connected == 0u);
    assert(emits == 0);

    /* 2. TS mono plug / shorted switch (ring ~20) must never connect. */
    run_ticks(&e, 1, 10u, 20u, 100, &emits, &out);
    assert(e.connected == 0u);
    assert(emits == 0);

    /* 3. Open ring (ring ~4000) must never connect. */
    run_ticks(&e, 1, 500u, 4000u, 100, &emits, &out);
    assert(e.connected == 0u);
    assert(emits == 0);

    /* 4. Invalid tip (tip > ring + 160) must never connect. */
    run_ticks(&e, 1, 1800u, 1533u, 100, &emits, &out);
    assert(e.connected == 0u);
    assert(emits == 0);

    /* 5. Real 13 kOhm pedal (ring=1533, tip=3..1122): 300 ms debounce, zero jump on connect. */
    run_ticks(&e, 1, 560u, 1533u, 29, &emits, &out);
    assert(e.connected == 0u);
    assert(emits == 0);
    run_ticks(&e, 1, 560u, 1533u, 1, &emits, &out);
    assert(e.connected == 1u);
    assert(emits == 0);

    /* +/-2 ADC noise while resting must be suppressed by deadband. */
    for (int i = 0; i < 60; i++) {
        uint16_t tip = (uint16_t)(560 + ((i & 1) ? 2 : -2));
        uint16_t ring = (uint16_t)(1533 + ((i % 3 == 0) ? 1 : -1));
        run_ticks(&e, 1, tip, ring, 1, &emits, &out);
    }
    assert(emits == 0);

    /* Sweep heel -> toe -> heel: monotonic, exact 0.0 and 1.0 endpoints. */
    float prev = -1.0f;
    for (int tip = 560; tip >= 3; tip -= 20) {
        float pos = -1.0f;
        if (exp_pedal_step(&e, 1, (uint16_t)tip, 1533u, 1u, &pos)) {
            if (prev >= 0.0f) assert(pos <= prev + 1e-6f);
            prev = pos;
        }
    }
    run_ticks(&e, 1, 3u, 1533u, 40, &emits, &out);
    assert(out == 0.0f);

    prev = 0.0f;
    for (int tip = 3; tip <= 1122; tip += 20) {
        float pos = -1.0f;
        if (exp_pedal_step(&e, 1, (uint16_t)tip, 1533u, 1u, &pos)) {
            assert(pos >= prev - 1e-6f);
            prev = pos;
        }
    }
    run_ticks(&e, 1, 1122u, 1533u, 40, &emits, &out);
    assert(out == 1.0f);

    /* 6. Unplug resets immediately and resets max_ratio. */
    float unplug_out = -1.0f;
    assert(exp_pedal_step(&e, 0, 1122u, 1533u, 1u, &unplug_out) == 0);
    assert(e.connected == 0u);
    assert(fabsf(e.max_ratio - EXP_MAX_RATIO_DEFAULT) < 1e-6f);

    /* 7. High-travel 50 kOhm pedal (ring=2844, tip=10..2700) auto-widens max_ratio cleanly. */
    emits = 0;
    out = -1.0f;
    run_ticks(&e, 1, 10u, 2844u, 30, &emits, &out);
    assert(e.connected == 1u);
    assert(emits == 0);
    run_ticks(&e, 1, 1400u, 2844u, 30, &emits, &out);
    assert(emits > 0 && out > 0.4f && out < 0.9f);
    run_ticks(&e, 1, 10u, 2844u, 40, &emits, &out);
    assert(out == 0.0f);
    run_ticks(&e, 1, 2700u, 2844u, 60, &emits, &out);
    assert(out == 1.0f);
    assert(e.max_ratio > 0.90f && e.max_ratio <= EXP_MAX_RATIO_CEIL);

    /* 8. Unplug resets max_ratio so a lower-travel 10 kOhm pedal still reaches exact 1.0. */
    assert(exp_pedal_step(&e, 0, 0u, 0u, 1u, &unplug_out) == 0);
    emits = 0;
    out = -1.0f;
    run_ticks(&e, 1, 4u, 1280u, 30, &emits, &out);
    assert(e.connected == 1u);
    assert(emits == 0);
    run_ticks(&e, 1, 940u, 1280u, 60, &emits, &out);
    assert(emits > 0 && out == 1.0f);
    run_ticks(&e, 1, 4u, 1280u, 60, &emits, &out);
    assert(out == 0.0f);

    /* 9. Ring-loss hysteresis while plugged: 4 ticks keeps connected, 5th disconnects. */
    emits = 0;
    run_ticks(&e, 1, 10u, 100u, 4, &emits, &out);
    assert(e.connected == 1u);
    assert(emits == 0);
    run_ticks(&e, 1, 10u, 100u, 1, &emits, &out);
    assert(e.connected == 0u);
    assert(emits == 0);

    printf("test_exp_pedal: PASS\n");
    return 0;
}
