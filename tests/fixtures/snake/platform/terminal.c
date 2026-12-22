/* The natives the snake's adapters call: a screen of text on standard
   output and keys read a line at a time from standard input. */
#include <stdio.h>
#include "program.h"

#define TEXT_COLUMNS 40
#define TEXT_ROWS 24

static char cells[TEXT_ROWS][TEXT_COLUMNS];
static int used_columns = 0;
static int used_rows = 0;

void text_clear(croft_unit *out)
{
    (void) out;
    used_columns = 0;
    used_rows = 0;
}

void text_tile(text_tile_column column, text_tile_row row, snake_Tile tile, croft_unit *out)
{
    static const char shown[] = ".o@*";

    (void) out;
    cells[row][column] = shown[tile];
    if (column + 1 > used_columns) {
        used_columns = (int) column + 1;
    }
    if (row + 1 > used_rows) {
        used_rows = (int) row + 1;
    }
}

void text_score(text_score_points points, croft_unit *out)
{
    (void) out;
    printf("Score %ld\n", (long) points);
}

void text_show(croft_unit *out)
{
    int row;
    int column;

    (void) out;
    for (row = 0; row < used_rows; row++) {
        for (column = 0; column < used_columns; column++) {
            putchar(cells[row][column]);
        }
        putchar('\n');
    }
    putchar('\n');
}

void text_over(croft_string_view message, text_over_points points, croft_unit *out)
{
    (void) out;
    fwrite(message.text, 1, (size_t) message.length, stdout);
    printf(". Final score %ld\n", (long) points);
}

void keyboard_key(snake_Key *out)
{
    int c = getchar();
    int rest = c;

    while (rest != '\n' && rest != EOF) {
        rest = getchar();
    }
    switch (c) {
    case 'w': *out = snake_Key_Up; break;
    case 's': *out = snake_Key_Down; break;
    case 'a': *out = snake_Key_Left; break;
    case 'd': *out = snake_Key_Right; break;
    case 'q': case EOF: *out = snake_Key_Quit; break;
    default: *out = snake_Key_Nothing; break;
    }
}
