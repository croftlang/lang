/* The natives the terminal's adapters call, in plain C. */
#ifndef TERMINAL_NATIVES_H
#define TERMINAL_NATIVES_H

void terminal_write(const char *text);
long terminal_label(int count, const char *name);
void terminal_set_key(const char *character, int tile);
long terminal_count(void);

#endif
