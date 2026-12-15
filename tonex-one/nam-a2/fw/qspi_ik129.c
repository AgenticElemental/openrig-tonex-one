/* Strictly RAM-only QSPI stub for TONEX Pedal (ik129): never touches QSPI NOR flash. */

#include "qspi_ro.h"
#include "../deps/imxrt.h"
#include <stddef.h>

extern void *memset(void *dst, int c, size_t n);

static qspi_ro_info_t g_ik129_qspi_disabled;
static uint8_t g_ik129_fcb_zero[512];

void qspi_ro_alloc_buffers(void) {}
void qspi_ro_reclaim_pins(void) {}

int qspi_ro_init(qspi_ro_info_t *out_info) {
    if (out_info) memset(out_info, 0, sizeof(*out_info));
    return 0;
}

int qspi_ro_set_mode(uint8_t mode) { (void)mode; return 0; }
uint8_t qspi_ro_get_mode(void) { return 0u; }
void qspi_ro_get_sr(uint8_t out_sr[3]) { if (out_sr) { out_sr[0] = out_sr[1] = out_sr[2] = 0u; } }
int qspi_ro_quick_probe(uint32_t *diff_off, uint32_t *w1, uint32_t *w2) { (void)diff_off; (void)w1; (void)w2; return 0; }

void qspi_ro_pack_diag(uint8_t out32[32], uint8_t fw_maj, uint8_t fw_min, uint8_t fw_pat,
                       uint8_t tried_mask, uint8_t fail_stage, uint32_t diff_off, uint32_t w1, uint32_t w2) {
    (void)fw_maj; (void)fw_min; (void)fw_pat; (void)tried_mask; (void)fail_stage;
    (void)diff_off; (void)w1; (void)w2;
    if (out32) memset(out32, 0, 32u);
}

void rom_enter_serial_downloader(void) {
    typedef struct { uint32_t version; const char *copyright; void (*runBootloader)(void *arg); } rom_tree_t;
    const rom_tree_t *tree = *(const rom_tree_t *const *)0x0020001Cu;
    static uint32_t arg = 0xEB110000u;
    if (tree && tree->runBootloader) tree->runBootloader(&arg);
    SCB_AIRCR = 0x05FA0004u;
    for (;;) {}
}

const qspi_ro_info_t *qspi_ro_get_info(void) { return &g_ik129_qspi_disabled; }
const uint8_t *qspi_get_fcb_512(void) { return g_ik129_fcb_zero; }
int qspi_is_openrig_installed(void) { return 0; }
int qspi_ro_read(uint32_t offset, uint8_t *dst, uint32_t len) { (void)offset; (void)dst; (void)len; return 0; }
int qspi_ro_read_alt(uint32_t offset, uint8_t *dst, uint32_t len, uint8_t alt) { (void)offset; (void)dst; (void)len; (void)alt; return 0; }
void qspi_ro_pause_us(uint32_t us) { (void)us; }
int qspi_write_sector_verified(uint32_t offset, const uint8_t *data, uint32_t len) { (void)offset; (void)data; (void)len; return 0; }
/* RAM-only board: writes are never allowed, whatever main.c passes. */
void qspi_ro_allow_writes(int allow) { (void)allow; }

int qspi_sha256_range(uint32_t start, uint32_t len, uint8_t out_digest[32], void (*keepalive_cb)(void)) {
    (void)start; (void)len; (void)out_digest; (void)keepalive_cb;
    return 0;
}

int qspi_sha256_range_stable(uint32_t start, uint32_t len, uint8_t out_digest[32], void (*keepalive_cb)(void),
                             uint32_t *diff_off, uint32_t *w1, uint32_t *w2) {
    (void)start; (void)len; (void)out_digest; (void)keepalive_cb;
    (void)diff_off; (void)w1; (void)w2;
    return 0;
}

int qspi_ro_sha256_all(uint8_t out_digest[32], void (*keepalive_cb)(void)) {
    (void)out_digest; (void)keepalive_cb;
    return 0;
}

int qspi_ro_sha256_all_stable(uint8_t out_digest[32], void (*keepalive_cb)(void),
                              uint32_t *diff_off, uint32_t *w1, uint32_t *w2) {
    (void)out_digest; (void)keepalive_cb; (void)diff_off; (void)w1; (void)w2;
    return 0;
}

uint32_t qspi_crc32(const uint8_t *data, uint32_t len) {
    return ~qspi_crc32_update(0xFFFFFFFFu, data, len);
}

uint32_t qspi_crc32_update(uint32_t state, const uint8_t *data, uint32_t len) {
    uint32_t crc = state;
    for (uint32_t i = 0; i < len; i++) {
        crc ^= (uint32_t)data[i];
        for (int b = 0; b < 8; b++) {
            uint32_t mask = (uint32_t)-(int32_t)(crc & 1u);
            crc = (crc >> 1) ^ (0xEDB88320u & mask);
        }
    }
    return crc;
}
