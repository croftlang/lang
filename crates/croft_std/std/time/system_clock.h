/* The natives std.system_clock's adapters call. */
#ifndef CROFT_TIME_H
#define CROFT_TIME_H
#include "program.h"

void croft_time_today(std_time_Date *out);
void croft_time_now(std_time_Time *out);
long croft_time_elapsed(void);
void croft_time_wait(long milliseconds);

#endif
