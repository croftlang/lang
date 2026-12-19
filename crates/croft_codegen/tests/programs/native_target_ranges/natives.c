/* The natives the screen adapter calls. Each whole number is declared
   with the type program.h names for it, so this one file builds for both
   targets, though `x` is a byte on one and 16 bits on the other where
   `int` has 16 bits. */
#include "program.h"

void screen_draw(screen_draw_x x, screen_draw_y y, croft_int *out)
{
    *out = (croft_int)x + y;
}

void screen_mark(screen_mark_x x, screen_mark_argument_2 step, screen_mark_argument_3 next,
    croft_int *out)
{
    *out = (croft_int)x * step + next;
}
