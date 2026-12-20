#include "tempmon.h"

COLD_TEXT static int calibration_valid(uint32_t room_count, uint32_t hot_count, uint32_t hot_temp) {
    return room_count > hot_count && hot_temp > 25u && hot_temp <= 150u;
}

COLD_TEXT uint8_t tempmon_raw_to_c(uint32_t raw, uint32_t ana1) {
    uint32_t room_count = (ana1 >> 20) & 0xFFFu;
    uint32_t hot_count = (ana1 >> 8) & 0xFFFu;
    uint32_t hot_temp = ana1 & 0xFFu;
    if (!calibration_valid(room_count, hot_count, hot_temp) || raw == 0u || raw >= 0xFFFu)
        return TEMPMON_UNAVAILABLE;

    int32_t denom = (int32_t)room_count - (int32_t)hot_count;
    int32_t num = ((int32_t)raw - (int32_t)hot_count) * ((int32_t)hot_temp - 25);
    int32_t delta = (num >= 0) ? ((num + denom / 2) / denom) : ((num - denom / 2) / denom);
    int32_t temp_c = (int32_t)hot_temp - delta;
    if (temp_c < 0) return 0u;
    if (temp_c > 126) return 126u;
    return (uint8_t)temp_c;
}

#ifndef HOST_TEST
#include "../deps/imxrt.h"

enum { INIT, WARMUP, MEASURING, WAIT, DISABLED };
static uint8_t g_state;
static uint8_t g_temp_c = TEMPMON_UNAVAILABLE;
static uint8_t g_timeouts;
static uint32_t g_ana1, g_next_tick, g_start_tick;

COLD_TEXT void tempmon_tick(uint32_t tick_count) {
    if (g_state == INIT) {
        g_ana1 = HW_OCOTP_ANA1;
        if (!calibration_valid(g_ana1 >> 20, (g_ana1 >> 8) & 0xFFFu, g_ana1 & 0xFFu)) {
            g_temp_c = TEMPMON_UNAVAILABLE;
            g_state = DISABLED;
            return;
        }
        TEMPMON_TEMPSENSE0_CLR = TEMPMON_CTRL0_POWER_DOWN;
        TEMPMON_TEMPSENSE1 = 0u; /* Single shot, no RTC clock required. */
        g_next_tick = tick_count + 2u;
        g_state = WARMUP;
    } else if (g_state == WARMUP || g_state == WAIT) {
        if ((int32_t)(tick_count - g_next_tick) < 0) return;
        TEMPMON_TEMPSENSE0_SET = TEMPMON_CTRL0_MEASURE_TEMP;
        g_start_tick = tick_count;
        g_state = MEASURING;
    } else if (g_state == MEASURING) {
        uint32_t sense = TEMPMON_TEMPSENSE0;
        uint32_t finished = sense & TEMPMON_CTRL0_FINISHED;
        if (!finished && (uint32_t)(tick_count - g_start_tick) < 50u) return;
        TEMPMON_TEMPSENSE0_CLR = TEMPMON_CTRL0_MEASURE_TEMP;
        if (finished) {
            g_temp_c = tempmon_raw_to_c((sense >> 8) & 0xFFFu, g_ana1);
            g_timeouts = 0u;
        } else if (g_timeouts < 3u) {
            g_timeouts++;
            if (g_timeouts >= 3u) g_temp_c = TEMPMON_UNAVAILABLE;
        }
        g_next_tick = tick_count + 150u;
        g_state = WAIT;
    }
}

COLD_TEXT uint8_t tempmon_temp_c(void) {
    return g_temp_c;
}
#endif
