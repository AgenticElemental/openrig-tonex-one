/* Host unit tests for fw/namb_guard.h + real namb_reader.c (Stage A1).
 *   sh fw/tests/run_host_tests.sh */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "../namb_guard.h"
#include "../../deps/tone3000-embedded/namb/namb_reader.c"

static int g_fail;
#define CHECK(cond, what) do { if (!(cond)) { printf("FAIL %s:%d %s\n", __FILE__, __LINE__, what); g_fail = 1; } } while (0)

static void wr_u16(uint8_t *p, uint16_t v) {
    p[0] = (uint8_t)(v & 0xFFu);
    p[1] = (uint8_t)((v >> 8) & 0xFFu);
}

static void wr_u32(uint8_t *p, uint32_t v) {
    p[0] = (uint8_t)(v & 0xFFu);
    p[1] = (uint8_t)((v >> 8) & 0xFFu);
    p[2] = (uint8_t)((v >> 16) & 0xFFu);
    p[3] = (uint8_t)((v >> 24) & 0xFFu);
}

static void test_valid_a2lite_namb(void) {
    FILE *f = fopen("../../deps/tone3000-embedded/weights/a2lite.namb", "rb");
    CHECK(f != NULL, "open a2lite.namb");
    if (!f) return;
    fseek(f, 0, SEEK_END);
    long sz = ftell(f);
    fseek(f, 0, SEEK_SET);
    CHECK(sz > 80 && sz < 65536, "a2lite.namb size reasonable");
    uint8_t *buf = malloc((size_t)sz + 8u);
    CHECK(buf != NULL, "alloc buffer");
    if (!buf) { fclose(f); return; }
    size_t got = fread(buf, 1, (size_t)sz, f);
    fclose(f);
    CHECK(got == (size_t)sz, "read full a2lite.namb");

    namb_model_t m;
    CHECK(namb_header_bounds_ok(buf, got), "a2lite.namb header bounds ok");
    CHECK(namb_safe_parse(buf, got, &m) == NAMB_OK, "namb_safe_parse valid a2lite.namb");
    CHECK(namb_verify_crc(buf, got) == NAMB_OK, "namb_verify_crc valid");
    CHECK(namb_check_a2lite(&m) == NAMB_OK, "namb_check_a2lite valid");
    CHECK(m.weight_count == 1871u, "weight count 1871");

    /* Truncation boundaries */
    CHECK(namb_safe_parse(buf, 0u, &m) == NAMB_ERR_SIZE, "size 0 rejected");
    CHECK(namb_safe_parse(buf, 79u, &m) == NAMB_ERR_SIZE, "size 79 rejected");
    CHECK(namb_safe_parse(buf, got - 1u, &m) == NAMB_ERR_TRUNCATED, "truncated by 1 byte rejected");
    CHECK(!namb_header_bounds_ok(buf, got - 1u), "bounds helper catches truncation");

    /* Unaligned buffer */
    memmove(buf + 1, buf, got);
    CHECK(namb_safe_parse(buf + 1, got, &m) == NAMB_ERR_ALIGN, "unaligned buffer rejected");
    memmove(buf, buf + 1, got);

    /* CRC corruption */
    buf[got - 1u] ^= 0x01u;
    CHECK(namb_verify_crc(buf, got) == NAMB_ERR_CRC, "CRC mismatch caught");
    buf[got - 1u] ^= 0x01u;

    /* Invalid shape via wrong weight_count or condition DSP */
    buf[80u + 4u + 3u] = 1u; /* wn[3] has_condition_dsp = 1 */
    CHECK(namb_safe_parse(buf, got, &m) == NAMB_ERR_SHAPE, "has_condition_dsp != 0 rejected");

    free(buf);
}

static void test_overflow_and_header_guards(void) {
    uint8_t raw[256 + 4];
    /* Force 4-byte alignment */
    uint8_t *d = (uint8_t *)(((uintptr_t)raw + 3u) & ~(uintptr_t)3u);
    memset(d, 0, 256u);

    wr_u32(d + 0, NAMB_GUARD_MAGIC);
    wr_u16(d + 4, NAMB_GUARD_FORMAT_VERSION);
    wr_u32(d + 8, 200u);  /* total_size */
    wr_u32(d + 12, 128u); /* weights_off */
    /* 128 + 0x3FFFFFE2 * 4 = 0x100000008 -> wraps to 8 <= 200 in 32-bit arithmetic */
    wr_u32(d + 16, 0x3FFFFFE2u);
    d[80] = 3u; /* WaveNet */
    d[84] = 1u; /* in_channels */
    d[86] = 1u; /* num_layer_arrays */

    namb_model_t m;
    CHECK(!namb_header_bounds_ok(d, 200u), "32-bit wrap weight_count caught by bounds check");
    CHECK(namb_safe_parse(d, 200u, &m) == NAMB_ERR_RANGE, "namb_safe_parse rejects 32-bit wrap");
    CHECK(namb_parse(d, 200u, &m) == NAMB_ERR_RANGE, "namb_parse directly rejects 32-bit wrap");

    /* Unaligned weights_off */
    wr_u32(d + 12, 129u);
    wr_u32(d + 16, 1u);
    CHECK(namb_safe_parse(d, 200u, &m) == NAMB_ERR_ALIGN, "unaligned weights_off rejected");

    /* total_size < 80 */
    wr_u32(d + 8, 79u);
    CHECK(namb_safe_parse(d, 200u, &m) == NAMB_ERR_TRUNCATED, "total_size < 80 rejected");

    /* Invalid arch */
    wr_u32(d + 8, 200u);
    wr_u32(d + 12, 128u);
    wr_u32(d + 16, 1u);
    d[80] = 2u; /* not WaveNet */
    CHECK(namb_safe_parse(d, 200u, &m) == NAMB_ERR_ARCH, "non-WaveNet arch rejected");

    /* Invalid version and magic */
    wr_u16(d + 4, 2u);
    CHECK(namb_safe_parse(d, 200u, &m) == NAMB_ERR_VERSION, "bad version rejected");
    wr_u32(d + 0, 0xDEADBEEFu);
    CHECK(namb_safe_parse(d, 200u, &m) == NAMB_ERR_MAGIC, "bad magic rejected");
}

int main(void) {
    test_valid_a2lite_namb();
    test_overflow_and_header_guards();
    if (g_fail) {
        printf("test_namb_reader: FAILED\n");
        return 1;
    }
    printf("test_namb_reader: all passed\n");
    return 0;
}
