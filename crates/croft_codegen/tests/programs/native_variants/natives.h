#ifndef NATIVES_H
#define NATIVES_H

#include "program.h"

int lamp_light(long mode);
void lamp_bulb(long mode, lamp_Bulb *out);
int lamp_dial(void);

#endif
