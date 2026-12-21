/* Calls the functions the unused_operations program exports, which nothing
   in the program calls, as C outside a program may. The test checks they're
   still in program.c and give what they should. Given an argument, it calls
   one with an argument that doesn't fit its parameter, which the function
   must stop at itself. */
#include <stdio.h>
#include <string.h>
#include "program.h"

int croft_program_main(int argc, char **argv);

int main(int argc, char **argv)
{
    croft_int weight;
    croft_int reading;
    croft_int label;
    croft_program_main(argc, argv);

    if (argc > 1 && strcmp(argv[1], "heavy") == 0) {
        docks_weigh(200, &weight);
        printf("weigh %ld\n", (long) weight);
        return 0;
    }

    if (argc > 1 && strcmp(argv[1], "long") == 0) {
        docks_label(croft_string_view_from("pallet", 6), 3, &label);
        printf("label %ld\n", (long) label);
        return 0;
    }

    if (argc > 1 && strcmp(argv[1], "seven") == 0) {
        docks_label(croft_string_view_from("ab", 2), 7, &label);
        printf("label %ld\n", (long) label);
        return 0;
    }

    docks_weigh(4, &weight);
    docks_Scales_reading(4, &reading);
    docks_label(croft_string_view_from("ab", 2), 3, &label);
    printf("weigh %ld\nreading %ld\nlabel %ld\n", (long) weight, (long) reading, (long) label);
    return 0;
}
