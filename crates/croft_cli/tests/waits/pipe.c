/* A pipe the program writes to and reads from. A read on an empty pipe
   waits through the scheduler, so other tasks run meanwhile. */
#define _POSIX_C_SOURCE 200112L

#include <errno.h>
#include <fcntl.h>
#include <unistd.h>
#include "program.h"

static int ends[2];
static int opened = 0;

static void open_pipe(void)
{
    if (opened) {
        return;
    }
    if (pipe(ends) != 0) {
        croft_fail("can't open a pipe");
    }
    fcntl(ends[0], F_SETFL, fcntl(ends[0], F_GETFL) | O_NONBLOCK);
    opened = 1;
}

void pipe_read(croft_int *out)
{
    unsigned char byte;

    open_pipe();
    for (;;) {
        if (read(ends[0], &byte, 1) == 1) {
            *out = byte;
            return;
        }
        if (errno != EAGAIN && errno != EINTR) {
            croft_fail("can't read the pipe");
        }
        if (croft_tasks_wait_socket(ends[0], CROFT_WAIT_READ)) {
            return;
        }
    }
}

void pipe_write(croft_int number, croft_unit *out)
{
    unsigned char byte = (unsigned char) number;

    (void) out;
    open_pipe();
    if (write(ends[1], &byte, 1) != 1) {
        croft_fail("can't write the pipe");
    }
}

void pipe_write_later(croft_int number, croft_unit *out)
{
    unsigned char byte = (unsigned char) number;

    (void) out;
    open_pipe();
    if (fork() == 0) {
        sleep(1);
        if (write(ends[1], &byte, 1) != 1) {
            _exit(1);
        }
        _exit(0);
    }
}
