/* The native both of std.random's adapters, std.seeded_random and
   std.system_random, call: a number from low to high, both included. */
#ifndef CROFT_RANDOM_H
#define CROFT_RANDOM_H

long croft_random_between(long low, long high);

#endif
