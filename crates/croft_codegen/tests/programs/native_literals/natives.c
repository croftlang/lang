/* The natives the terminal's adapters call. Each string comes as a C
   string, so one that lost its NUL shows in what's printed. */
#include <stdio.h>
#include <string.h>
#include "natives.h"

void terminal_write(const char *text)
{
    printf("%s", text);
}

long terminal_label(int count, const char *name)
{
    return count * 100L + (long) strlen(name);
}

void terminal_set_key(const char *character, int tile)
{
    printf("%s=%d %d\n", character, tile, (int) strlen(character));
}

long terminal_count(void)
{
    return 5;
}
