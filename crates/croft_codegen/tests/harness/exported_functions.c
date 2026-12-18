/* Calls the functions the unused_operations program exports, which nothing
   in the program calls, as C outside a program may. The test checks they're
   still in program.c and give what they should. */
#include <stdio.h>
#include "program.h"

int croft_program_main(int argc, char **argv);

int main(int argc, char **argv)
{
    croft_int weight;
    croft_int reading;
    croft_program_main(argc, argv);
    Docks_weigh(4, &weight);
    Docks_Scales_reading(4, &reading);
    printf("weigh %ld\nreading %ld\n", (long) weight, (long) reading);
    return 0;
}
