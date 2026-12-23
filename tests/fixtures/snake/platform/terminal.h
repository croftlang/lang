/* The natives the snake's adapters call, in terminal.c. A tile is its
   number in `Tile`, and a key is its number in `Key`. */
#ifndef SNAKE_TERMINAL_H
#define SNAKE_TERMINAL_H

void text_clear(void);
void text_tile(int column, int row, int tile);
void text_score(int points);
void text_show(void);
void text_over(const char *message, int points);
int keyboard_key(void);

#endif
