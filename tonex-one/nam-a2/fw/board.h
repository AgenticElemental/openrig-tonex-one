#ifndef TONEX_BOARD_H
#define TONEX_BOARD_H

#include <stdint.h>

typedef enum {
    LED_BASS = 0,
    LED_MID  = 1,
    LED_TREB = 2,
    LED_ALT  = 3
} tonex_led_t;

typedef struct {
    float bass;     /* 0.0 .. 1.0 */
    float mid;      /* 0.0 .. 1.0 */
    float treble;   /* 0.0 .. 1.0 */
    float volume;   /* 0.0 .. 1.0 */
    int   stomp_pressed; /* 1 when stomp footswitch is held down */
    int   alt_pressed;   /* 1 when physical ALT button (SD_B1_04) is held down */
} board_controls_t;

/* Which pedal a build is for (exp/tonex-pedal). Each board file (board.c, board_ik129.c) describes
 * its own; PING reports the id (byte 23) and USB enumerates with the board's names, so the app,
 * the boot tools and the OS never mistake one pedal for the other. */
#define BOARD_ID_TONEX_ONE       1u
#define BOARD_ID_TONEX_PEDAL     2u  /* full-size TONEX Pedal (ik129), RAM-only */
#define BOARD_ID_TONEX_ONE_PLUS  3u  /* reserved: ToneX One+ (#36), not built yet */

typedef struct {
    uint8_t     id;           /* BOARD_ID_* */
    uint8_t     ram_only;     /* 1: never installs to flash, never saves (the app greys those out) */
    const char *usb_product;  /* USB product string: what Windows, macOS and DAWs show */
    const char *usb_serial;   /* USB serial (UAC1); UAC2 appends "-U2" (usb_dev.c) */
} board_info_t;

const board_info_t *board_info(void);

void board_init_clocks_600mhz(void);
void board_init_io(void);
void board_led_set(int led, int r, int g, int b);
void board_led_set_dc(int led, int r, int g, int b); /* 0 Hz flat DC on/off (zero PWM rail ripple) */
void board_led_set_rgb15(int led, uint8_t r, uint8_t g, uint8_t b);
void board_led_color_idx(int led, uint8_t color_idx);
void board_led_pwm_tick(void);
void board_read_controls(board_controls_t *out);
void board_delay_ms(uint32_t ms);
void board_reboot_to_sdp(void);
void board_reboot_to_flash(void); /* run the installed firmware (leaves a RAM boot) */
/* Vector-table handlers that halt with a visible LED colour instead of silently looping:
 * board_fault_isr = all LEDs blue (CPU fault), board_unexpected_isr = all LEDs magenta (unhandled IRQ). */
void board_fault_isr(void);
void board_unexpected_isr(void);

/* Vector table in DTCM (installed on first use). board_irq_attach sets an IRQ's handler and NVIC
 * priority (0x00 highest .. 0xF0); enabling it stays with the driver. */
void board_vectors_install(void);
void board_irq_attach(unsigned irq, void (*isr)(void), uint8_t prio);

typedef void (*board_midi_cb_t)(uint8_t cin, uint8_t b0, uint8_t b1, uint8_t b2);
#ifdef TONEX_PEDAL_IK129
void board_din_midi_poll(board_midi_cb_t cb);
#else
static inline void board_din_midi_poll(board_midi_cb_t cb) { (void)cb; }
#endif

static inline uint32_t board_cycles(void) {
    return *(volatile uint32_t *)0xE0001004u; /* ARM_DWT_CYCCNT */
}

#endif /* TONEX_BOARD_H */
