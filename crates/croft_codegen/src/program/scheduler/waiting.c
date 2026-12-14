/* The task having its turn. */
static croft_task *croft_tasks_current = 0;

/* Asks epoll or kqueue to say once when `socket` is ready, for `owner`:
   the task waiting on it, or `&croft_tasks_outside` for code outside the
   tasks. poll is told about every socket each time it waits instead. */
static void croft_tasks_watch(void *owner, int socket, int events)
{
#if defined(CROFT_HAS_EPOLL)
    struct epoll_event watch;

    if (croft_tasks_queue < 0) {
        croft_tasks_queue = epoll_create(CROFT_TASK_SLOTS + 1);
        if (croft_tasks_queue < 0) {
            croft_fail("can't watch sockets: epoll_create failed");
        }
    }
    watch.events = EPOLLONESHOT | ((events & CROFT_WAIT_READ) ? EPOLLIN : 0) | ((events & CROFT_WAIT_WRITE) ? EPOLLOUT : 0);
    watch.data.ptr = owner;
    if (epoll_ctl(croft_tasks_queue, EPOLL_CTL_MOD, socket, &watch) != 0
        && epoll_ctl(croft_tasks_queue, EPOLL_CTL_ADD, socket, &watch) != 0) {
        croft_fail("can't watch a socket: epoll_ctl failed");
    }
#elif defined(CROFT_HAS_KQUEUE)
    struct kevent watch[2];
    int count = 0;

    if (croft_tasks_queue < 0) {
        croft_tasks_queue = kqueue();
        if (croft_tasks_queue < 0) {
            croft_fail("can't watch sockets: kqueue failed");
        }
    }
    if (events & CROFT_WAIT_READ) {
        EV_SET(&watch[count], socket, EVFILT_READ, EV_ADD | EV_ONESHOT, 0, 0, owner);
        count++;
    }
    if (events & CROFT_WAIT_WRITE) {
        EV_SET(&watch[count], socket, EVFILT_WRITE, EV_ADD | EV_ONESHOT, 0, 0, owner);
        count++;
    }
    if (kevent(croft_tasks_queue, watch, count, NULL, 0, NULL) < 0) {
        croft_fail("can't watch a socket: kevent failed");
    }
#else
    (void) owner;
    (void) socket;
    (void) events;
#endif
}

/* Whether deadline `a` comes before deadline `b`, on a clock that wraps. */
#define CROFT_TASKS_SOONER(a, b) ((long) ((a) - (b)) < 0)

/* Puts the task in `slot` at `at` among the timers. */
static void croft_tasks_timer_place(croft_u16 at, croft_u16 slot)
{
    croft_tasks_timers[at] = slot;
    croft_tasks[slot].timer = (croft_u16) (at + 1);
}

/* Moves the timer at `at` up or down until the heap is in order again. */
static void croft_tasks_timer_settle(croft_u16 at)
{
    croft_u16 slot = croft_tasks_timers[at];
    croft_ms deadline = croft_tasks[slot].deadline;
    croft_u16 parent;
    unsigned long child;

    while (at > 0) {
        parent = (croft_u16) ((at - 1) / 2);
        if (!CROFT_TASKS_SOONER(deadline, croft_tasks[croft_tasks_timers[parent]].deadline)) {
            break;
        }
        croft_tasks_timer_place(at, croft_tasks_timers[parent]);
        at = parent;
    }
    /* The count never passes CROFT_TASK_SLOTS, but the walk stops at the
       array's size too, so a C compiler can see that it stays inside it. */
    for (;;) {
        child = 2UL * at + 1UL;
        if (child >= croft_tasks_timer_count || child >= CROFT_TASK_SLOTS) {
            break;
        }
        if (child + 1UL < croft_tasks_timer_count && child + 1UL < CROFT_TASK_SLOTS
            && CROFT_TASKS_SOONER(croft_tasks[croft_tasks_timers[child + 1UL]].deadline,
                                  croft_tasks[croft_tasks_timers[child]].deadline)) {
            child++;
        }
        if (!CROFT_TASKS_SOONER(croft_tasks[croft_tasks_timers[child]].deadline, deadline)) {
            break;
        }
        croft_tasks_timer_place(at, croft_tasks_timers[child]);
        at = (croft_u16) child;
    }
    croft_tasks_timer_place(at, slot);
}

/* Adds the deadline of the task in `slot` to the timers. */
static void croft_tasks_timer_add(croft_u16 slot)
{
    croft_tasks_timers[croft_tasks_timer_count] = slot;
    croft_tasks_timer_count++;
    croft_tasks_timer_settle((croft_u16) (croft_tasks_timer_count - 1));
}

/* Takes the deadline of the task in `slot` out of the timers. */
static void croft_tasks_timer_remove(croft_u16 slot)
{
    croft_u16 at = (croft_u16) (croft_tasks[slot].timer - 1);

    croft_tasks[slot].timer = 0;
    croft_tasks_timer_count--;
    if (at < croft_tasks_timer_count) {
        croft_tasks_timers[at] = croft_tasks_timers[croft_tasks_timer_count];
        croft_tasks_timer_settle(at);
    }
}

/* Lets the task `owner` take turns again: its socket is ready, or its
   deadline has passed. Code outside the tasks needs nothing: it tries its
   call again after every turn. A task woken when its socket isn't ready
   after all just waits again. */
static void croft_tasks_wake(void *owner)
{
    croft_task *task;
    croft_u16 slot;

    if (owner == (void *) &croft_tasks_outside) {
        return;
    }
    task = (croft_task *) owner;
    if (task->used && task->waiting) {
        slot = (croft_u16) (task - croft_tasks);
        task->waiting = 0;
        croft_tasks_waiting--;
        if (task->timer != 0) {
            croft_tasks_timer_remove(slot);
        }
        croft_tasks_due[croft_tasks_due_count++] = slot;
    }
}

/* The time left until the earliest deadline anything is waiting for, or
   `wait` when that's sooner. -1 for `wait` means no limit. */
static int croft_tasks_soonest(int wait)
{
    int left;

    if (croft_tasks_timer_count > 0) {
        left = croft_tasks_until(croft_tasks[croft_tasks_timers[0]].deadline);
        if (wait < 0 || left < wait) {
            wait = left;
        }
    }
    if (croft_tasks_outside_timed) {
        left = croft_tasks_until(croft_tasks_outside_deadline);
        if (wait < 0 || left < wait) {
            wait = left;
        }
    }
    return wait;
}

/* Waits up to `timeout` milliseconds, or with no limit when it's -1, and
   no longer than until the earliest deadline, for a socket the tasks or
   code outside them are waiting on. Then wakes each task whose socket is
   ready or whose deadline has passed. Before a wait that can hold the
   program up, what it printed goes out, so a server's lines show up while
   it waits for the next connection and aren't lost when it's stopped. */
static void croft_tasks_ready(int timeout)
{
    int wait = croft_tasks_soonest(timeout);
    croft_ms now;
#if !defined(CROFT_HAS_EPOLL) && !defined(CROFT_HAS_KQUEUE) && defined(CROFT_HAS_POLL)
    croft_u16 index;
    croft_task *task;
#endif
#if defined(CROFT_HAS_EPOLL)
    struct epoll_event ready[64];
    int count;
    int at;

    if (wait != 0) {
        fflush(stdout);
    }
    if (croft_tasks_queue >= 0) {
        count = epoll_wait(croft_tasks_queue, ready, 64, wait);
        for (at = 0; at < count; at++) {
            croft_tasks_wake(ready[at].data.ptr);
        }
    } else if (wait > 0) {
        poll(NULL, 0, wait);
    }
#elif defined(CROFT_HAS_KQUEUE)
    struct kevent ready[64];
    struct timespec limit;
    int count;
    int at;

    if (wait != 0) {
        fflush(stdout);
    }
    if (croft_tasks_queue >= 0) {
        limit.tv_sec = wait / 1000;
        limit.tv_nsec = (long) (wait % 1000) * 1000000L;
        count = kevent(croft_tasks_queue, NULL, 0, ready, 64, wait < 0 ? NULL : &limit);
        for (at = 0; at < count; at++) {
            croft_tasks_wake(ready[at].udata);
        }
    } else if (wait > 0) {
        poll(NULL, 0, wait);
    }
#elif defined(CROFT_HAS_POLL)
    struct pollfd waits[CROFT_TASK_SLOTS + 1];
    void *owners[CROFT_TASK_SLOTS + 1];
    unsigned int count = 0;
    unsigned int at;

    for (index = 0; index < CROFT_TASK_SLOTS; index++) {
        task = &croft_tasks[index];
        if (!task->used || !task->waiting || task->socket < 0) {
            continue;
        }
        waits[count].fd = task->socket;
        waits[count].events = (short) (((task->events & CROFT_WAIT_READ) ? POLLIN : 0) | ((task->events & CROFT_WAIT_WRITE) ? POLLOUT : 0));
        waits[count].revents = 0;
        owners[count] = task;
        count++;
    }
    if (croft_tasks_outside >= 0) {
        waits[count].fd = croft_tasks_outside;
        waits[count].events = (short) (((croft_tasks_outside_events & CROFT_WAIT_READ) ? POLLIN : 0) | ((croft_tasks_outside_events & CROFT_WAIT_WRITE) ? POLLOUT : 0));
        waits[count].revents = 0;
        owners[count] = &croft_tasks_outside;
        count++;
    }
    if (wait != 0) {
        fflush(stdout);
    }
    if ((count > 0 || wait > 0) && poll(waits, count, wait) > 0) {
        for (at = 0; at < count; at++) {
            if (waits[at].revents != 0) {
                croft_tasks_wake(owners[at]);
            }
        }
    }
#else
    (void) wait;
#endif
    if (croft_tasks_timer_count > 0) {
        now = croft_tasks_clock();
        while (croft_tasks_timer_count > 0
               && !CROFT_TASKS_SOONER(now, croft_tasks[croft_tasks_timers[0]].deadline)) {
            croft_tasks_wake(&croft_tasks[croft_tasks_timers[0]]);
        }
    }
}

/* Ends the running task's call to a native: its next call starts its own
   count for deadlines. A macro, so a program with no such calls has no
   unused function. */
#define croft_tasks_call_done() (croft_tasks_current->calling = 0)

/* Called in a process just forked from this one, such as a server running
   in several: the scheduler watches sockets through an epoll of its own,
   since the one it was forked with is shared with the process it came
   from. A kqueue isn't kept across a fork at all. */
void croft_tasks_forked(void)
{
#if defined(CROFT_HAS_EPOLL)
    if (croft_tasks_queue >= 0) {
        close(croft_tasks_queue);
    }
#endif
#if defined(CROFT_HAS_EPOLL) || defined(CROFT_HAS_KQUEUE)
    croft_tasks_queue = -1;
#endif
}
