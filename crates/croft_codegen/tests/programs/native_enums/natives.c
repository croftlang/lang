/* The natives the lamp adapter calls. */
#include "natives.h"

static int shown = signals_Light_Off;

long lamp_show(int light, const signals_Flash *flash)
{
    shown = light;

    if (flash->tag == signals_Flash_Blinking) {
        return light * 10L + flash->as.Blinking.times;
    }

    return light * 10L;
}

int lamp_last(void)
{
    return shown;
}
