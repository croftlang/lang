#ifndef DESKTOP_H
#define DESKTOP_H

/* A header for another machine, beside screen.c: it declares no native
   the program calls, so program.c doesn't include it, and nothing it
   declares, such as `screen_speed`, the name Croft gives the module's
   state `speed`, makes Croft rename its own. */
#include <SDL.h>

extern SDL_Window *screen_speed;
void screen_flip(void);

#endif
