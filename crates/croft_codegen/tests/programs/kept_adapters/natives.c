#include <stdio.h>
#include "natives.h"

void show_label(int column, const unsigned char *text, int length, int ink, int paper)
{
    printf("label %d %.*s %d %d\n", column, length, (const char *) text, ink, paper);
}

void show_mark(int column, int ink, int paper)
{
    printf("mark %d %d %d\n", column, ink, paper);
}
