/* USB1 role driver for TONEX Pedal (ik129): USB-B device-only (5-pin DIN MIDI handles controllers). */

#include "usb_role.h"

static const usb_host_info_t g_ik129_host_empty;

void usb_host_start(usb_host_midi_cb_t on_midi) { (void)on_midi; }
void usb_host_stop(void) {}
void usb_host_poll(void) {}
int usb_host_attached(void) { return 0; }
uint32_t usb_host_midi_generation(void) { return 0u; }
int usb_host_midi_send(uint8_t cin, uint8_t b0, uint8_t b1, uint8_t b2) { (void)cin; (void)b0; (void)b1; (void)b2; return 0; }
const usb_host_info_t *usb_host_info(void) { return &g_ik129_host_empty; }

void usb_role_init(usb_audio_rx_cb_t on_audio_rx, usb_audio_tx_cb_t on_audio_tx,
                   usb_midi_rx_cb_t on_pc_midi, usb_host_midi_cb_t on_controller_midi) {
    (void)on_controller_midi;
    usb_dev_init(on_audio_rx, on_audio_tx, on_pc_midi);
}

void usb_role_poll(void) {
    usb_dev_poll();
}

int usb_role_is_host(void) {
    return 0;
}
