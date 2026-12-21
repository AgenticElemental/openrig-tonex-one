#ifndef TONEX_DSP_BLOCK_H
#define TONEX_DSP_BLOCK_H

#include <stdint.h>

#ifdef DSP_RUNTIME_BLOCK_SIZE

#ifndef DSP_MAX_BLOCK_SIZE
#define DSP_MAX_BLOCK_SIZE 24
#endif
#ifndef DSP_DEFAULT_BLOCK_SIZE
#define DSP_DEFAULT_BLOCK_SIZE 12u
#endif

#if (DSP_MAX_BLOCK_SIZE < 4) || (DSP_MAX_BLOCK_SIZE > 48) || ((48 % DSP_MAX_BLOCK_SIZE) != 0) || ((DSP_MAX_BLOCK_SIZE % 4) != 0)
#error "DSP_MAX_BLOCK_SIZE must divide 48, be a multiple of 4, and be in [4, 48]"
#endif

extern uint32_t g_dsp_block_size;
extern uint32_t g_dsp_blk_per_ms;
extern float    g_dsp_blk_ms_scale;
extern float    g_dsp_blk_inv;

#define DSP_BLOCK_SIZE   ((int)g_dsp_block_size)
#define DSP_BLK_MS_SCALE (g_dsp_blk_ms_scale)
#define DSP_BLK_PER_MS   (g_dsp_blk_per_ms)
#define DSP_BLK_INV      (g_dsp_blk_inv)

static inline int dsp_block_size_valid(uint32_t blk) {
    return (blk <= (uint32_t)DSP_MAX_BLOCK_SIZE) &&
           (blk == 4u || blk == 8u || blk == 12u || blk == 24u);
}

uint32_t dsp_block_set_runtime(uint32_t blk);

#else

#ifndef DSP_BLOCK_SIZE
#define DSP_BLOCK_SIZE 48
#endif
#define DSP_MAX_BLOCK_SIZE DSP_BLOCK_SIZE

#if (DSP_BLOCK_SIZE < 4) || (DSP_BLOCK_SIZE > 48) || ((48 % DSP_BLOCK_SIZE) != 0) || ((DSP_BLOCK_SIZE % 4) != 0)
#error "DSP_BLOCK_SIZE must divide 48, be a multiple of 4, and be in [4, 48] (4, 8, 12, 24, or 48)"
#endif

#define DSP_BLK_MS_SCALE ((float)DSP_BLOCK_SIZE * (1.0f / 48.0f))
#define DSP_BLK_PER_MS   (48u / (uint32_t)DSP_BLOCK_SIZE)
#define DSP_BLK_INV      (1.0f / (float)DSP_BLOCK_SIZE)

#endif

static inline uint8_t dsp_block_supported_mask(void) {
#ifdef DSP_RUNTIME_BLOCK_SIZE
    uint8_t m = 0u;
    if (DSP_MAX_BLOCK_SIZE >= 4)  m |= 0x01u;
    if (DSP_MAX_BLOCK_SIZE >= 8)  m |= 0x02u;
    if (DSP_MAX_BLOCK_SIZE >= 12) m |= 0x04u;
    if (DSP_MAX_BLOCK_SIZE >= 24) m |= 0x08u;
    return m;
#else
    switch ((uint32_t)DSP_BLOCK_SIZE) {
        case 4u:  return 0x01u;
        case 8u:  return 0x02u;
        case 12u: return 0x04u;
        case 24u: return 0x08u;
        default:  return 0x10u;
    }
#endif
}

static inline float dsp_decay_92(void) {
    switch ((uint32_t)DSP_BLOCK_SIZE) {
        case 4u:  return 0.99308f;
        case 8u:  return 0.98621f;
        case 12u: return 0.97938f;
        case 24u: return 0.95917f;
        default:  return 0.92f;
    }
}

static inline float dsp_decay_85(void) {
    switch ((uint32_t)DSP_BLOCK_SIZE) {
        case 4u:  return 0.98655f;
        case 8u:  return 0.97328f;
        case 12u: return 0.96018f;
        case 24u: return 0.92195f;
        default:  return 0.85f;
    }
}

static inline float dsp_decay_94(void) {
    switch ((uint32_t)DSP_BLOCK_SIZE) {
        case 4u:  return 0.99485f;
        case 8u:  return 0.98973f;
        case 12u: return 0.98465f;
        case 24u: return 0.96954f;
        default:  return 0.94f;
    }
}

static inline float dsp_decay_995(void) {
    switch ((uint32_t)DSP_BLOCK_SIZE) {
        case 4u:  return 0.999582f;
        case 8u:  return 0.999165f;
        case 12u: return 0.998748f;
        case 24u: return 0.997497f;
        default:  return 0.995f;
    }
}

static inline float dsp_decay_90(void) {
    switch ((uint32_t)DSP_BLOCK_SIZE) {
        case 4u:  return 0.99126f;
        case 8u:  return 0.98259f;
        case 12u: return 0.97400f;
        case 24u: return 0.94868f;
        default:  return 0.90f;
    }
}

static inline float dsp_decay_99933(void) {
    switch ((uint32_t)DSP_BLOCK_SIZE) {
        case 4u:  return 0.9999441f;
        case 8u:  return 0.9998883f;
        case 12u: return 0.9998325f;
        case 24u: return 0.9996650f;
        default:  return 0.99933f;
    }
}

#endif
