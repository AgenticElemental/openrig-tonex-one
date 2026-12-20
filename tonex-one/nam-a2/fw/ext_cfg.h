/* Extended Cycle settings as the app sends them (SysEx 0x34 STOMP_SET_EXT_CFG):
 *   <count> <led_mode> <bank colour 0..3> <slot 0..15>
 * Parsed here, apart from main.c, so the host tests check it (fw/tests/test_ext_cycle_leds.c).
 * led_mode is passed through whole (7 bits): dsp_set_ext_stomp_cfg keeps it through
 * ext_led_mode_valid (0..4, anything else 1). Before v1.3.46 it was masked to 2 bits, which turned mode 4 into 0 (off). */
#ifndef EXT_CFG_H
#define EXT_CFG_H

#include <stdint.h>

#define EXT_CFG_PAYLOAD_LEN 22
/* 0 off (level meter), 1 1-of-4 + bank colour, 2 1-of-4 + all four, 3 binary,
 * 4 three lights + preset colour on ALT (v1.3.46) */
#define EXT_LED_MODE_MAX 4u

/* The indicator mode the pedal keeps for `m`: 0..EXT_LED_MODE_MAX, anything else 1 (the default). */
static inline uint8_t ext_led_mode_valid(uint8_t m) { return (m <= EXT_LED_MODE_MAX) ? m : 1u; }

typedef struct {
    uint8_t count, led_mode;
    uint8_t cols[4], slots[16];
} ext_cfg_t;

static inline ext_cfg_t ext_cfg_from_sysex_ex(const uint8_t *p, int plen) {
    ext_cfg_t c;
    c.count = p[0] & 0x7Fu;
    c.led_mode = p[1] & 0x7Fu;
    for (int i = 0; i < 4; i++) c.cols[i] = p[2 + i] & 7u;
    for (int i = 0; i < 16; i++) c.slots[i] = p[6 + i] & 0x7Fu;
    if (plen >= EXT_CFG_PAYLOAD_LEN + 3) {
        uint32_t hi = (uint32_t)(p[22] & 0x7Fu) | ((uint32_t)(p[23] & 0x7Fu) << 7) | ((uint32_t)(p[24] & 0x03u) << 14);
        for (int i = 0; i < 16; i++) {
            if ((hi >> i) & 1u) c.slots[i] |= 0x80u;
        }
    }
    return c;
}

static inline ext_cfg_t ext_cfg_from_sysex(const uint8_t *p) {
    return ext_cfg_from_sysex_ex(p, EXT_CFG_PAYLOAD_LEN);
}

#endif
