#include "natives.h"

/* Fills `out` with a box that keeps every constraint, unless `mode`
   asks for one to be broken. */
static void filled(long mode, int second, shelf_Box *out)
{
    out->size.wide = mode == 1 ? 200 : 190;
    out->size.deep = mode == 2 ? 0 : 1000;
    out->label = mode == 4 && second ? 10 : 9;
    out->count = mode == 3 ? 100001L : 100000L;
}

void shelf_fill(long mode, shelf_Box *out)
{
    /* The list breaks `label`, so this box keeps it. */
    filled(mode == 4 ? 0 : mode, 0, out);
}

void shelf_fill_boxes(long mode, croft_list_shelf_Box *out)
{
    /* Only `filled` breaks the others. */
    long broken = mode == 4 ? mode : 0;

    out->length = 2;
    filled(broken, 0, &out->items[0]);
    filled(broken, 1, &out->items[1]);
}
