/* The natives the lamp adapter calls. Each is built only when program.h
   says the program calls it, so the one it never calls is left out. */
#include "program.h"

#ifdef CROFT_USES_lamp_light
void lamp_light(lamp_light_level level, croft_int *out)
{
    *out = level * 6;
}
#endif

#ifdef CROFT_USES_lamp_dim
/* The program never calls `lamp_dim`, so this isn't built. Nothing
   declares `lamp_unbuilt`, so building it would fail. */
void lamp_dim(lamp_dim_level level, croft_int *out)
{
    *out = lamp_unbuilt(level);
}
#endif
