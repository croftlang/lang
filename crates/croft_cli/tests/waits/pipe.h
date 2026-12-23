/* The natives the pipe adapter calls, in pipe.c. */
#ifndef PIPE_H
#define PIPE_H

long pipe_read(void);
void pipe_write(long number);
void pipe_write_later(long number);

#endif
