#include <assert.h>
#include <math.h>
#include <stdio.h>
#include <string.h>
#include "../ik125_proto.h"

static void assert_bytes(const char *label, const uint8_t *got, size_t got_len, const uint8_t *exp, size_t exp_len) {
    if (got_len != exp_len || memcmp(got, exp, exp_len) != 0) {
        fprintf(stderr, "FAIL %s: len got=%zu exp=%zu\n  got:", label, got_len, exp_len);
        for (size_t i = 0; i < got_len; i++) fprintf(stderr, " %02x", got[i]);
        fprintf(stderr, "\n  exp:");
        for (size_t i = 0; i < exp_len; i++) fprintf(stderr, " %02x", exp[i]);
        fprintf(stderr, "\n");
        assert(0);
    }
}

static void test_tx_builders(void) {
    uint8_t buf[IK125_MAX_FRAME];
    size_t n;

    static const uint8_t exp_q_ready[] = {
        0x7e, 0xb9, 0x03, 0x00, 0x06, 0x0e, 0xb9, 0x02, 0x81, 0x06, 0x01, 0x18, 0x56, 0x9b, 0x7e
    };
    n = ik125_build_query_ready(buf, sizeof(buf));
    assert_bytes("query_ready", buf, n, exp_q_ready, sizeof(exp_q_ready));

    static const uint8_t exp_set_ready[] = {
        0x7e, 0xb9, 0x03, 0x81, 0x06, 0x01, 0x03, 0x0e, 0xb9, 0x01, 0x01, 0x58, 0x97, 0x7e
    };
    n = ik125_build_set_ready(buf, sizeof(buf), 1u);
    assert_bytes("set_ready", buf, n, exp_set_ready, sizeof(exp_set_ready));

    static const uint8_t exp_q_snap[] = {
        0x7e, 0xb9, 0x03, 0x00, 0x06, 0x0e, 0xb9, 0x02, 0x81, 0x05, 0x01, 0x0d, 0x1e, 0x33, 0x7e
    };
    n = ik125_build_query_snapshot(buf, sizeof(buf));
    assert_bytes("query_snapshot", buf, n, exp_q_snap, sizeof(exp_q_snap));

    static const uint8_t exp_led_green[] = {
        0x7e, 0xb9, 0x03, 0x81, 0x00, 0x01, 0x12, 0x0e,
        0xb9, 0x03, 0x00, 0xb9, 0x03, 0x00, 0x80, 0xff, 0x00,
        0xb9, 0x02, 0xb9, 0x04, 0x00, 0x00, 0x00, 0x00, 0xff,
        0xd4, 0xb8, 0x7e
    };
    n = ik125_build_led(buf, sizeof(buf), 0u, 0u, 255u, 0u, 0u, 0u, 0u, 0u, -1);
    assert_bytes("led_green", buf, n, exp_led_green, sizeof(exp_led_green));

    static const uint8_t exp_led_orange[] = {
        0x7e, 0xb9, 0x03, 0x81, 0x00, 0x01, 0x13, 0x0e,
        0xb9, 0x03, 0x00, 0xb9, 0x03, 0x80, 0xff, 0x80, 0xa5, 0x00,
        0xb9, 0x02, 0xb9, 0x04, 0x00, 0x00, 0x00, 0x00, 0xff,
        0x5a, 0x11, 0x7e
    };
    n = ik125_build_led(buf, sizeof(buf), 0u, 255u, 165u, 0u, 0u, 0u, 0u, 0u, -1);
    assert_bytes("led_orange", buf, n, exp_led_orange, sizeof(exp_led_orange));

    /* LED #2 OFF has CRC 0xeb7d which exercises 0x7D -> 0x7D 0x5D byte stuffing */
    static const uint8_t exp_led_stuffed[] = {
        0x7e, 0xb9, 0x03, 0x81, 0x00, 0x01, 0x11, 0x0e,
        0xb9, 0x03, 0x02, 0xb9, 0x03, 0x00, 0x00, 0x00,
        0xb9, 0x02, 0xb9, 0x04, 0x00, 0x00, 0x00, 0x00, 0xff,
        0x7d, 0x5d, 0xeb, 0x7e
    };
    n = ik125_build_led(buf, sizeof(buf), 2u, 0u, 0u, 0u, 0u, 0u, 0u, 0u, -1);
    assert_bytes("led_stuffed_crc", buf, n, exp_led_stuffed, sizeof(exp_led_stuffed));

    n = ik125_build_display(buf, sizeof(buf), "0.SOS 27 OD-3 G8 T5", 3u, 0u);
    assert(n == 88u);
    assert(buf[0] == 0x7eu && buf[n - 1u] == 0x7eu);
    assert(buf[n - 3u] == 0xbbu && buf[n - 2u] == 0x7au);

    /* Worst-case display stuffing (64x '~' = 0x7E) must fit inside IK125_MAX_FRAME (> 160 B) */
    char tilde64[65];
    memset(tilde64, '~', 64u);
    tilde64[64] = '\0';
    n = ik125_build_display(buf, sizeof(buf), tilde64, 3u, 0u);
    assert(n > 150u && n <= IK125_MAX_FRAME);
    assert(buf[0] == 0x7eu && buf[n - 1u] == 0x7eu);
}

static void test_rx_parser(void) {
    ik125_parser_t p;
    ik125_event_t ev;
    ik125_parser_init(&p);

    static const uint8_t rx_ready0[] = {
        0x7e, 0xb9, 0x03, 0x81, 0x06, 0x01, 0x03, 0x18, 0xb9, 0x01, 0x00, 0xea, 0x0e, 0x7e
    };
    int fired = 0;
    for (size_t i = 0; i < sizeof(rx_ready0); i++) {
        if (ik125_parser_feed(&p, rx_ready0[i], &ev)) fired++;
    }
    assert(fired == 1 && ev.type == IK125_EV_READY && ev.u8_val == 0u);

    static const uint8_t rx_knob0[] = {
        0x7e, 0xb9, 0x03, 0x81, 0x01, 0x01, 0x08, 0x0d,
        0xb9, 0x02, 0x00, 0x88, 0x0b, 0xa0, 0x25, 0x3e, 0x80, 0x26, 0x7e
    };
    fired = 0;
    for (size_t i = 0; i < sizeof(rx_knob0); i++) {
        if (ik125_parser_feed(&p, rx_knob0[i], &ev)) fired++;
    }
    assert(fired == 1 && ev.type == IK125_EV_KNOB && ev.id == IK125_KNOB_GAIN);
    assert(fabsf(ev.f32_val - 0.1617433f) < 1e-4f);

    /* Encoder CCW (-1 = 0xFF) */
    uint8_t enc_body[] = { 0xb9, 0x03, 0x81, 0x03, 0x01, 0x04, 0x0d, 0xb9, 0x02, 0x01, 0xff };
    uint8_t enc_wire[32];
    size_t enc_len = ik125_frame_body(enc_wire, sizeof(enc_wire), enc_body, sizeof(enc_body));
    fired = 0;
    for (size_t i = 0; i < enc_len; i++) {
        if (ik125_parser_feed(&p, enc_wire[i], &ev)) fired++;
    }
    assert(fired == 1 && ev.type == IK125_EV_ENC && ev.id == IK125_ENC_PRESET && ev.i8_val == -1);

    /* Button Footswitch A press (btn 3, state 0, ts 269643 = 0x00041d4b) */
    uint8_t btn_body[] = { 0xb9, 0x03, 0x81, 0x04, 0x01, 0x09, 0x0d, 0xb9, 0x03, 0x03, 0x00, 0x82, 0x4b, 0x1d, 0x04, 0x00 };
    uint8_t btn_wire[32];
    size_t btn_len = ik125_frame_body(btn_wire, sizeof(btn_wire), btn_body, sizeof(btn_body));
    fired = 0;
    for (size_t i = 0; i < btn_len; i++) {
        if (ik125_parser_feed(&p, btn_wire[i], &ev)) fired++;
    }
    assert(fired == 1 && ev.type == IK125_EV_BTN && ev.id == IK125_BTN_FS_A && ev.u8_val == 0u && ev.timestamp_ms == 269643u);

    /* Full 72-byte snapshot packet from live capture */
    static const uint8_t rx_snap[] = {
        0x7e, 0xb9, 0x03, 0x81, 0x05, 0x01, 0x3f, 0x0d,
        0xb9, 0x03, 0xba, 0x06, 0x01, 0x01, 0x01, 0x00, 0x01, 0x01,
        0xbc, 0x18,
        0xfb, 0x2b, 0x0f, 0x00, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xf7, 0x3e, 0x0e, 0x00,
        0xba, 0x05,
        0x88, 0x0b, 0xa0, 0x25, 0x3e,
        0x88, 0x9b, 0xf1, 0xed, 0x3e,
        0x88, 0x95, 0xb3, 0xa4, 0x3e,
        0x88, 0x2c, 0x85, 0x43, 0x3f,
        0x88, 0xa1, 0x64, 0x79, 0x3f,
        0x00, 0x00, 0x7e
    };
    /* Fix CRC on the modified snapshot (btn[3]=0) */
    uint8_t snap_wire[128];
    size_t snap_len = ik125_frame_body(snap_wire, sizeof(snap_wire), &rx_snap[1], sizeof(rx_snap) - 4u);
    fired = 0;
    for (size_t i = 0; i < snap_len; i++) {
        if (ik125_parser_feed(&p, snap_wire[i], &ev)) fired++;
    }
    assert(fired == 1 && ev.type == IK125_EV_SNAPSHOT);
    assert(ev.snap_btns[3] == 0u && ev.snap_btns[0] == 1u);
    assert(fabsf(ev.snap_knobs[4] - 0.9741918f) < 1e-4f);

    /* NaN / +Inf / out-of-range knob floats must be rejected */
    const uint32_t bad_floats[3] = { 0x7FC00000u, 0x7F800000u, 0x40000000u }; /* NaN, +Inf, 2.0f */
    for (unsigned k = 0u; k < 3u; k++) {
        uint8_t kb[] = {
            0xb9, 0x03, 0x81, 0x01, 0x01, 0x08, 0x0d,
            0xb9, 0x02, 0x00, 0x88,
            (uint8_t)(bad_floats[k] & 0xFFu),
            (uint8_t)((bad_floats[k] >> 8) & 0xFFu),
            (uint8_t)((bad_floats[k] >> 16) & 0xFFu),
            (uint8_t)((bad_floats[k] >> 24) & 0xFFu)
        };
        uint8_t kw[32];
        size_t kl = ik125_frame_body(kw, sizeof(kw), kb, sizeof(kb));
        fired = 0;
        for (size_t i = 0; i < kl; i++) {
            if (ik125_parser_feed(&p, kw[i], &ev)) fired++;
        }
        assert(fired == 0);
    }

    /* Corrupted CRC must be rejected */
    uint8_t bad_wire[32];
    memcpy(bad_wire, rx_ready0, sizeof(rx_ready0));
    bad_wire[10] ^= 0x01u;
    uint32_t err_before = p.rx_crc_err;
    fired = 0;
    for (size_t i = 0; i < sizeof(rx_ready0); i++) {
        if (ik125_parser_feed(&p, bad_wire[i], &ev)) fired++;
    }
    assert(fired == 0 && p.rx_crc_err == err_before + 1u);
}

int main(void) {
    test_tx_builders();
    test_rx_parser();
    printf("test_ik125_proto: PASS\n");
    return 0;
}
