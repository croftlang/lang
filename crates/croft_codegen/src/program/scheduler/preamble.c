/* What a task's step gives back: it finished, it paused before a port
   call, or it's waiting on a channel, a socket or the time. A turn in
   which every task waits and no channel moves leaves the tasks stalled.
   When none of them is waiting on a socket or the time either, a channel
   with nothing in it gives back None, since no task is left that could
   send. */
#define CROFT_TASK_DONE 0
#define CROFT_TASK_PAUSED 1
#define CROFT_TASK_WAITING 2

static croft_bool croft_tasks_stalled = 0;
static croft_bool croft_tasks_moved = 0;

/* Sockets are waited on with poll, on machines that have it. Elsewhere
   there are no sockets to wait on. Tasks wait together through epoll on
   Linux and kqueue on macOS and the BSDs, which only report the sockets
   that are ready, however many are waiting. */
#include <time.h>
#if (defined(__unix__) || defined(__unix) || defined(__APPLE__)) && !defined(__MINT__) && !defined(__wasi__)
#define CROFT_HAS_POLL
#include <poll.h>
#include <stdio.h>
#if defined(__linux__)
#define CROFT_HAS_EPOLL
#include <sys/epoll.h>
#include <unistd.h>
#elif defined(__APPLE__) || defined(__FreeBSD__) || defined(__NetBSD__) || defined(__OpenBSD__)
#define CROFT_HAS_KQUEUE
#include <sys/types.h>
#include <sys/event.h>
#include <sys/time.h>
#endif
#endif

/* Milliseconds on a steady clock, for deadlines: POSIX's monotonic clock,
   or C89's clock on machines without it. The count wraps around, so
   deadlines are compared through CROFT_PAST. */
croft_ms croft_tasks_clock(void)
{
#ifdef CROFT_HAS_POLL
    struct timespec now;

    clock_gettime(CLOCK_MONOTONIC, &now);
    return (croft_ms) now.tv_sec * 1000UL + (croft_ms) (now.tv_nsec / 1000000L);
#else
    unsigned long ticks = (unsigned long) clock();

    return (croft_ms) (ticks / CLOCKS_PER_SEC * 1000UL + ticks % CLOCKS_PER_SEC * 1000UL / CLOCKS_PER_SEC);
#endif
}

/* How many milliseconds are left until `deadline`: 0 once it's past, and
   at most about eleven days, so it fits in poll's int. */
static int croft_tasks_until(croft_ms deadline)
{
    croft_ms now = croft_tasks_clock();

    if ((long) (now - deadline) >= 0) {
        return 0;
    }
    if (deadline - now > 1000000000UL) {
        return 1000000000;
    }
    return (int) (deadline - now);
}

/* Waits for `socket` alone, or only for the time when it's -1, until it's
   ready or, when `timed` is set, `deadline` passes. Holds up every task.
   What the program printed goes out first, as it does before any wait. */
static void croft_tasks_wait_alone(int socket, int events, croft_bool timed, croft_ms deadline)
{
#ifdef CROFT_HAS_POLL
    struct pollfd wait;

    wait.fd = socket;
    wait.events = (short) (((events & CROFT_WAIT_READ) ? POLLIN : 0) | ((events & CROFT_WAIT_WRITE) ? POLLOUT : 0));
    wait.revents = 0;
    fflush(stdout);
    poll(&wait, socket >= 0 ? 1 : 0, timed ? croft_tasks_until(deadline) : -1);
#else
    (void) socket;
    (void) events;
    (void) timed;
    (void) deadline;
#endif
}

