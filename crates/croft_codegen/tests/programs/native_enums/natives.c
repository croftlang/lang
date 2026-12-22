/* The natives the lamp adapter calls. A plain enum comes as its number,
   and program.h names each one. */
#include "program.h"

static signals_Light shown = signals_Light_Off;

void lamp_show(signals_Light light, const signals_Flash *flash, croft_int *out)
{
    shown = light;

    if (flash->tag == signals_Flash_Blinking) {
        *out = light * 10 + flash->as.Blinking.times;
        return;
    }

    *out = light * 10;
}

void lamp_last(signals_Light *out)
{
    *out = shown;
}
