/* The natives the cranes adapter calls, in plain C. Each takes its
   numbers in the narrowest C type that holds the port's `Range`, and C
   converts what Croft passes to them. */
#ifndef CRANE_NATIVES_H
#define CRANE_NATIVES_H

long crane_lift(unsigned char bay, signed char tier, int weight, unsigned int length);
long crane_mark(int mark);
long crane_count(long bay);
long crane_note(long seal, long distance, long three, long next);
long crane_row(unsigned char row, unsigned char rows);

#endif
