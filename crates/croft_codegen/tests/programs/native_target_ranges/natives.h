/* The natives the screen adapter calls. `x` is up to 304 on one target
   and 240 on the other, and an `int` holds both, so one header serves
   both targets: C converts what Croft passes. */
#ifndef SCREEN_NATIVES_H
#define SCREEN_NATIVES_H

long screen_draw(int x, int y);
long screen_mark(int x, int step, long next);

#endif
