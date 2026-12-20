/* Per-group GPIO_PROBE validation (shared with fw/tests/test_gpio_probe.c).
 * Validates raw UNMASKED group (0..5), pin (per-group range), and op (0..2), and blocks
 * pins owned by FlexSPI QSPI flash or the audio codec / analog power rails.
 *
 * Groups (MIMXRT1061/1062 IOMUXC):
 *   0 = AD_B0 (GPIO1, pins 0..15,  mux base 0x0BC, gpio_pin = pin + 0)
 *   1 = B0    (GPIO2, pins 0..15,  mux base 0x13C, gpio_pin = pin + 0)
 *   2 = B1    (GPIO2, pins 0..15,  mux base 0x17C, gpio_pin = pin + 16)
 *   3 = SD_B0 (GPIO3, pins 0..5,   mux base 0x1BC, gpio_pin = pin + 12)
 *   4 = SD_B1 (GPIO3, pins 0..11,  mux base 0x1D4, gpio_pin = pin + 0)
 *   5 = AD_B1 (GPIO1, pins 0..15,  mux base 0x0FC, gpio_pin = pin + 16) */
#ifndef TONEX_GPIO_PROBE_VALIDATE_H
#define TONEX_GPIO_PROBE_VALIDATE_H

#include <stdint.h>

typedef struct {
    uint16_t mux_offset;
    uint8_t  gpio_port; /* 0 = GPIO1, 1 = GPIO2, 2 = GPIO3 */
    uint8_t  gpio_pin;  /* 0..31 */
} gpio_probe_pin_t;

static inline int gpio_probe_pin_reserved(uint8_t grp, uint8_t pin, int is_ik129) {
    /* Common flash + codec / analog supply pins across ToneX One and TONEX Pedal (ik129):
     *   AD_B0_00 (grp 0, pin 0):  analog split-rail supply
     *   AD_B0_03 (grp 0, pin 3):  1/4" output mute
     *   B0_13    (grp 1, pin 13): SAI1 MCLK
     *   B0_14    (grp 1, pin 14): SAI1 RX BCLK
     *   B0_15    (grp 1, pin 15): SAI1 RX SYNC
     *   B1_00    (grp 2, pin 0):  SAI1 RX DATA0
     *   B1_01    (grp 2, pin 1):  SAI1 TX DATA0
     *   B1_04    (grp 2, pin 4):  AK4619VN PDN (ToneX One)
     *   SD_B1_05..11 (grp 4, pins 5..11): FlexSPIA QSPI flash (DQS/SS/CLK/D0..D3 + I2C) */
    if (grp == 0u && (pin == 0u || pin == 3u)) return 1;
    if (grp == 1u && (pin == 13u || pin == 14u || pin == 15u)) return 1;
    if (grp == 2u && (pin == 0u || pin == 1u || pin == 4u)) return 1;
    if (grp == 4u && pin >= 5u && pin <= 11u) return 1;
    if (is_ik129) {
        /* ik129 extra codec pins:
         *   B0_00    (grp 1, pin 0):  PCM1789 Main Out reset/unmute
         *   B0_10..12(grp 1, pins 10..12): SAI1 TX DATA1..3
         *   AD_B1_06..07 (grp 5, pins 6..7): LPI2C3 SDA/SCL (PCM1789 / PCM1863) */
        if (grp == 1u && (pin == 0u || (pin >= 10u && pin <= 12u))) return 1;
        if (grp == 5u && (pin == 6u || pin == 7u)) return 1;
    }
    return 0;
}

static inline int gpio_probe_validate(uint8_t raw_grp, uint8_t raw_pin, uint8_t raw_op,
                                      int is_ik129, gpio_probe_pin_t *out) {
    uint16_t mux_base;
    uint8_t gpio_port, pin_off, pin_cnt;
    switch (raw_grp) {
    case 0u: mux_base = 0x0BCu; gpio_port = 0u; pin_off = 0u;  pin_cnt = 16u; break;
    case 1u: mux_base = 0x13Cu; gpio_port = 1u; pin_off = 0u;  pin_cnt = 16u; break;
    case 2u: mux_base = 0x17Cu; gpio_port = 1u; pin_off = 16u; pin_cnt = 16u; break;
    case 3u: mux_base = 0x1BCu; gpio_port = 2u; pin_off = 12u; pin_cnt = 6u;  break;
    case 4u: mux_base = 0x1D4u; gpio_port = 2u; pin_off = 0u;  pin_cnt = 12u; break;
    case 5u: mux_base = 0x0FCu; gpio_port = 0u; pin_off = 16u; pin_cnt = 16u; break;
    default: return 0;
    }

    if (raw_op > 2u || raw_pin >= pin_cnt) return 0;
    if (gpio_probe_pin_reserved(raw_grp, raw_pin, is_ik129)) return 0;
    if (out) {
        out->mux_offset = (uint16_t)(mux_base + (uint16_t)raw_pin * 4u);
        out->gpio_port  = gpio_port;
        out->gpio_pin   = (uint8_t)(raw_pin + pin_off);
    }
    return 1;
}

#endif /* TONEX_GPIO_PROBE_VALIDATE_H */
