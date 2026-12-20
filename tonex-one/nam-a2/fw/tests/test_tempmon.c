#define HOST_TEST
#include "../tempmon.c"
#include <assert.h>
#include <stdio.h>

static uint32_t fuse(uint32_t room, uint32_t hot, uint32_t degrees) {
    return (room << 20) | (hot << 8) | degrees;
}

int main(void) {
    uint32_t a = fuse(1800u, 1000u, 105u);
    uint32_t b = fuse(1800u, 1000u, 125u);
    assert(tempmon_raw_to_c(1800u, a) == 25u);
    assert(tempmon_raw_to_c(1000u, a) == 105u);
    assert(tempmon_raw_to_c(1000u, b) == 125u);
    assert(tempmon_raw_to_c(1400u, a) == 65u);
    assert(tempmon_raw_to_c(1400u, b) == 75u);
    /* Half-degree deltas round away from zero. */
    assert(tempmon_raw_to_c(1004u, a) == 105u);
    assert(tempmon_raw_to_c(1005u, a) == 104u);
    assert(tempmon_raw_to_c(996u, a) == 105u);
    assert(tempmon_raw_to_c(995u, a) == 106u);
    assert(tempmon_raw_to_c(2200u, a) == 0u);
    assert(tempmon_raw_to_c(900u, b) == 126u);
    assert(tempmon_raw_to_c(1000u, fuse(1800u, 1000u, 150u)) == 126u);

    assert(TEMPMON_UNAVAILABLE == 127u);
    assert(tempmon_raw_to_c(1000u, fuse(1000u, 1000u, 105u)) == TEMPMON_UNAVAILABLE);
    assert(tempmon_raw_to_c(1000u, fuse(999u, 1000u, 105u)) == TEMPMON_UNAVAILABLE);
    assert(tempmon_raw_to_c(1000u, fuse(1800u, 1000u, 25u)) == TEMPMON_UNAVAILABLE);
    assert(tempmon_raw_to_c(1000u, fuse(1800u, 1000u, 151u)) == TEMPMON_UNAVAILABLE);
    assert(tempmon_raw_to_c(0u, a) == TEMPMON_UNAVAILABLE);
    assert(tempmon_raw_to_c(0xFFFu, a) == TEMPMON_UNAVAILABLE);
    assert(tempmon_raw_to_c(0x1000u, a) == TEMPMON_UNAVAILABLE);
    puts("test_tempmon: OK");
    return 0;
}
