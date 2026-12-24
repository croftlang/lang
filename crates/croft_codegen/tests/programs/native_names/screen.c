#include <stdio.h>
#include "screen.h"

long screen_count = 40;

int screen_setup(const char *name)
{
    printf("setup %s\n", name);
    return 0;
}

void screen_clear(unsigned long color)
{
    screen_count = screen_count + 1;
    printf("clear %lu\n", color);
}

int screen_poll_events(void)
{
    return 1;
}

long screen_frames(long count, long width)
{
    printf("frames %ld %ld %ld %d\n", count, width, screen_count, screen_Speed_Fast);
    return count;
}
