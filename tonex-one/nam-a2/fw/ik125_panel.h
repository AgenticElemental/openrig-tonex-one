#ifndef IK125_PANEL_H
#define IK125_PANEL_H

#include <stdint.h>
#include "ik125_proto.h"
#include "pedal_ui.h"

typedef struct {
    uint8_t  uart_idx;                  /* 1 = LPUART1 active, 0 = not initialized */
    uint8_t  ready;                     /* 1 after 0x0106 handshake completes */
    uint8_t  btns[IK125_NUM_BTNS];      /* 0 = pressed, 1 = released */
    int16_t  enc_delta[IK125_NUM_ENCS]; /* accumulated encoder ticks since last take */
    float    knobs[IK125_NUM_KNOBS];    /* 0.0 .. 1.0 */
    uint8_t  knobs_valid;               /* bitmask of knobs received from RT1011 */
    uint32_t tx_bytes;
    uint32_t rx_bytes;
    uint32_t rx_ok;
    uint32_t rx_crc_err;
    uint32_t rx_overruns;
} ik125_panel_state_t;

#ifdef TONEX_PEDAL_IK129
void ik125_panel_init(void);
void ik125_panel_shutdown(int power_off);
void ik125_panel_poll(void);
void ik125_panel_ui_init(const pedal_ui_host_t *host);
void ik125_panel_ui_tick(const board_controls_t *hw_ctrl, uint32_t tick_count, int skip_leds);
void ik125_panel_set_led(uint8_t led_id, uint8_t r, uint8_t g, uint8_t b);
void ik125_panel_set_led_blink(uint8_t led_id, uint8_t r, uint8_t g, uint8_t b, uint8_t on_t, uint8_t off_t);
void ik125_panel_set_display(const char *text, uint8_t scroll_mode, uint8_t align);
void ik125_panel_clear_leds(void);
int  ik125_panel_take_enc_delta(uint8_t enc_id);
const ik125_panel_state_t *ik125_panel_state(void);
void ik125_panel_set_diag_override(uint8_t active);
uint8_t ik125_panel_diag_override(void);
#else
static inline void ik125_panel_init(void) {}
static inline void ik125_panel_shutdown(int power_off) { (void)power_off; }
static inline void ik125_panel_poll(void) {}
static inline void ik125_panel_ui_init(const pedal_ui_host_t *host) { (void)host; }
static inline void ik125_panel_ui_tick(const board_controls_t *hw_ctrl, uint32_t tick_count, int skip_leds) {
    (void)hw_ctrl; (void)tick_count; (void)skip_leds;
}
static inline void ik125_panel_set_led(uint8_t led_id, uint8_t r, uint8_t g, uint8_t b) { (void)led_id; (void)r; (void)g; (void)b; }
static inline void ik125_panel_set_display(const char *text, uint8_t scroll_mode, uint8_t align) { (void)text; (void)scroll_mode; (void)align; }
#endif

#endif /* IK125_PANEL_H */
