/* Non-blocking RT1061 EXT CONTROL expression pedal driver for full-size TONEX Pedal (ik129).
 * Compiled ONLY into ik129_sources() in build_and_boot.py.
 *
 * Pins (#183):
 *   Tip  (wiper)  : GPIO_AD_B1_00 (GPIO1_IO16, ADC1 IN5), digital pull/keeper disabled (0x0000)
 *   Ring (supply) : GPIO_AD_B1_01 (GPIO1_IO17, ADC1 IN6), 22 kOhm pull-up (0xF000)
 *   Plug detect   : GPIO_B1_11    (GPIO2_IO27), high = plugged in, hardware bias preserved
 */
#include "exp_pedal_hw.h"
#include "exp_pedal.h"
#include "codec.h"
#include "cold.h"
#include "../deps/imxrt.h"

#define EXP_ADC_CH_TIP  5u
#define EXP_ADC_CH_RING 6u

static exp_pedal_t g_exp;
static uint8_t     g_inited;
static uint8_t     g_prev_plug;
static uint8_t     g_phase;      /* 0 = waiting for Ring, 1..3 = waiting for Tip */
static uint8_t     g_ring_valid;
static uint16_t    g_ring_raw;
static uint16_t    g_tip_raw;

COLD_TEXT void exp_pedal_hw_init(void) {
    if (g_inited || !codec_board_confirmed()) return;

    /* Plug detect on GPIO_B1_11 (GPIO2_IO27): input, leave external bias intact. */
    IOMUXC_SW_MUX_CTL_PAD_GPIO_B1_11 = 0x15u;
    GPIO2_GDIR &= ~(1u << 27);

    /* Tip wiper on GPIO_AD_B1_00 (GPIO1_IO16, ADC1 IN5): analog input, no pull/keeper. */
    IOMUXC_SW_MUX_CTL_PAD_GPIO_AD_B1_00 = 0x05u;
    GPIO1_GDIR &= ~(1u << 16);
    IOMUXC_SW_PAD_CTL_PAD_GPIO_AD_B1_00 = 0x0000u;

    /* Ring supply on GPIO_AD_B1_01 (GPIO1_IO17, ADC1 IN6): analog input + 22 kOhm pull-up. */
    IOMUXC_SW_MUX_CTL_PAD_GPIO_AD_B1_01 = 0x05u;
    GPIO1_GDIR &= ~(1u << 17);
    IOMUXC_SW_PAD_CTL_PAD_GPIO_AD_B1_01 = 0xF000u;

    /* Configure & calibrate ADC1 identically to board.c (12-bit, ADACK, long sample, 8-sample avg). */
    IMXRT_ADC1.CFG = (2u << 2) | (3u << 0) | (1u << 4) | (3u << 8) | (1u << 14);
    IMXRT_ADC1.GC  = (1u << 0) | (1u << 5);
    IMXRT_ADC1.GC |= (1u << 7);
    for (int t = 0; t < 100000 && (IMXRT_ADC1.GC & (1u << 7)); t++) {}

    exp_pedal_init(&g_exp);
    g_prev_plug  = 0u;
    g_phase      = 0u;
    g_ring_valid = 0u;
    g_ring_raw   = 0u;
    g_tip_raw    = 0u;
    g_inited     = 1u;
}

COLD_TEXT int exp_pedal_hw_poll(float *pos_out) {
    if (!g_inited) {
        if (!codec_board_confirmed()) return 0;
        exp_pedal_hw_init();
        return 0;
    }

    int plug = ((GPIO2_PSR & (1u << 27)) != 0u) ? 1 : 0;
    if (!plug) {
        g_prev_plug = 0u;
        (void)exp_pedal_step(&g_exp, 0, 0u, 0u, 1u, pos_out);
        g_phase      = 0u;
        g_ring_valid = 0u;
        return 0;
    }

    if (!g_prev_plug) {
        /* Rising plug-detect edge: start a fresh Ring conversion instead of reading stale R0. */
        g_prev_plug    = 1u;
        g_phase        = 0u;
        g_ring_valid   = 0u;
        IMXRT_ADC1.HC0 = EXP_ADC_CH_RING;
        return 0;
    }

    if ((IMXRT_ADC1.HS & 1u) == 0u) return 0;
    uint16_t raw = (uint16_t)(IMXRT_ADC1.R0 & 0xFFFu);

    if (g_phase == 0u) {
        g_ring_raw   = raw;
        g_ring_valid = 1u;
        g_phase      = 1u;
        IMXRT_ADC1.HC0 = EXP_ADC_CH_TIP;
        return 0;
    }

    g_tip_raw = raw;
    uint8_t dt_ticks = (g_phase == 1u) ? 2u : 1u;
    if (!g_exp.connected || g_phase >= 3u) {
        g_phase = 0u;
        IMXRT_ADC1.HC0 = EXP_ADC_CH_RING;
    } else {
        g_phase++;
        IMXRT_ADC1.HC0 = EXP_ADC_CH_TIP;
    }

    if (!g_ring_valid) return 0;
    return exp_pedal_step(&g_exp, 1, g_tip_raw, g_ring_raw, dt_ticks, pos_out);
}
