/* Explicit QSPI flash ownership state machine (shared with fw/tests/test_flash_owner.c).
 * Separates resource ownership (QSPI / codec I2C pins / g_fw_sec_buf) from visual LED cues. */
#ifndef TONEX_FLASH_OWNER_H
#define TONEX_FLASH_OWNER_H

#include <stdint.h>

typedef enum {
    FLASH_IDLE = 0,
    FLASH_COMPARE,
    FLASH_BACKUP,
    FLASH_INSTALL,
    FLASH_INSTALL_FINALIZE,
    FLASH_PERSIST
} flash_owner_t;

typedef struct {
    uint8_t owner;          /* flash_owner_t */
    uint8_t pending_reboot; /* 0 = none, 1 = SDP, 2 = Flash */
} flash_owner_state_t;

static inline flash_owner_t flash_owner_get(const flash_owner_state_t *s) {
    return (flash_owner_t)s->owner;
}

static inline int flash_owner_is_busy(const flash_owner_state_t *s) {
    return s->owner != (uint8_t)FLASH_IDLE || s->pending_reboot != 0u;
}

static inline int flash_owner_try_acquire(flash_owner_state_t *s, flash_owner_t next) {
    if (next == FLASH_IDLE || next == FLASH_INSTALL_FINALIZE) return 0;
    if (s->owner != (uint8_t)FLASH_IDLE || s->pending_reboot != 0u) return 0;
    s->owner = (uint8_t)next;
    return 1;
}

static inline int flash_owner_release(flash_owner_state_t *s, flash_owner_t expected) {
    if (expected == FLASH_IDLE || s->owner != (uint8_t)expected) return 0;
    s->owner = (uint8_t)FLASH_IDLE;
    return 1;
}

/* Narrowly scoped transition for FLASH_WRITE_END action 1 initial bank creation. */
static inline int flash_owner_begin_finalize(flash_owner_state_t *s) {
    if (s->owner != (uint8_t)FLASH_INSTALL || s->pending_reboot != 0u) return 0;
    s->owner = (uint8_t)FLASH_INSTALL_FINALIZE;
    return 1;
}

static inline int flash_owner_end_finalize(flash_owner_state_t *s) {
    if (s->owner != (uint8_t)FLASH_INSTALL_FINALIZE) return 0;
    s->owner = (uint8_t)FLASH_IDLE;
    return 1;
}

static inline int flash_owner_allows_persist(const flash_owner_state_t *s) {
    return (s->owner == (uint8_t)FLASH_PERSIST || s->owner == (uint8_t)FLASH_INSTALL_FINALIZE)
        && s->pending_reboot == 0u;
}

static inline int flash_owner_schedule_reboot(flash_owner_state_t *s, uint8_t mode) {
    if (mode == 0u || s->owner != (uint8_t)FLASH_IDLE) return 0;
    if (s->pending_reboot == 0u) s->pending_reboot = mode;
    return 1;
}

#endif /* TONEX_FLASH_OWNER_H */
