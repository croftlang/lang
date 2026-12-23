/* Std.Random through a xorshift32 generator, for the SeededRandom adapter.
   croft_random_between, which both of Std.Random's adapters share, is in
   between.c, written after this. */
#if defined(__unix__) || defined(__unix) || defined(__APPLE__) || defined(__MINT__)
#define CROFT_RANDOM_HAS_PROCESSES
#ifndef _POSIX_C_SOURCE
#define _POSIX_C_SOURCE 1
#endif
#endif

#include <time.h>
#include "program.h"
#include "croft_random.h"

#ifdef CROFT_RANDOM_HAS_PROCESSES
#include <sys/types.h>
#include <unistd.h>
#endif

/* Keeps a number to its lowest 32 bits, where an unsigned long has more. */
#define CROFT_RANDOM_BITS 0xFFFFFFFFUL

/* The generator's state, which is never 0 once it's seeded. */
static unsigned long croft_random_state = 0;

#ifdef CROFT_RANDOM_HAS_PROCESSES
/* `seed` with `number` mixed in, so seeds a few bits apart, such as two
   process ids, start the generator far apart: murmur3's last step. Only
   built where there are processes, so 8-bit machines don't pay for it. */
static unsigned long croft_random_mix(unsigned long seed, unsigned long number)
{
    seed = (seed ^ number) & CROFT_RANDOM_BITS;
    seed ^= seed >> 16;
    seed = (seed * 0x85EBCA6BUL) & CROFT_RANDOM_BITS;
    seed ^= seed >> 13;
    seed = (seed * 0xC2B2AE35UL) & CROFT_RANDOM_BITS;
    seed ^= seed >> 16;

    return seed;
}
#endif

/* The next 32 random bits. The first call seeds the state from the clock
   and, where there are processes, the process id, so two runs in the same
   second still differ. A seed of 0 is swapped for a fixed number, since
   xorshift would give nothing but 0 from it. */
static unsigned long croft_random_next(void)
{
    unsigned long state;

    if (croft_random_state == 0) {
        state = ((unsigned long) time(0)) & CROFT_RANDOM_BITS;
#ifdef CROFT_RANDOM_HAS_PROCESSES
        state = croft_random_mix(croft_random_mix(0, state), (unsigned long) getpid());
#endif

        croft_random_state = state == 0 ? 2463534242UL : state;
    }

    state = croft_random_state;
    state ^= (state << 13) & CROFT_RANDOM_BITS;
    state ^= state >> 17;
    state ^= (state << 5) & CROFT_RANDOM_BITS;

    croft_random_state = state;

    return state;
}
