/* Host unit tests for fw/gpio_probe_validate.h (Stage A1).
 * Exhaustively tests all 7-bit (grp, pin, op) combinations and high-bit unmasked values.
 *   sh fw/tests/run_host_tests.sh */
#include <stdio.h>

#include "../gpio_probe_validate.h"

static int g_fail;
#define CHECK(cond, what) do { if (!(cond)) { printf("FAIL %s:%d %s\n", __FILE__, __LINE__, what); g_fail = 1; } } while (0)

static void exhaustive_7bit_check(int is_ik129) {
    static const uint8_t  k_cnt[6]  = { 16u, 16u, 16u, 6u, 12u, 16u };
    static const uint16_t k_base[6] = { 0x0BCu, 0x13Cu, 0x17Cu, 0x1BCu, 0x1D4u, 0x0FCu };
    static const uint8_t  k_port[6] = { 0u, 1u, 1u, 2u, 2u, 0u };
    static const uint8_t  k_off[6]  = { 0u, 0u, 16u, 12u, 0u, 16u };

    int valid_count = 0;
    for (uint8_t grp = 0u; grp < 128u; grp++) {
        for (uint8_t pin = 0u; pin < 128u; pin++) {
            for (uint8_t op = 0u; op < 128u; op++) {
                gpio_probe_pin_t out = { 0u, 0u, 0u };
                int ok = gpio_probe_validate(grp, pin, op, is_ik129, &out);
                int expect = (grp <= 5u) && (op <= 2u) && (pin < k_cnt[grp]) &&
                             !gpio_probe_pin_reserved(grp, pin, is_ik129);
                if (ok != expect) {
                    printf("FAIL mismatch ik129=%d grp=%u pin=%u op=%u ok=%d expect=%d\n",
                           is_ik129, grp, pin, op, ok, expect);
                    g_fail = 1;
                    return;
                }
                if (ok) {
                    valid_count++;
                    CHECK(out.gpio_port == k_port[grp], "port matches group");
                    CHECK(out.gpio_pin == (uint8_t)(pin + k_off[grp]) && out.gpio_pin < 32u,
                          "gpio_pin strictly < 32 (no 1u << 32 UB)");
                    CHECK(out.mux_offset == (uint16_t)(k_base[grp] + (uint16_t)pin * 4u),
                          "mux offset matches group base");
                }
            }
        }
    }
    CHECK(valid_count > 0, "at least some diagnostic pins remain probeable");
}

static void unmasked_wrapping_and_reserved_pins_rejected(void) {
    gpio_probe_pin_t out;
    /* Values that would wrap under old & 0x07u / & 0x1Fu / & 0x03u masks */
    CHECK(!gpio_probe_validate(6u, 0u, 0u, 0, &out), "grp=6 rejected");
    CHECK(!gpio_probe_validate(8u, 0u, 0u, 0, &out), "grp=8 (would wrap to 0) rejected");
    CHECK(!gpio_probe_validate(0u, 16u, 0u, 0, &out), "AD_B0 pin 16 rejected");
    CHECK(!gpio_probe_validate(0u, 32u, 0u, 0, &out), "AD_B0 pin 32 (would wrap to 0) rejected");
    CHECK(!gpio_probe_validate(2u, 16u, 0u, 0, &out), "B1 pin 16 (gpio_pin=32 UB) rejected");
    CHECK(!gpio_probe_validate(3u, 6u, 0u, 0, &out), "SD_B0 pin 6 (would hit SD_B1_00) rejected");
    CHECK(!gpio_probe_validate(4u, 12u, 0u, 0, &out), "SD_B1 pin 12 out of range rejected");
    CHECK(!gpio_probe_validate(5u, 16u, 0u, 0, &out), "AD_B1 pin 16 (gpio_pin=32 UB) rejected");
    CHECK(!gpio_probe_validate(0u, 1u, 3u, 0, &out), "op=3 rejected");
    CHECK(!gpio_probe_validate(0u, 1u, 4u, 0, &out), "op=4 (would wrap to 0) rejected");
    CHECK(!gpio_probe_validate(0x80u, 1u, 0u, 0, &out), "non-7-bit grp rejected");

    /* Flash & codec reserved pins */
    for (uint8_t p = 5u; p <= 11u; p++) {
        CHECK(!gpio_probe_validate(4u, p, 0u, 0, &out), "SD_B1 flash/I2C pin rejected on tonex-one");
        CHECK(!gpio_probe_validate(4u, p, 2u, 1, &out), "SD_B1 flash pin rejected on ik129");
    }
    CHECK(!gpio_probe_validate(0u, 0u, 0u, 0, &out), "AD_B0_00 split-rail rejected");
    CHECK(!gpio_probe_validate(0u, 3u, 0u, 0, &out), "AD_B0_03 output mute rejected");
    CHECK(!gpio_probe_validate(1u, 13u, 0u, 0, &out), "B0_13 SAI1 MCLK rejected");
    CHECK(!gpio_probe_validate(1u, 14u, 0u, 0, &out), "B0_14 SAI1 BCLK rejected");
    CHECK(!gpio_probe_validate(1u, 15u, 0u, 0, &out), "B0_15 SAI1 LRCK rejected");
    CHECK(!gpio_probe_validate(2u, 0u, 0u, 0, &out), "B1_00 SAI1 RX0 rejected");
    CHECK(!gpio_probe_validate(2u, 1u, 0u, 0, &out), "B1_01 SAI1 TX0 rejected");
    CHECK(!gpio_probe_validate(2u, 4u, 0u, 0, &out), "B1_04 codec PDN rejected");
    CHECK(!gpio_probe_validate(1u, 0u, 0u, 1, &out), "ik129 B0_00 PCM1789 reset rejected");
    CHECK(!gpio_probe_validate(5u, 6u, 0u, 1, &out), "ik129 AD_B1_06 LPI2C3 rejected");
    CHECK(!gpio_probe_validate(5u, 7u, 0u, 1, &out), "ik129 AD_B1_07 LPI2C3 rejected");

    /* Valid non-reserved pins on Group 3, 4, and 5 */
    CHECK(gpio_probe_validate(3u, 5u, 2u, 0, &out) && out.mux_offset == 0x1D0u && out.gpio_port == 2u && out.gpio_pin == 17u,
          "SD_B0_05 valid on GPIO3_IO17");
    CHECK(gpio_probe_validate(4u, 4u, 2u, 0, &out) && out.mux_offset == 0x1E4u && out.gpio_port == 2u && out.gpio_pin == 4u,
          "SD_B1_04 (ALT button) valid on GPIO3_IO04");
    CHECK(gpio_probe_validate(5u, 0u, 1u, 0, &out) && out.mux_offset == 0x0FCu && out.gpio_port == 0u && out.gpio_pin == 16u,
          "AD_B1_00 valid on GPIO1_IO16");
}

int main(void) {
    exhaustive_7bit_check(0);
    exhaustive_7bit_check(1);
    unmasked_wrapping_and_reserved_pins_rejected();
    if (g_fail) {
        printf("test_gpio_probe: FAILED\n");
        return 1;
    }
    printf("test_gpio_probe: all passed\n");
    return 0;
}
