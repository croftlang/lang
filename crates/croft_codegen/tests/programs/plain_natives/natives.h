/* The natives the shelf's adapters call, in plain C. */
#ifndef SHELF_NATIVES_H
#define SHELF_NATIVES_H
#include "program.h"

void shelf_reset(void);
int shelf_ready(void);
long shelf_scaled(int count);
int shelf_next_light(int light);
long shelf_greet(const char *name);
long shelf_title_length(const char *title);
const char *shelf_name(void);
const char *shelf_short_name(void);
const char *shelf_no_name(void);
long shelf_sum(const unsigned char *data, long length);
long shelf_fill(long most, unsigned char *out, long room);
int shelf_filled_some(void);
long shelf_area(const shelf_Box *box);
void shelf_bigger(const shelf_Box *box, shelf_Box *out);

#endif
