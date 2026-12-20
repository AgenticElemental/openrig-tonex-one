#ifndef TONEX_TEMPMON_H
#define TONEX_TEMPMON_H

#include <stdint.h>
#include "cold.h"

#define TEMPMON_UNAVAILABLE 127u

COLD_CALL uint8_t tempmon_raw_to_c(uint32_t raw, uint32_t ana1);
COLD_CALL void tempmon_tick(uint32_t tick_count);
COLD_CALL uint8_t tempmon_temp_c(void);

#endif
