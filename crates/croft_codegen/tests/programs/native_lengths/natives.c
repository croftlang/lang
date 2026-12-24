/* A line longer than the shared string (32 characters) and the shared
   `Bytes` (64), so a value kept in either is seen cut short. */
#include <string.h>
#include "natives.h"

static const char text[] = "look under well and look under cart, and then a good deal more than that, so it runs past a hundred characters";

const char *long_text(void)
{
    return text;
}

long long_bytes(unsigned char *out, long room)
{
    long n = (long) strlen(text);

    if (n > room) {
        n = room;
    }

    memcpy(out, text, (size_t) n);
    return n;
}

int ended(void)
{
    return 0;
}
