/* Std.Time through C89's time and localtime, for the SystemClock adapter.
   It waits and measures with POSIX's steady clock, which Linux declares
   only for POSIX programs, or with C89's clock on machines without it. */
#if (defined(__unix__) || defined(__unix) || defined(__APPLE__)) && !defined(__MINT__) && !defined(__wasi__)
#define CROFT_STEADY_CLOCK
#if defined(__linux__) && !defined(_POSIX_C_SOURCE)
#define _POSIX_C_SOURCE 200112L
#endif
#endif

#include <stdio.h>
#include <time.h>
#include "program.h"

/* Milliseconds on a steady clock, which counts forward and wraps around. */
static unsigned long steady_milliseconds(void)
{
#ifdef CROFT_STEADY_CLOCK
    struct timespec now;

    clock_gettime(CLOCK_MONOTONIC, &now);

    return (unsigned long) now.tv_sec * 1000UL + (unsigned long) (now.tv_nsec / 1000000L);
#else
    unsigned long ticks = (unsigned long) clock();

    return ticks / CLOCKS_PER_SEC * 1000UL + ticks % CLOCKS_PER_SEC * 1000UL / CLOCKS_PER_SEC;
#endif
}

/* When the program first used the clock, which counts as its start. */
static unsigned long started_at;
static int started = 0;

/* Milliseconds since the program first used the clock. */
static unsigned long since_start(void)
{
    if (!started) {
        started_at = steady_milliseconds();
        started = 1;
    }

    return steady_milliseconds() - started_at;
}

/* The machine's local time, or 0 when it can't tell the time. */
static struct tm *local_time(void)
{
    time_t seconds = time(0);

    if (seconds == (time_t) -1) {
        return 0;
    }

    return localtime(&seconds);
}

void croft_time_today(std_time_Date *out)
{
    struct tm *local = local_time();

    long year;

    out->year = 1970;
    out->month = 1;
    out->day = 1;

    if (local == 0) {
        return;
    }

    year = (long) local->tm_year + 1900L;

    if (year < 1L) {
        year = 1L;
    }

    if (year > 9999L) {
        year = 9999L;
    }

    out->year = (int) year;
    out->month = local->tm_mon + 1;
    out->day = local->tm_mday;
}

void croft_time_now(std_time_Time *out)
{
    struct tm *local = local_time();

    out->hour = 0;
    out->minute = 0;
    out->second = 0;

    if (local == 0) {
        return;
    }

    out->hour = local->tm_hour;
    out->minute = local->tm_min;
    out->second = local->tm_sec > 59 ? 59 : local->tm_sec;
}

void croft_time_elapsed(croft_int *out)
{
    *out = (croft_int) (since_start() % 2147483648UL);
}

/* Waits `milliseconds`. With a scheduler, a task gives up its turn until
   the time comes, counting from when it first made the call. Without
   one, the program sleeps, after what it printed goes out, or on machines
   without POSIX's clock, checks the clock until the time comes. */
void croft_time_wait(croft_int milliseconds, croft_unit *out)
{
#ifdef CROFT_HAS_TASKS
    croft_ms deadline = croft_tasks_call_started() + (croft_ms) milliseconds;

    (void) out;
    (void) since_start();

    while (!CROFT_PAST(deadline)) {
        if (croft_tasks_wait_until(-1, 0, deadline)) {
            return;
        }
    }
#else
    unsigned long deadline = since_start() + (unsigned long) milliseconds;
#ifdef CROFT_STEADY_CLOCK
    struct timespec pause;
    unsigned long left;
#endif

    (void) out;

    while ((long) (since_start() - deadline) < 0) {
#ifdef CROFT_STEADY_CLOCK
        left = deadline - since_start();
        pause.tv_sec = (time_t) (left / 1000UL);
        pause.tv_nsec = (long) (left % 1000UL) * 1000000L;
        fflush(stdout);
        nanosleep(&pause, 0);
#endif
    }
#endif
}
