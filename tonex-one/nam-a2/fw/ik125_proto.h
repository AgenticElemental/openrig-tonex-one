#ifndef IK125_PROTO_H
#define IK125_PROTO_H

#include <stddef.h>
#include <stdint.h>

#define IK125_NUM_LEDS   19u
#define IK125_NUM_KNOBS  5u
#define IK125_NUM_ENCS   3u
#define IK125_NUM_BTNS   6u
#define IK125_DISP_CHARS 64u
#define IK125_MAX_FRAME  192u

enum {
    IK125_LED_FS_A  = 0u,
    IK125_LED_FS_B  = 1u,
    IK125_LED_FS_C  = 2u,
    IK125_LED_AMP_L = 5u,
    IK125_LED_AMP_R = 6u,
    IK125_LED_ALT_L = 10u,
    IK125_LED_ALT_R = 11u,
    IK125_LED_CAB_L = 15u,
    IK125_LED_CAB_R = 16u
};

enum {
    IK125_KNOB_GAIN   = 0u,
    IK125_KNOB_BASS   = 1u,
    IK125_KNOB_MID    = 2u,
    IK125_KNOB_TREBLE = 3u,
    IK125_KNOB_VOLUME = 4u
};

enum {
    IK125_ENC_MODEL  = 0u,
    IK125_ENC_PRESET = 1u,
    IK125_ENC_PARAM  = 2u
};

enum {
    IK125_BTN_MODEL  = 0u,
    IK125_BTN_PARAM  = 1u,
    IK125_BTN_PRESET = 2u,
    IK125_BTN_FS_A   = 3u,
    IK125_BTN_FS_B   = 4u,
    IK125_BTN_FS_C   = 5u
};

enum {
    IK125_CMD_QUERY    = 0x0000u,
    IK125_CMD_LED      = 0x0100u,
    IK125_CMD_KNOB     = 0x0101u,
    IK125_CMD_DISPLAY  = 0x0102u,
    IK125_CMD_ENCODER  = 0x0103u,
    IK125_CMD_BUTTON   = 0x0104u,
    IK125_CMD_SNAPSHOT = 0x0105u,
    IK125_CMD_READY    = 0x0106u
};

enum {
    IK125_EV_NONE     = 0u,
    IK125_EV_READY    = 1u,
    IK125_EV_KNOB     = 2u,
    IK125_EV_ENC      = 3u,
    IK125_EV_BTN      = 4u,
    IK125_EV_SNAPSHOT = 5u
};

typedef struct {
    uint8_t  type;
    uint8_t  id;
    uint8_t  u8_val;
    int8_t   i8_val;
    uint32_t timestamp_ms;
    float    f32_val;
    uint8_t  snap_btns[IK125_NUM_BTNS];
    float    snap_knobs[IK125_NUM_KNOBS];
} ik125_event_t;

typedef struct {
    uint8_t  buf[128];
    uint8_t  len;
    uint8_t  in_frame;
    uint8_t  escape;
    uint32_t rx_ok;
    uint32_t rx_crc_err;
} ik125_parser_t;

typedef struct {
    uint32_t last_tick;
    int8_t   last_dir;
    uint8_t  valid;
} ik125_enc_accel_t;

static inline uint8_t ik125_param_pct_from_cc(uint8_t cc) {
    int pct = ((int)(cc & 0x7Fu) * 100 + 63) / 127;
    if (pct > 100) pct = 100;
    return (uint8_t)pct;
}

static inline uint8_t ik125_param_cc_from_pct(int pct) {
    if (pct <= 0)   return 0u;
    if (pct >= 100) return 127u;
    return (uint8_t)((pct * 127 + 50) / 100);
}

/* Step a 0..127 FX parameter from the PARAMETER encoder in exact 0..100% display units:
 *   - Slow single clicks (>= 100 ms gap) or direction reversals step +/-1% (reversible, zero skipped values).
 *   - Medium continuous turns (40..99 ms gap or |delta| == 2, same direction) step +/-2% per detent.
 *   - Fast flicks (< 40 ms gap or |delta| >= 3, same direction) step +/-5% per detent. */
static inline uint8_t ik125_param_step(uint8_t cur_cc, int delta, uint32_t tick_10ms,
                                       ik125_enc_accel_t *accel) {
    if (delta == 0) return cur_cc;
    int dir = (delta > 0) ? 1 : -1;
    int mag = (delta > 0) ? delta : -delta;
    if (mag > 4) mag = 4;

    int mult = 1;
    if (accel && accel->valid && accel->last_dir == dir) {
        uint32_t dt = tick_10ms - accel->last_tick;
        if (dt < 4u || mag >= 3)       mult = 5;
        else if (dt < 10u || mag >= 2) mult = 2;
    }
    if (accel) {
        accel->last_tick = tick_10ms;
        accel->last_dir  = (int8_t)dir;
        accel->valid     = 1u;
    }

    int pct = (int)ik125_param_pct_from_cc(cur_cc) + dir * mag * mult;
    return ik125_param_cc_from_pct(pct);
}

/* Start-up text: one 100 Hz tick of the time left to show it. Any pressed button (0 = pressed) or `end`
 * (tuner open, another readout on the display) stops it at once; at 0 it stays 0. */
#define IK125_BOOT_TEXT       "OPENRIG"
#define IK125_BOOT_TEXT_TICKS 100u /* 1 s */
_Static_assert(sizeof(IK125_BOOT_TEXT) - 1u <= 8u,
               "IK125_BOOT_TEXT must fit 8-char display without scrolling");
static inline uint8_t ik125_boot_text_step(uint8_t left, const uint8_t btns[IK125_NUM_BTNS], int end) {
    if (left == 0u || end) return 0u;
    for (unsigned i = 0u; i < IK125_NUM_BTNS; i++) {
        if (btns[i] == 0u) return 0u;
    }
    return (uint8_t)(left - 1u);
}

static inline uint16_t ik125_crc16_x25(const uint8_t *data, size_t len) {
    uint16_t crc = 0xFFFFu;
    for (size_t i = 0u; i < len; i++) {
        crc ^= (uint16_t)data[i];
        for (unsigned b = 0u; b < 8u; b++) {
            if (crc & 1u) {
                crc = (uint16_t)((crc >> 1) ^ 0x8408u);
            } else {
                crc >>= 1;
            }
        }
    }
    return (uint16_t)(crc ^ 0xFFFFu);
}

static inline int ik125_emit_stuffed(uint8_t *out, size_t cap, size_t *pos, uint8_t b) {
    if (b == 0x7Eu || b == 0x7Du) {
        if (*pos + 2u > cap) return 0;
        out[(*pos)++] = 0x7Du;
        out[(*pos)++] = (uint8_t)(b ^ 0x20u);
    } else {
        if (*pos + 1u > cap) return 0;
        out[(*pos)++] = b;
    }
    return 1;
}

static inline size_t ik125_frame_body(uint8_t *out, size_t cap, const uint8_t *body, size_t body_len) {
    uint16_t crc = ik125_crc16_x25(body, body_len);
    size_t pos = 0u;
    if (cap < 2u) return 0u;
    out[pos++] = 0x7Eu;
    for (size_t i = 0u; i < body_len; i++) {
        if (!ik125_emit_stuffed(out, cap, &pos, body[i])) return 0u;
    }
    if (!ik125_emit_stuffed(out, cap, &pos, (uint8_t)(crc & 0xFFu))) return 0u;
    if (!ik125_emit_stuffed(out, cap, &pos, (uint8_t)((crc >> 8) & 0xFFu))) return 0u;
    if (pos + 1u > cap) return 0u;
    out[pos++] = 0x7Eu;
    return pos;
}

static inline size_t ik125_put_u8(uint8_t *dst, size_t pos, uint8_t v) {
    if (v < 0x80u) {
        dst[pos++] = v;
    } else {
        dst[pos++] = 0x80u;
        dst[pos++] = v;
    }
    return pos;
}

static inline size_t ik125_put_i8(uint8_t *dst, size_t pos, int8_t v) {
    if (v >= 0) {
        dst[pos++] = (uint8_t)v;
    } else if (v >= -32) {
        dst[pos++] = (uint8_t)v;
    } else {
        dst[pos++] = 0x80u;
        dst[pos++] = (uint8_t)v;
    }
    return pos;
}

static inline size_t ik125_build_query_ready(uint8_t *out, size_t cap) {
    static const uint8_t body[11] = {
        0xB9u, 0x03u, 0x00u, 0x06u, 0x0Eu,
        0xB9u, 0x02u, 0x81u, 0x06u, 0x01u, 0x18u
    };
    return ik125_frame_body(out, cap, body, sizeof(body));
}

static inline size_t ik125_build_set_ready(uint8_t *out, size_t cap, uint8_t ready) {
    uint8_t body[10] = {
        0xB9u, 0x03u, 0x81u, 0x06u, 0x01u, 0x03u, 0x0Eu,
        0xB9u, 0x01u, (uint8_t)(ready ? 1u : 0u)
    };
    return ik125_frame_body(out, cap, body, sizeof(body));
}

static inline size_t ik125_build_query_snapshot(uint8_t *out, size_t cap) {
    static const uint8_t body[11] = {
        0xB9u, 0x03u, 0x00u, 0x06u, 0x0Eu,
        0xB9u, 0x02u, 0x81u, 0x05u, 0x01u, 0x0Du
    };
    return ik125_frame_body(out, cap, body, sizeof(body));
}

static inline size_t ik125_build_led(
    uint8_t *out, size_t cap,
    uint8_t led_id, uint8_t r, uint8_t g, uint8_t b,
    uint8_t t0, uint8_t t1, uint8_t t2, uint8_t t3, int8_t repeat
) {
    uint8_t payload[32];
    size_t plen = 0u;
    payload[plen++] = 0xB9u;
    payload[plen++] = 0x03u;
    plen = ik125_put_u8(payload, plen, led_id);
    payload[plen++] = 0xB9u;
    payload[plen++] = 0x03u;
    plen = ik125_put_u8(payload, plen, r);
    plen = ik125_put_u8(payload, plen, g);
    plen = ik125_put_u8(payload, plen, b);
    payload[plen++] = 0xB9u;
    payload[plen++] = 0x02u;
    payload[plen++] = 0xB9u;
    payload[plen++] = 0x04u;
    plen = ik125_put_u8(payload, plen, t0);
    plen = ik125_put_u8(payload, plen, t1);
    plen = ik125_put_u8(payload, plen, t2);
    plen = ik125_put_u8(payload, plen, t3);
    plen = ik125_put_i8(payload, plen, repeat);

    uint8_t body[40];
    size_t blen = 0u;
    body[blen++] = 0xB9u;
    body[blen++] = 0x03u;
    body[blen++] = 0x81u;
    body[blen++] = 0x00u;
    body[blen++] = 0x01u;
    blen = ik125_put_u8(body, blen, (uint8_t)plen);
    body[blen++] = 0x0Eu;
    for (size_t i = 0u; i < plen; i++) body[blen++] = payload[i];
    return ik125_frame_body(out, cap, body, blen);
}

static inline size_t ik125_build_display(
    uint8_t *out, size_t cap,
    const char *text, uint8_t scroll_mode, uint8_t align
) {
    uint8_t body[84];
    size_t p = 0u;
    body[p++] = 0xB9u;
    body[p++] = 0x03u;
    body[p++] = 0x81u;
    body[p++] = 0x02u;
    body[p++] = 0x01u;
    body[p++] = 0x4Du; /* payload is always 77 bytes */
    body[p++] = 0x0Eu;
    body[p++] = 0xB9u;
    body[p++] = 0x05u;
    body[p++] = 0xBCu;
    body[p++] = (uint8_t)IK125_DISP_CHARS;
    size_t i = 0u;
    if (text) {
        while (i < IK125_DISP_CHARS && text[i] != '\0') {
            body[p++] = (uint8_t)text[i++];
        }
    }
    while (i < IK125_DISP_CHARS) {
        body[p++] = 0u;
        i++;
    }
    body[p++] = (uint8_t)(scroll_mode & 0x7Fu);
    body[p++] = (uint8_t)(align & 0x7Fu);
    body[p++] = 0x00u;
    body[p++] = 0xB9u;
    body[p++] = 0x03u;
    body[p++] = 0x80u;
    body[p++] = 0xC8u;
    body[p++] = 0x0Fu;
    body[p++] = 0x32u;
    return ik125_frame_body(out, cap, body, p);
}

static inline int ik125_get_u32(const uint8_t *buf, size_t len, size_t *pos, uint32_t *out) {
    if (*pos >= len) return 0;
    uint8_t tag = buf[(*pos)++];
    if (tag < 0x80u) {
        *out = tag;
        return 1;
    }
    if (tag == 0x80u) {
        if (*pos + 1u > len) return 0;
        *out = buf[(*pos)++];
        return 1;
    }
    if (tag == 0x81u) {
        if (*pos + 2u > len) return 0;
        *out = (uint32_t)buf[*pos] | ((uint32_t)buf[*pos + 1u] << 8);
        *pos += 2u;
        return 1;
    }
    if (tag == 0x82u) {
        if (*pos + 4u > len) return 0;
        *out = (uint32_t)buf[*pos] | ((uint32_t)buf[*pos + 1u] << 8)
             | ((uint32_t)buf[*pos + 2u] << 16) | ((uint32_t)buf[*pos + 3u] << 24);
        *pos += 4u;
        return 1;
    }
    return 0;
}

static inline int ik125_get_i8(const uint8_t *buf, size_t len, size_t *pos, int8_t *out) {
    if (*pos >= len) return 0;
    uint8_t tag = buf[(*pos)++];
    if (tag < 0x80u) {
        *out = (int8_t)tag;
        return 1;
    }
    if (tag >= 0xE0u) {
        *out = (int8_t)tag;
        return 1;
    }
    if (tag == 0x80u && *pos + 1u <= len) {
        *out = (int8_t)buf[(*pos)++];
        return 1;
    }
    return 0;
}

static inline int ik125_get_f32(const uint8_t *buf, size_t len, size_t *pos, float *out) {
    if (*pos + 5u > len || buf[*pos] != 0x88u) return 0;
    uint32_t bits = (uint32_t)buf[*pos + 1u]
                  | ((uint32_t)buf[*pos + 2u] << 8)
                  | ((uint32_t)buf[*pos + 3u] << 16)
                  | ((uint32_t)buf[*pos + 4u] << 24);
    *pos += 5u;
    union { uint32_t u; float f; } u = { bits };
    *out = u.f;
    return 1;
}

static inline void ik125_parser_init(ik125_parser_t *p) {
    p->len = 0u;
    p->in_frame = 0u;
    p->escape = 0u;
    p->rx_ok = 0u;
    p->rx_crc_err = 0u;
}

static inline int ik125_decode_body(const uint8_t *body, size_t blen, ik125_event_t *ev) {
    size_t pos = 0u;
    if (blen < 6u || body[0] != 0xB9u || body[1] != 0x03u) return 0;
    pos = 2u;
    uint32_t cmd = 0u, plen = 0u, route = 0u;
    if (!ik125_get_u32(body, blen, &pos, &cmd)) return 0;
    if (!ik125_get_u32(body, blen, &pos, &plen)) return 0;
    if (!ik125_get_u32(body, blen, &pos, &route)) return 0;
    (void)plen;
    (void)route;

    if (cmd == IK125_CMD_READY) {
        if (pos + 2u > blen || body[pos] != 0xB9u || body[pos + 1u] != 0x01u) return 0;
        pos += 2u;
        uint32_t ready = 0u;
        if (!ik125_get_u32(body, blen, &pos, &ready)) return 0;
        ev->type = IK125_EV_READY;
        ev->u8_val = (uint8_t)ready;
        return 1;
    }
    if (cmd == IK125_CMD_KNOB) {
        if (pos + 2u > blen || body[pos] != 0xB9u || body[pos + 1u] != 0x02u) return 0;
        pos += 2u;
        uint32_t kid = 0u;
        float val = 0.0f;
        if (!ik125_get_u32(body, blen, &pos, &kid)) return 0;
        if (!ik125_get_f32(body, blen, &pos, &val)) return 0;
        if (kid >= IK125_NUM_KNOBS) return 0;
        ev->type = IK125_EV_KNOB;
        ev->id = (uint8_t)kid;
        ev->f32_val = val;
        return 1;
    }
    if (cmd == IK125_CMD_ENCODER) {
        if (pos + 2u > blen || body[pos] != 0xB9u || body[pos + 1u] != 0x02u) return 0;
        pos += 2u;
        uint32_t eid = 0u;
        int8_t delta = 0;
        if (!ik125_get_u32(body, blen, &pos, &eid)) return 0;
        if (!ik125_get_i8(body, blen, &pos, &delta)) return 0;
        if (eid >= IK125_NUM_ENCS) return 0;
        ev->type = IK125_EV_ENC;
        ev->id = (uint8_t)eid;
        ev->i8_val = delta;
        return 1;
    }
    if (cmd == IK125_CMD_BUTTON) {
        if (pos + 2u > blen || body[pos] != 0xB9u || body[pos + 1u] != 0x03u) return 0;
        pos += 2u;
        uint32_t bid = 0u, st = 0u, ts = 0u;
        if (!ik125_get_u32(body, blen, &pos, &bid)) return 0;
        if (!ik125_get_u32(body, blen, &pos, &st)) return 0;
        if (!ik125_get_u32(body, blen, &pos, &ts)) return 0;
        if (bid >= IK125_NUM_BTNS) return 0;
        ev->type = IK125_EV_BTN;
        ev->id = (uint8_t)bid;
        ev->u8_val = (uint8_t)(st ? 1u : 0u);
        ev->timestamp_ms = ts;
        return 1;
    }
    if (cmd == IK125_CMD_SNAPSHOT) {
        if (pos + 4u > blen || body[pos] != 0xB9u || body[pos + 1u] != 0x03u) return 0;
        pos += 2u;
        if (body[pos] != 0xBAu || body[pos + 1u] != IK125_NUM_BTNS) return 0;
        pos += 2u;
        for (unsigned i = 0u; i < IK125_NUM_BTNS; i++) {
            uint32_t b = 1u;
            if (!ik125_get_u32(body, blen, &pos, &b)) return 0;
            ev->snap_btns[i] = (uint8_t)(b ? 1u : 0u);
        }
        if (pos + 2u > blen || body[pos] != 0xBCu) return 0;
        uint8_t blob_len = body[pos + 1u];
        pos += 2u;
        if (pos + blob_len > blen) return 0;
        pos += blob_len;
        if (pos + 2u > blen || body[pos] != 0xBAu || body[pos + 1u] != IK125_NUM_KNOBS) return 0;
        pos += 2u;
        for (unsigned i = 0u; i < IK125_NUM_KNOBS; i++) {
            if (!ik125_get_f32(body, blen, &pos, &ev->snap_knobs[i])) return 0;
        }
        ev->type = IK125_EV_SNAPSHOT;
        return 1;
    }
    return 0;
}

static inline int ik125_parser_feed(ik125_parser_t *p, uint8_t byte, ik125_event_t *ev) {
    if (byte == 0x7Eu) {
        if (!p->in_frame || p->len == 0u) {
            p->in_frame = 1u;
            p->len = 0u;
            p->escape = 0u;
            return 0;
        }
        uint8_t n = p->len;
        p->len = 0u;
        p->in_frame = 0u;
        p->escape = 0u;
        if (n < 3u) return 0;
        size_t blen = (size_t)n - 2u;
        uint16_t rx_crc = (uint16_t)p->buf[blen] | ((uint16_t)p->buf[blen + 1u] << 8);
        if (ik125_crc16_x25(p->buf, blen) != rx_crc) {
            p->rx_crc_err++;
            return 0;
        }
        p->rx_ok++;
        return ik125_decode_body(p->buf, blen, ev);
    }
    if (!p->in_frame) return 0;
    if (p->escape) {
        p->escape = 0u;
        byte ^= 0x20u;
    } else if (byte == 0x7Du) {
        p->escape = 1u;
        return 0;
    }
    if (p->len >= sizeof(p->buf)) {
        p->in_frame = 0u;
        p->len = 0u;
        p->escape = 0u;
        return 0;
    }
    p->buf[p->len++] = byte;
    return 0;
}

#endif /* IK125_PROTO_H */
