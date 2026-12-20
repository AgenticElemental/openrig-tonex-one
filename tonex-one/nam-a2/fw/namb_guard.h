/* Safe wrapper around namb_parse() checking 32-bit overflow-free weight bounds and alignment
 * without modifying the shared deps/tone3000-embedded/namb/namb_reader.c junction. */
#ifndef TONEX_NAMB_GUARD_H
#define TONEX_NAMB_GUARD_H

#include <stddef.h>
#include <stdint.h>
#include "../deps/tone3000-embedded/namb/namb_reader.h"

#define NAMB_GUARD_MAGIC          0x4E414D42u
#define NAMB_GUARD_FORMAT_VERSION 1u
#define NAMB_GUARD_MODEL_OFF      80u

static inline uint16_t namb_guard_u16(const uint8_t *p) {
    return (uint16_t)((uint16_t)p[0] | ((uint16_t)p[1] << 8));
}

static inline uint32_t namb_guard_u32(const uint8_t *p) {
    return (uint32_t)p[0] | ((uint32_t)p[1] << 8) | ((uint32_t)p[2] << 16) | ((uint32_t)p[3] << 24);
}

static inline int namb_header_bounds_ok(const void *data, size_t size) {
    const uint8_t *d = (const uint8_t *)data;
    if (!d || size < NAMB_GUARD_MODEL_OFF) return 0;
    uint32_t total_size   = namb_guard_u32(d + 8);
    uint32_t weights_off  = namb_guard_u32(d + 12);
    uint32_t weight_count = namb_guard_u32(d + 16);
    if (total_size < NAMB_GUARD_MODEL_OFF || (size_t)total_size > size) return 0;
    if (weights_off > total_size || weight_count > (total_size - weights_off) / 4u) return 0;
    if ((((uintptr_t)(d + weights_off)) & 3u) != 0u) return 0;
    return 1;
}

static inline namb_status_t namb_safe_parse(const void *data, size_t size, namb_model_t *out) {
    const uint8_t *d = (const uint8_t *)data;
    if (!d || !out || size < NAMB_GUARD_MODEL_OFF) return NAMB_ERR_SIZE;
    if (namb_guard_u32(d + 0) != NAMB_GUARD_MAGIC) return NAMB_ERR_MAGIC;
    if (namb_guard_u16(d + 4) != NAMB_GUARD_FORMAT_VERSION) return NAMB_ERR_VERSION;

    uint32_t total_size   = namb_guard_u32(d + 8);
    uint32_t weights_off  = namb_guard_u32(d + 12);
    uint32_t weight_count = namb_guard_u32(d + 16);
    if (total_size < NAMB_GUARD_MODEL_OFF || (size_t)total_size > size) return NAMB_ERR_TRUNCATED;
    if (weights_off > total_size || weight_count > (total_size - weights_off) / 4u) return NAMB_ERR_RANGE;
    if ((((uintptr_t)(d + weights_off)) & 3u) != 0u) return NAMB_ERR_ALIGN;

    return namb_parse(data, size, out);
}

#endif /* TONEX_NAMB_GUARD_H */
