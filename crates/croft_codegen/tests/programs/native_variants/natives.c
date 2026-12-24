#include "natives.h"

/* The mode the light was last asked for, which `lamp_dial` reads. */
static long last_mode;

/* Gives back `Bright`, unless `mode` is 1, which asks for a number past
   the variants. */
int lamp_light(long mode)
{
    last_mode = mode;
    return mode == 1 ? 9 : 2;
}

/* Fills `out` with a dim bulb, unless `mode` is 2, which asks for a light
   past the variants. */
void lamp_bulb(long mode, lamp_Bulb *out)
{
    out->light = mode == 2 ? 7 : 1;
    out->watts = 40;
}

/* Gives back `Off`, unless the light was last asked for with mode 3. */
int lamp_dial(void)
{
    return last_mode == 3 ? 4 : 0;
}
