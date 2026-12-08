/* Takes parts of a five character text that start at and past its end, and
   prints how far into the text each one starts and how long it is, so the
   test can check no part points past the end of its text. */
#include <stdio.h>
#include "croft.h"

int main(void)
{
    static const croft_int starts[] = {2, 5, 6, 70000L, 2147483646L};
    croft_string_view text;
    croft_string_view part;
    int index;
    text.text = "FIHEL";
    text.length = 5;
    for (index = 0; index < 5; index++) {
        part = croft_string_part(text, starts[index], 2147483647L);
        printf("%ld %u\n", (long) (part.text - text.text), (unsigned) part.length);
    }
    return 0;
}
