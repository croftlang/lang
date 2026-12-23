/* The natives the lamp adapter calls. A plain enum comes as its number,
   and program.h names each one. An enum with fields comes by pointer. */
#ifndef LAMP_NATIVES_H
#define LAMP_NATIVES_H
#include "program.h"

long lamp_show(int light, const signals_Flash *flash);
int lamp_last(void);

#endif
