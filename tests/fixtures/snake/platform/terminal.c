/* The natives the snake's adapters call: a screen of text on standard
   output and keys read a line at a time from standard input. */
#include <stdio.h>
#include "program.h"
#include "terminal.h"

#define TEXT_COLUMNS 40
#define TEXT_ROWS 24

static char cells[TEXT_ROWS][TEXT_COLUMNS];
static int used_columns = 0;
static int used_rows = 0;

void text_clear(void)
{
    used_columns = 0;
    used_rows = 0;
}

void text_tile(int column, int row, int tile)
{
    static const char shown[] = ".o@*";

    cells[row][column] = shown[tile];
    if (column + 1 > used_columns) {
        used_columns = column + 1;
    }
    if (row + 1 > used_rows) {
        used_rows = row + 1;
    }
}

void text_score(int points)
{
    printf("Score %d\n", points);
}

void text_show(void)
{
    int row;
    int column;

    for (row = 0; row < used_rows; row++) {
        for (column = 0; column < used_columns; column++) {
            putchar(cells[row][column]);
        }
        putchar('\n');
    }
    putchar('\n');
}

void text_over(const char *message, int points)
{
    printf("%s. Final score %d\n", message, points);
}

int keyboard_key(void)
{
    int c = getchar();
    int rest = c;

    while (rest != '\n' && rest != EOF) {
        rest = getchar();
    }
    switch (c) {
    case 'w': return snake_Key_Up;
    case 's': return snake_Key_Down;
    case 'a': return snake_Key_Left;
    case 'd': return snake_Key_Right;
    case 'q': case EOF: return snake_Key_Quit;
    default: return snake_Key_Nothing;
    }
}
