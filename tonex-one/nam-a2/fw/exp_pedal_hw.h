#ifndef TONEX_EXP_PEDAL_HW_H
#define TONEX_EXP_PEDAL_HW_H

#ifdef TONEX_PEDAL_IK129
void exp_pedal_hw_init(void);
/* Non-blocking 100 Hz poll. Returns 1 and writes *pos_out (0.0..1.0) on movement. */
int  exp_pedal_hw_poll(float *pos_out);
#else
static inline void exp_pedal_hw_init(void) {}
static inline int  exp_pedal_hw_poll(float *pos_out) { (void)pos_out; return 0; }
#endif

#endif /* TONEX_EXP_PEDAL_HW_H */
