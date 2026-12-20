/* Host unit test for fw/knob_pickup.h (v1.4.6 #202: soft parameter takeover & ik125 labels). */
#include <stdio.h>
#include <string.h>
#include "../knob_pickup.h"

static int g_checks = 0;
static int g_fails  = 0;

#define CHECK(cond, msg) do { \
    g_checks++; \
    if (!(cond)) { \
        fprintf(stderr, "FAIL [%s:%d]: %s\n", __FILE__, __LINE__, msg); \
        g_fails++; \
    } \
} while (0)

static int has_forbidden_glyph(const char *s) {
    for (int i = 0; s[i] != '\0'; i++) {
        char c = s[i];
        if (c == '<' || c == '>' || c == '=' || c == '#' ||
            c == '\\' || c == '\'' || c == '"' || c == '&' || c == '^') {
            return 1;
        }
    }
    return 0;
}

static void test_jump_and_relative(void) {
    knob_pickup_slot_t s = { 0, 0.0f };
    CHECK(knob_pickup_step(&s, 0, 0.1f, 0.9f, 0.2f) == KNOB_PICKUP_APPLY, "jump mode always applies");
    CHECK(s.latched == 1u, "jump mode latches");

    s.latched = 0u;
    CHECK(knob_pickup_step(&s, 1, 0.1f, 0.9f, -1.0f) == KNOB_PICKUP_APPLY, "relative target < 0 always applies");
    CHECK(s.latched == 1u, "relative target latches");
}

static void test_direction_and_tolerance(void) {
    knob_pickup_slot_t s = { 0, 0.0f };
    CHECK(knob_pickup_step(&s, 1, 0.1f, 0.2f, 0.5f) == KNOB_PICKUP_TURN_UP, "below target -> TURN_UP");
    CHECK(s.latched == 0u, "TURN_UP does not latch");
    CHECK(knob_pickup_step(&s, 1, 0.9f, 0.8f, 0.5f) == KNOB_PICKUP_TURN_DOWN, "above target -> TURN_DOWN");
    CHECK(s.latched == 0u, "TURN_DOWN does not latch");

    /* Within tolerance (+-0.025) */
    CHECK(knob_pickup_step(&s, 1, 0.40f, 0.48f, 0.50f) == KNOB_PICKUP_CAUGHT, "within tol catches");
    CHECK(s.latched == 1u, "caught latches");
}

static void test_fast_crossing_and_endpoints(void) {
    knob_pickup_slot_t s = { 0, 0.0f };
    CHECK(knob_pickup_step(&s, 1, 0.1f, 0.9f, 0.5f) == KNOB_PICKUP_CAUGHT, "fast upward crossing catches");
    s.latched = 0u;
    CHECK(knob_pickup_step(&s, 1, 0.9f, 0.1f, 0.5f) == KNOB_PICKUP_CAUGHT, "fast downward crossing catches");
    s.latched = 0u;
    CHECK(knob_pickup_step(&s, 1, 0.2f, 0.0f, 0.0f) == KNOB_PICKUP_CAUGHT, "endpoint 0.0 catches");
    s.latched = 0u;
    CHECK(knob_pickup_step(&s, 1, 0.8f, 1.0f, 1.0f) == KNOB_PICKUP_CAUGHT, "endpoint 1.0 catches");
}

static void test_cc_quantization_and_external_edit(void) {
    knob_pickup_slot_t s = { 1, 0.5f };
    /* Commit a CC-quantized value (diff <= 1/127 ~= 0.0079 < 0.025) */
    float applied_cc = 64.0f / 127.0f;
    knob_pickup_commit(&s, applied_cc);
    CHECK(knob_pickup_step(&s, 1, 0.50f, 0.51f, applied_cc) == KNOB_PICKUP_APPLY,
          "1/127 CC quantization must not false-unlatch");
    CHECK(s.latched == 1u, "stays latched after CC quantization");

    /* External edit > 0.025 unlatches */
    CHECK(knob_pickup_step(&s, 1, 0.51f, 0.52f, 0.80f) == KNOB_PICKUP_TURN_UP,
          "external change > 0.025 unlatches and cues TURN_UP");
    CHECK(s.latched == 0u, "unlatched after external edit");
}

static void test_sync_ctx_unlatches(void) {
    knob_pickup_slot_t slots[4];
    knob_pickup_ctx_t ctx;
    memset(&ctx, 0, sizeof(ctx));

    for (int i = 0; i < 4; i++) { slots[i].latched = 1u; slots[i].last_applied = 0.5f; }
    knob_pickup_sync_ctx(&ctx, slots, 4u, 0u, 0u, 0u, 0u, 1u);
    for (int i = 0; i < 4; i++) CHECK(slots[i].latched == 0u, "initial sync unlatches all");

    for (int i = 0; i < 4; i++) slots[i].latched = 1u;
    knob_pickup_sync_ctx(&ctx, slots, 4u, 0u, 0u, 0u, 0u, 1u);
    CHECK(slots[0].latched == 1u, "unchanged ctx preserves latch");

    /* active_slot */
    knob_pickup_sync_ctx(&ctx, slots, 4u, 1u, 0u, 0u, 0u, 1u);
    CHECK(slots[0].latched == 0u, "active_slot change unlatches");
    /* alt_layer */
    slots[0].latched = 1u;
    knob_pickup_sync_ctx(&ctx, slots, 4u, 1u, 1u, 0u, 0u, 1u);
    CHECK(slots[0].latched == 0u, "alt_layer change unlatches");
    /* stomp_mode */
    slots[0].latched = 1u;
    knob_pickup_sync_ctx(&ctx, slots, 4u, 1u, 1u, 4u, 0u, 1u);
    CHECK(slots[0].latched == 0u, "stomp_mode change unlatches");
    /* pb_focus */
    slots[0].latched = 1u;
    knob_pickup_sync_ctx(&ctx, slots, 4u, 1u, 1u, 4u, 5u, 1u);
    CHECK(slots[0].latched == 0u, "pb_focus change unlatches");
    /* enabled turning ON */
    slots[0].latched = 1u;
    knob_pickup_sync_ctx(&ctx, slots, 4u, 1u, 1u, 4u, 5u, 0u);
    CHECK(slots[0].latched == 1u, "turning pickup OFF does not unlatch");
    knob_pickup_sync_ctx(&ctx, slots, 4u, 1u, 1u, 4u, 5u, 1u);
    CHECK(slots[0].latched == 0u, "turning pickup ON unlatches");
}

static void test_formatting(void) {
    char buf[9];

    fmt_knob_pickup_0_10_text(buf, "GAIN", 0.50f, 1);
    CHECK(strcmp(buf, "GAIN)5.0") == 0 && strlen(buf) <= 8u && !has_forbidden_glyph(buf), "GAIN)5.0");

    fmt_knob_pickup_0_10_text(buf, "GAIN", 0.50f, 0);
    CHECK(strcmp(buf, "GAIN(5.0") == 0 && strlen(buf) <= 8u && !has_forbidden_glyph(buf), "GAIN(5.0");

    fmt_knob_pickup_0_10_text(buf, "GAIN", 1.00f, 1);
    CHECK(strcmp(buf, "GAIN) 10") == 0 && strlen(buf) <= 8u && !has_forbidden_glyph(buf), "GAIN) 10");

    fmt_knob_pickup_0_10_text(buf, "GAIN", 1.00f, 0);
    CHECK(strcmp(buf, "GAIN( 10") == 0 && strlen(buf) <= 8u && !has_forbidden_glyph(buf), "GAIN( 10");

    fmt_trim_pickup_db_text(buf, 0u, 0);
    CHECK(strcmp(buf, "IN(-15.0") == 0 && !has_forbidden_glyph(buf), "IN(-15.0");

    fmt_trim_pickup_db_text(buf, 32u, 0);
    CHECK(strcmp(buf, "IN (-7.5") == 0 && !has_forbidden_glyph(buf), "IN (-7.5");

    fmt_trim_pickup_db_text(buf, 127u, 1);
    CHECK(strcmp(buf, "IN)+15.0") == 0 && !has_forbidden_glyph(buf), "IN)+15.0");

    fmt_trim_pickup_db_text(buf, 64u, 1);
    CHECK(strcmp(buf, "IN )+0.0") == 0 && !has_forbidden_glyph(buf), "IN )+0.0");
}

int main(void) {
    test_jump_and_relative();
    test_direction_and_tolerance();
    test_fast_crossing_and_endpoints();
    test_cc_quantization_and_external_edit();
    test_sync_ctx_unlatches();
    test_formatting();
    if (g_fails == 0) {
        printf("PASS: test_knob_pickup (%d checks)\n", g_checks);
        return 0;
    }
    fprintf(stderr, "FAIL: test_knob_pickup (%d/%d failed)\n", g_fails, g_checks);
    return 1;
}
