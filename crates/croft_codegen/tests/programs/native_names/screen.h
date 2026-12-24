#ifndef SCREEN_H
#define SCREEN_H

/* The same names Croft would give the module's constant, state, type and
   variant. */
#define screen_WIDTH 320
extern long screen_count;
typedef long screen_Speed;
enum { screen_Speed_Fast = 9 };

int screen_setup(const char *name);
void screen_clear(unsigned long color);
int screen_poll_events(void);
long screen_frames(long count, long width);

#endif
