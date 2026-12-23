/* The natives the screen adapter calls. */
#include "natives.h"

long screen_draw(int x, int y)
{
    return (long) x + y;
}

long screen_mark(int x, int step, long next)
{
    return (long) x * step + next;
}
