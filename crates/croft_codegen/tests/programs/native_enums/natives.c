/* The natives the lamp adapter calls. A plain enum comes as its number,
   and program.h names each one. */
#include "program.h"

static Signals_Light shown = Signals_Light_Off;

void lamp_show(Signals_Light light, const Signals_Flash *flash, croft_int *out)
{
    shown = light;

    if (flash->tag == Signals_Flash_Blinking) {
        *out = light * 10 + flash->as.Blinking.times;
        return;
    }

    *out = light * 10;
}

void lamp_last(Signals_Light *out)
{
    *out = shown;
}
