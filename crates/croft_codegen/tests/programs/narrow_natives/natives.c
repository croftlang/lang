/* The natives the cranes adapter calls, each declared with the types
   program.h gives its parameters. */
#include "program.h"

void crane_lift(croft_ranged_u8 bay, croft_ranged_i8 tier, croft_ranged_i16 weight,
    croft_ranged_u16 length, croft_int *out)
{
    *out = (croft_int)bay + tier + weight + (croft_int)length;
}

void crane_mark(croft_ranged_i16 mark, croft_int *out)
{
    *out = mark * 2;
}

void crane_count(croft_int bay, croft_int *out)
{
    *out = bay + 1;
}

void crane_note(croft_int seal, croft_int distance, croft_int three, croft_int next,
    croft_int *out)
{
    *out = seal + distance + three + next;
}

void crane_row(croft_ranged_u8 row, croft_ranged_u8 rows, croft_int *out)
{
    *out = row * rows;
}
