/* The natives the lamp adapter calls. Each is built only when program.h
   says the program calls it, so the one it never calls is left out. */
#include "program.h"
#include "natives.h"

#ifdef CROFT_USES_lamp_light
long lamp_light(int level)
{
    return level * 6L;
}
#endif

#ifdef CROFT_USES_lamp_dim
/* The program never calls `lamp_dim`, so this isn't built. Nothing
   declares `lamp_unbuilt`, so building it would fail. */
long lamp_dim(int level)
{
    return lamp_unbuilt(level);
}
#endif
