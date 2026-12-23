/* The natives the shelf's adapters call. Each takes and gives back plain
   C values, as natives.h declares them. */
#include <string.h>
#include "program.h"
#include "natives.h"

static int was_reset = 0;
static int some = 0;

void shelf_reset(void)
{
    was_reset = 1;
}

/* Any number but 0 is true. */
int shelf_ready(void)
{
    return was_reset ? 2 : 0;
}

long shelf_scaled(int count)
{
    return count * 1000L;
}

int shelf_next_light(int light)
{
    return light + 1;
}

/* How long the name is, so a copy that lost its NUL shows. */
long shelf_greet(const char *name)
{
    return (long) strlen(name) * 10 + (name[3] == '\0');
}

long shelf_title_length(const char *title)
{
    return (long) strlen(title);
}

const char *shelf_name(void)
{
    return "Sam";
}

/* Longer than the result's `Length`, so it's cut. */
const char *shelf_short_name(void)
{
    return "Scientists";
}

/* No string at all gives the empty one. */
const char *shelf_no_name(void)
{
    return 0;
}

long shelf_sum(const unsigned char *data, long length)
{
    long total = 0;
    long index;

    for (index = 0; index < length; index++) {
        total += data[index];
    }

    return total;
}

/* Writes the bytes 1, 2, 3 and on, up to `most` and the room there is,
   and says there were none when asked for one. */
long shelf_fill(long most, unsigned char *out, long room)
{
    long index;

    some = most > 1;

    for (index = 0; index < most && index < room; index++) {
        out[index] = (unsigned char) (index + 1);
    }

    return index;
}

int shelf_filled_some(void)
{
    return some;
}

long shelf_area(const shelf_Box *box)
{
    return box->wide * box->high;
}

void shelf_bigger(const shelf_Box *box, shelf_Box *out)
{
    out->wide = box->wide * 2;
    out->high = box->high * 2;
}
