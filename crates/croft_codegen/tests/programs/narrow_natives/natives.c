/* The natives the cranes adapter calls, in plain C. */
#include "natives.h"

long crane_lift(unsigned char bay, signed char tier, int weight, unsigned int length)
{
    return (long) bay + tier + weight + (long) length;
}

long crane_mark(int mark)
{
    return (long) mark * 2;
}

long crane_count(long bay)
{
    return bay + 1;
}

long crane_note(long seal, long distance, long three, long next)
{
    return seal + distance + three + next;
}

long crane_row(unsigned char row, unsigned char rows)
{
    return (long) row * rows;
}
