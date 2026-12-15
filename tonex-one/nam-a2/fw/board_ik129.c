#include "board.h"
#include "codec.h"
#include "din_midi.h"
#include "ik125_panel.h"
#include "../deps/imxrt.h"

static din_midi_parser_t g_din_midi;

static void disable_watchdogs(void) {
    if (WDOG1_WCR & WDOG_WCR_WDE) WDOG1_WCR &= ~WDOG_WCR_WDE;
    if (WDOG2_WCR & WDOG_WCR_WDE) WDOG2_WCR &= ~WDOG_WCR_WDE;
    if (WDOG3_CS & (1u << 7)) {
        WDOG3_CNT = 0xD928C520u;
        WDOG3_TOVAL = 0xFFFFu;
        WDOG3_CS = (WDOG3_CS & ~(1u << 7)) | (1u << 5);
    }
}

void board_init_clocks_600mhz(void) {
    disable_watchdogs();

    CCM_CCGR0 = 0xFFFFFFFFu; CCM_CCGR1 = 0xFFFFFFFFu; CCM_CCGR2 = 0xFFFFFFFFu;
    CCM_CCGR3 = 0xFFFFFFFFu; CCM_CCGR4 = 0xFFFFFFFFu; CCM_CCGR5 = 0xFFFFFFFFu;
    CCM_CCGR6 = 0xFFFFFFFFu;

    SCB_CACHE_ICIALLU = 0;
    __asm__ volatile("dsb\nisb" ::: "memory");
    SCB_CCR |= SCB_CCR_IC;
    __asm__ volatile("dsb\nisb" ::: "memory");

    DCDC_REG3 = (DCDC_REG3 & ~0x1Fu) | 0x12u;
    while (!(DCDC_REG0 & (1u << 31))) {}

    CCM_ANALOG_PLL_ARM_SET = CCM_ANALOG_PLL_ARM_BYPASS;
    while (CCM_CDHIPR & 0x10000u) {}
    CCM_CACRR = 1u;
    while (CCM_CDHIPR & 0x10000u) {}
    /* Ensure AHB=/1 (600 MHz) and IPG=/4 (150 MHz) while bypassed, even if a prior DCD
     * flash boot left AHB_PODF=/4 (~150 MHz). Set IPG=/4 before AHB=/1 so IPG stays <=150 MHz. */
    CCM_CBCDR = (CCM_CBCDR & ~CCM_CBCDR_IPG_PODF_MASK) | CCM_CBCDR_IPG_PODF(3);
    while (CCM_CDHIPR & CCM_CDHIPR_AHB_PODF_BUSY) {}
    CCM_CBCDR = (CCM_CBCDR & ~CCM_CBCDR_AHB_PODF_MASK) | CCM_CBCDR_AHB_PODF(0);
    while (CCM_CDHIPR & CCM_CDHIPR_AHB_PODF_BUSY) {}
    CCM_ANALOG_PLL_ARM = CCM_ANALOG_PLL_ARM_BYPASS | CCM_ANALOG_PLL_ARM_ENABLE | CCM_ANALOG_PLL_ARM_DIV_SELECT(100);
    while (!(CCM_ANALOG_PLL_ARM & CCM_ANALOG_PLL_ARM_LOCK)) {}
    CCM_ANALOG_PLL_ARM_CLR = CCM_ANALOG_PLL_ARM_BYPASS;

    CCM_CSCMR1 = (CCM_CSCMR1 & ~0x7Fu) | (1u << 6);
    PIT_MCR = 0;

    ARM_DEMCR |= ARM_DEMCR_TRCENA;
    ARM_DWT_CTRL |= ARM_DWT_CTRL_CYCCNTENA;
}

void board_delay_ms(uint32_t ms) {
    while (ms--) {
        PIT_TCTRL0 = 0;
        PIT_LDVAL0 = 24000u - 1u;
        PIT_TFLG0 = 1;
        PIT_TCTRL0 = 1;
        while (!(PIT_TFLG0 & 1u)) {}
    }
    PIT_TCTRL0 = 0;
}

static void ik129_din_midi_init(void) {
    /* Ensure UART_CLK_ROOT = PLL3/6 = 80 MHz (PODF=0) for crisp 31,250 & 921,600 baud timing. */
    CCM_CSCDR1 &= ~0x7Fu;

    /* LPUART8 31,250 baud DIN MIDI on SD_B0_04 (TX) / SD_B0_05 (RX). */
    IOMUXC_SW_MUX_CTL_PAD_GPIO_SD_B0_04 = 2u;
    IOMUXC_SW_PAD_CTL_PAD_GPIO_SD_B0_04 = 0x010B0u;
    IOMUXC_LPUART8_TX_SELECT_INPUT = 0u;
    IOMUXC_SW_MUX_CTL_PAD_GPIO_SD_B0_05 = 2u;
    IOMUXC_SW_PAD_CTL_PAD_GPIO_SD_B0_05 = 0x070B0u;
    IOMUXC_LPUART8_RX_SELECT_INPUT = 0u;

    uint32_t cscdr1 = CCM_CSCDR1;
    uint32_t uclk = ((cscdr1 & (1u << 6)) ? 24000000u : 80000000u) / ((cscdr1 & 0x3Fu) + 1u);
    uint32_t sbr = (uclk + 250000u) / 500000u; /* OSR=15 (16x): uclk / (16 * 31250) */
    if (sbr == 0u) sbr = 1u;

    LPUART8_CTRL = 0u;
    LPUART8_BAUD = (15u << 24) | (sbr & 0x1FFFu);
    LPUART8_STAT = 0xC01FC000u;
    LPUART8_CTRL = LPUART_CTRL_TE | LPUART_CTRL_RE;
    din_midi_reset(&g_din_midi);
}

void board_din_midi_poll(board_midi_cb_t cb) {
    uint32_t st = LPUART8_STAT;
    if (st & (LPUART_STAT_OR | LPUART_STAT_FE | LPUART_STAT_NF | LPUART_STAT_PF)) {
        LPUART8_STAT = LPUART_STAT_OR | LPUART_STAT_FE | LPUART_STAT_NF | LPUART_STAT_PF;
    }
    for (unsigned n = 0; n < 16u && (((LPUART8_WATER >> 24) & 0x7u) != 0u); n++) {
        uint8_t b = (uint8_t)(LPUART8_DATA & 0xFFu);
        din_midi_feed_byte(&g_din_midi, b, cb);
    }
}

void board_init_io(void) {
    IOMUXC_GPR_GPR26 = 0; IOMUXC_GPR_GPR27 = 0; IOMUXC_GPR_GPR28 = 0; IOMUXC_GPR_GPR29 = 0;

    /* Hold analog outputs muted during boot:
     *   GPIO_B0_00    (GPIO2_IO00) = LOW  -> Main Out muted / PCM1789 held in reset (active-HIGH unmute)
     *   GPIO_AD_B0_03 (GPIO1_IO03) = HIGH -> Headphone Out muted (active-LOW unmute) */
    IOMUXC_SW_MUX_CTL_PAD_GPIO_B0_00 = 0x15u;
    IOMUXC_SW_PAD_CTL_PAD_GPIO_B0_00 = 0x010B0u;
    GPIO2_DR   &= ~(1u << 0);
    GPIO2_GDIR |=  (1u << 0);

    IOMUXC_SW_MUX_CTL_PAD_GPIO_AD_B0_03 = 0x15u;
    IOMUXC_SW_PAD_CTL_PAD_GPIO_AD_B0_03 = 0x010B0u;
    GPIO1_DR   |=  (1u << 3);
    GPIO1_GDIR |=  (1u << 3);

    /* Footswitch B (middle) complementary SPDT poles:
     *   GPIO_AD_B1_05 = GPIO1_IO21: active-LOW  (1 = released, 0 = pressed)
     *   GPIO_AD_B0_04 = GPIO1_IO04: active-HIGH (0 = released, 1 = pressed, hardware BOOT_MODE0) */
    IOMUXC_SW_MUX_CTL_PAD_GPIO_AD_B1_05 = 0x15u;
    IOMUXC_SW_PAD_CTL_PAD_GPIO_AD_B1_05 = 0x070B0u;
    GPIO1_GDIR &= ~(1u << 21);
    IOMUXC_SW_MUX_CTL_PAD_GPIO_AD_B0_04 = 0x15u;
    IOMUXC_SW_PAD_CTL_PAD_GPIO_AD_B0_04 = 0x030B0u;
    GPIO1_GDIR &= ~(1u << 4);

    /* Enable ik125 (MIMXRT1011) front-panel MCU early via Q11/TP79 (GPIO_B1_10 = GPIO2_IO26, active-HIGH)
     * so it boots in parallel with SDRAM + codec initialization. */
    IOMUXC_SW_MUX_CTL_PAD_GPIO_B1_10 = 0x15u;
    IOMUXC_SW_PAD_CTL_PAD_GPIO_B1_10 = 0x010B0u;
    GPIO2_DR   |=  (1u << 26);
    GPIO2_GDIR |=  (1u << 26);

    ik129_din_midi_init();
    board_delay_ms(10);
}

void board_led_set_rgb15(int led, uint8_t r, uint8_t g, uint8_t b) { (void)led; (void)r; (void)g; (void)b; }
void board_led_pwm_tick(void) {}
void board_led_set(int led, int r, int g, int b) { (void)led; (void)r; (void)g; (void)b; }
void board_led_set_dc(int led, int r, int g, int b) { (void)led; (void)r; (void)g; (void)b; }
void board_led_color_idx(int led, uint8_t color_idx) { (void)led; (void)color_idx; }

void board_read_controls(board_controls_t *out) {
    out->bass = 0.5f;
    out->mid = 0.5f;
    out->treble = 0.5f;
    out->volume = 1.0f;
    out->stomp_pressed = (((GPIO1_PSR & (1u << 21)) == 0u) && ((GPIO1_PSR & (1u << 4)) != 0u)) ? 1 : 0;
    out->alt_pressed = 0;
}

static void ik129_safe_reset(void) {
    __asm__ volatile("cpsid i" ::: "memory");
    ik125_panel_shutdown(0);
    GPIO2_DR &= ~(1u << 0);
    GPIO1_DR |=  (1u << 3);
    __asm__ volatile("dsb" ::: "memory");
    SCB_AIRCR = 0x05FA0004u;
    __asm__ volatile("dsb\nisb" ::: "memory");
    for (;;) {}
}

void board_fault_isr(void)      { ik129_safe_reset(); }
void board_unexpected_isr(void) { ik129_safe_reset(); }

/* Relocated DTCM vector table shared by SAI1, UAC2 USB1, and LPUART1 (ik125). */
#define SCB_VTOR_REG  (*(volatile uint32_t *)0xE000ED08u)
#define NVIC_IPR_BASE ((volatile uint8_t *)0xE000E400u)
static uint32_t g_vtor[176] __attribute__((section(".dtcm"), aligned(1024)));

static void board_default_isr(void) {}

void board_vectors_install(void) {
    if (SCB_VTOR_REG == (uint32_t)g_vtor) return;
    g_vtor[0] = 0x2005FF00u;
    for (int i = 1; i < 16; i++) g_vtor[i] = (uint32_t)board_default_isr;
    for (int i = 2; i <= 6; i++) g_vtor[i] = (uint32_t)board_fault_isr;
    for (int i = 16; i < 176; i++) g_vtor[i] = (uint32_t)board_unexpected_isr;
    SCB_VTOR_REG = (uint32_t)g_vtor;
    __asm__ volatile("dsb\nisb" ::: "memory");
}

void board_irq_attach(unsigned irq, void (*isr)(void), uint8_t prio) {
    if (irq >= 160u || !isr) return;
    board_vectors_install();
    g_vtor[16u + irq] = (uint32_t)isr;
    NVIC_IPR_BASE[irq] = prio;
    __asm__ volatile("dsb\nisb" ::: "memory");
}

static void board_rom_boot(uint32_t arg) {
    ik125_panel_shutdown(0);
    codec_shutdown();
    USB1_USBCMD &= ~USB_USBCMD_RS;
    board_delay_ms(60);
    for (uint32_t i = 0; i < 8u; i++) {
        ((volatile uint32_t *)0xE000E180u)[i] = 0xFFFFFFFFu;
        ((volatile uint32_t *)0xE000E280u)[i] = 0xFFFFFFFFu;
    }
    *(volatile uint32_t *)0xE000E010u = 0u;
    *(volatile uint32_t *)0xE000ED08u = 0x00200000u;
    __asm__ volatile("dsb\nisb" ::: "memory");
    {
        typedef struct { uint32_t version; const char *copyright; void (*runBootloader)(void *arg); } tree_t;
        const tree_t *tree = *(const tree_t *const *)0x0020001Cu;
        static uint32_t rom_arg;
        if (tree && tree->runBootloader) {
            rom_arg = arg;
            tree->runBootloader(&rom_arg);
        }
    }
    ik129_safe_reset();
}

void board_reboot_to_sdp(void) {
    board_rom_boot(0xEB110000u);
}

void board_reboot_to_flash(void) {
    ik125_panel_shutdown(1);
    codec_shutdown();
    USB1_USBCMD &= ~USB_USBCMD_RS;
    board_delay_ms(120);
    ik129_safe_reset();
}
