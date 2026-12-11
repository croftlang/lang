//! The scheduler, written into a program that uses `spawn` or declares a
//! channel: a fixed number of task slots, each big enough for the largest
//! operation `spawn` starts, and the loop that gives each task a turn in
//! order, on one core. Each slot says which operation its task runs, and
//! the loop calls that operation's step by name, so `croft size` sees every
//! step it can call.
//!
//! It also holds the wait interface for native adapter functions, which
//! Croft code never sees. A native that would block on a socket calls
//! `croft_tasks_wait_socket` first. When the call is a task's own port
//! call, the task gives up its turn and makes the call again once the
//! socket is ready. Anywhere else the scheduler waits there and then,
//! giving the tasks turns while it does when that's safe.

use crate::Generator;

/// What every scheduler starts with: what a step gives back, whether the
/// tasks are stalled, and the socket a call is waiting on.
const PREAMBLE: &str = "\
/* What a task's step gives back: it finished, it paused before a port
   call, or it's waiting on a channel or a socket. A turn in which every
   task waits and no channel moves leaves the tasks stalled. When none of
   them is waiting on a socket either, a channel with nothing in it gives
   back None, since no task is left that could send. */
#define CROFT_TASK_DONE 0
#define CROFT_TASK_PAUSED 1
#define CROFT_TASK_WAITING 2

static croft_bool croft_tasks_stalled = 0;
static croft_bool croft_tasks_moved = 0;

/* Sockets are waited on with poll, on machines that have it. Elsewhere
   there are no sockets to wait on. Tasks wait together through epoll on
   Linux and kqueue on macOS and the BSDs, which only report the sockets
   that are ready, however many are waiting. */
#if (defined(__unix__) || defined(__unix) || defined(__APPLE__)) && !defined(__MINT__) && !defined(__wasi__)
#define CROFT_HAS_POLL
#include <poll.h>
#if defined(__linux__)
#define CROFT_HAS_EPOLL
#include <sys/epoll.h>
#elif defined(__APPLE__) || defined(__FreeBSD__) || defined(__NetBSD__) || defined(__OpenBSD__)
#define CROFT_HAS_KQUEUE
#include <sys/types.h>
#include <sys/event.h>
#include <sys/time.h>
#endif
#endif

";

/// What a scheduler with tasks keeps about the sockets they wait on.
const SOCKETS: &str = "\
/* While a task makes one of its own calls to a native adapter function,
   `croft_tasks_giving_up` is set: a native that would block on a socket
   notes it and returns at once, and the task gives up its turn and makes
   the call again on a later one. */
static croft_bool croft_tasks_giving_up = 0;
static croft_bool croft_tasks_gave_up = 0;
static int croft_tasks_socket = -1;
static int croft_tasks_events = 0;

/* Set while a task has its turn, when nothing can give the tasks turns. */
static croft_bool croft_tasks_turning = 0;

/* The socket code outside the tasks is waiting on, or -1. */
static int croft_tasks_outside = -1;
static int croft_tasks_outside_events = 0;

/* How many tasks are waiting on a socket. They don't take turns until
   their socket is ready. */
static croft_u16 croft_tasks_sockets = 0;

#if defined(CROFT_HAS_EPOLL) || defined(CROFT_HAS_KQUEUE)
/* The epoll or kqueue the waiting sockets are watched through, made when
   the first one waits. */
static int croft_tasks_queue = -1;
#endif

";

/// The C that waits for one socket, when the program has no tasks to give
/// turns to.
const WAIT_WITHOUT_TASKS: &str = "\
/* With no tasks, nothing can ever send or take from a channel. */
void croft_tasks_wait(void)
{
    croft_tasks_stalled = 1;
}

/* With no tasks to give turns to, a native waits until its socket is
   ready. */
croft_bool croft_tasks_wait_socket(int socket, int events)
{
#ifdef CROFT_HAS_POLL
    struct pollfd wait;

    wait.fd = socket;
    wait.events = (short) (((events & CROFT_WAIT_READ) ? POLLIN : 0) | ((events & CROFT_WAIT_WRITE) ? POLLOUT : 0));
    wait.revents = 0;
    poll(&wait, 1, -1);
#else
    (void) socket;
    (void) events;
#endif
    return 0;
}

";

/// The scheduler's C after `croft_tasks_turn`.
const START_AND_FINISH: &str = "\
/* A free slot for a task of `kind`, and its frame. When every slot is in
   use, the tasks take turns until one finishes. Only code outside a task
   spawns, which `croft check` makes sure of. */
static croft_task_frame *croft_tasks_start(croft_u16 kind)
{
    croft_u16 index;

    while (croft_task_count == CROFT_TASK_SLOTS) {
        croft_tasks_turn();
    }
    for (index = 0; index < CROFT_TASK_SLOTS; index++) {
        if (!croft_tasks[index].used) {
            break;
        }
    }
    croft_tasks[index].used = 1;
    croft_tasks[index].kind = kind;
    croft_tasks[index].socket = -1;
    croft_task_count++;
    return &croft_tasks[index].frame;
}

/* Gives the tasks a turn while code outside them waits on a channel, or
   leaves them stalled when there are none. */
void croft_tasks_wait(void)
{
    if (croft_task_count == 0) {
        croft_tasks_stalled = 1;
        return;
    }
    croft_tasks_turn();
}

/* Called by a native adapter function before it waits on `socket`. Gives
   back 1 when the caller is a task's own port call: the native returns at
   once, and the task makes the call again once the socket is ready.
   Otherwise gives back 0 once the native should try again. Code outside
   the tasks gives them a turn first. A call inside a task's turn that
   can't give it up waits for its socket alone, holding up every task. */
croft_bool croft_tasks_wait_socket(int socket, int events)
{
    if (croft_tasks_giving_up) {
        croft_tasks_gave_up = 1;
        croft_tasks_socket = socket;
        croft_tasks_events = events;
        return 1;
    }
    if (croft_tasks_turning || croft_task_count == 0) {
        croft_tasks_poll_alone(socket, events);
        return 0;
    }
    croft_tasks_outside = socket;
    croft_tasks_outside_events = events;
    croft_tasks_watch(&croft_tasks_outside, socket, events);
    croft_tasks_turn();
    croft_tasks_outside = -1;
    return 0;
}

/* Gives the tasks turns until every one has finished: where an operation
   that spawns tasks ends. */
void croft_tasks_finish(void)
{
    while (croft_task_count > 0) {
        croft_tasks_turn();
    }
}

";

/// How the tasks wait for sockets: watching one, waking the task whose
/// socket is ready, and waiting for any of them.
const WATCH: &str = "\
/* Waits for `socket` alone, holding up every task. */
static void croft_tasks_poll_alone(int socket, int events)
{
#ifdef CROFT_HAS_POLL
    struct pollfd wait;

    wait.fd = socket;
    wait.events = (short) (((events & CROFT_WAIT_READ) ? POLLIN : 0) | ((events & CROFT_WAIT_WRITE) ? POLLOUT : 0));
    wait.revents = 0;
    poll(&wait, 1, -1);
#else
    (void) socket;
    (void) events;
#endif
}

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
            croft_fail(\"can't watch sockets: epoll_create failed\");
        }
    }
    watch.events = EPOLLONESHOT | ((events & CROFT_WAIT_READ) ? EPOLLIN : 0) | ((events & CROFT_WAIT_WRITE) ? EPOLLOUT : 0);
    watch.data.ptr = owner;
    if (epoll_ctl(croft_tasks_queue, EPOLL_CTL_MOD, socket, &watch) != 0
        && epoll_ctl(croft_tasks_queue, EPOLL_CTL_ADD, socket, &watch) != 0) {
        croft_fail(\"can't watch a socket: epoll_ctl failed\");
    }
#elif defined(CROFT_HAS_KQUEUE)
    struct kevent watch[2];
    int count = 0;

    if (croft_tasks_queue < 0) {
        croft_tasks_queue = kqueue();
        if (croft_tasks_queue < 0) {
            croft_fail(\"can't watch sockets: kqueue failed\");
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
        croft_fail(\"can't watch a socket: kevent failed\");
    }
#else
    (void) owner;
    (void) socket;
    (void) events;
#endif
}

/* Lets the task `owner` take turns again, now its socket is ready. A
   socket being ready for code outside the tasks needs nothing: that code
   tries its call again after every turn. A task woken when its socket
   isn't ready after all just waits again. */
static void croft_tasks_wake(void *owner)
{
    croft_task *task;

    if (owner == (void *) &croft_tasks_outside) {
        return;
    }
    task = (croft_task *) owner;
    if (task->used && task->socket >= 0) {
        task->socket = -1;
        croft_tasks_sockets--;
    }
}

/* Waits up to `timeout` milliseconds, or until a socket is ready when it's
   -1, for the sockets the tasks and code outside them are waiting on, and
   wakes each task whose socket is ready. */
static void croft_tasks_ready(int timeout)
{
#if defined(CROFT_HAS_EPOLL)
    struct epoll_event ready[64];
    int count;
    int index;

    if (croft_tasks_queue < 0) {
        return;
    }
    count = epoll_wait(croft_tasks_queue, ready, 64, timeout);
    for (index = 0; index < count; index++) {
        croft_tasks_wake(ready[index].data.ptr);
    }
#elif defined(CROFT_HAS_KQUEUE)
    struct kevent ready[64];
    struct timespec wait;
    int count;
    int index;

    if (croft_tasks_queue < 0) {
        return;
    }
    wait.tv_sec = timeout / 1000;
    wait.tv_nsec = (long) (timeout % 1000) * 1000000L;
    count = kevent(croft_tasks_queue, NULL, 0, ready, 64, timeout < 0 ? NULL : &wait);
    for (index = 0; index < count; index++) {
        croft_tasks_wake(ready[index].udata);
    }
#elif defined(CROFT_HAS_POLL)
    struct pollfd waits[CROFT_TASK_SLOTS + 1];
    void *owners[CROFT_TASK_SLOTS + 1];
    unsigned int count = 0;
    unsigned int index;
    croft_task *task;

    for (index = 0; index < CROFT_TASK_SLOTS; index++) {
        task = &croft_tasks[index];
        if (!task->used || task->socket < 0) {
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
    if (count == 0 || poll(waits, count, timeout) <= 0) {
        return;
    }
    for (index = 0; index < count; index++) {
        if (waits[index].revents != 0) {
            croft_tasks_wake(owners[index]);
        }
    }
#else
    (void) timeout;
#endif
}

";

impl<'a> Generator<'a> {
    /// The scheduler and every operation `spawn` starts, written as a task,
    /// or nothing when the program neither spawns a task nor declares a
    /// channel.
    pub(crate) fn tasks(&self, prototypes: &mut Vec<String>) -> String {
        let tasks = self.tasks.borrow();

        if tasks.is_empty() && self.declared_channels().is_empty() {
            return String::new();
        }

        prototypes.push("void croft_tasks_wait(void);".to_string());
        prototypes.push(
            "/* Gives the tasks turns until `done`, such as a send to a channel with room. */\n#define CROFT_WAIT_FOR(done) while (!(done)) croft_tasks_wait()".to_string(),
        );
        prototypes.push(
            "/* The program has a scheduler. A native adapter function about to wait\n   on a socket calls croft_tasks_wait_socket first, and returns at once when\n   it gives back 1. Otherwise the socket may be ready, so it tries again. */\n#define CROFT_HAS_TASKS\n#define CROFT_WAIT_READ 1\n#define CROFT_WAIT_WRITE 2\ncroft_bool croft_tasks_wait_socket(int socket, int events);".to_string(),
        );

        let mut out = String::from(PREAMBLE);

        if tasks.is_empty() {
            out.push_str(WAIT_WITHOUT_TASKS);

            return out;
        }

        prototypes.push("void croft_tasks_finish(void);".to_string());

        out.push_str(SOCKETS);
        out.push_str(&format!(
            "#define CROFT_TASK_SLOTS {}\n\n/* Which operation each task runs. */\n",
            self.task_slots
        ));

        let spawned: Vec<&String> = (tasks.iter())
            .filter(|(_, task)| task.spawned)
            .map(|(name, _)| name)
            .collect();

        for (kind, name) in spawned.iter().enumerate() {
            out.push_str(&format!("#define {name}_TASK {kind}\n"));
        }

        out.push('\n');

        // A frame holds the frames of the steps it calls, so theirs come
        // first. Croft has no recursion, so there's always an order.
        let mut written: Vec<&String> = Vec::new();

        while written.len() < tasks.len() {
            let before = written.len();

            for (name, task) in tasks.iter() {
                let ready = (task.calls.iter())
                    .all(|callee| written.contains(&callee) || !tasks.contains_key(callee));

                if !written.contains(&name) && ready {
                    out.push_str(&task.frame);
                    written.push(name);
                }
            }

            if written.len() == before {
                break;
            }
        }

        out.push_str(
            "/* Every frame a task slot can hold, so a slot has one known size. */\ntypedef union {\n",
        );

        for name in &spawned {
            out.push_str(&format!("    {name}_frame {name};\n"));
        }

        out.push_str("} croft_task_frame;\n\n");

        out.push_str(
            "/* A task in a slot: which operation it runs, whether the slot is in\n   use, the socket it's waiting on or -1, and the frame its operation's\n   variables live in. */\ntypedef struct {\n    croft_u16 kind;\n    croft_bool used;\n    int socket;\n    int events;\n    croft_task_frame frame;\n} croft_task;\n\n",
        );

        out.push_str(
            "static croft_task croft_tasks[CROFT_TASK_SLOTS];\nstatic croft_u16 croft_task_count = 0;\n\n",
        );

        out.push_str(WATCH);

        for task in tasks.values() {
            out.push_str(&task.step);
            out.push('\n');
        }

        out.push_str(
            "\n/* Gives every task a turn, in slot order, except those waiting on a socket\n   that isn't ready. The events a task raises in its turn go to their\n   policies when the turn ends. When the tasks are stalled and some are\n   waiting on sockets, or code outside them is, waits until one of those\n   sockets is ready. */\nstatic void croft_tasks_turn(void)\n{\n    croft_u16 index;\n    croft_u16 mark;\n    int state;\n\n    croft_tasks_moved = 0;\n    if (croft_tasks_sockets > 0) {\n        croft_tasks_ready(0);\n    }\n    croft_tasks_turning = 1;\n    for (index = 0; index < CROFT_TASK_SLOTS; index++) {\n        if (!croft_tasks[index].used || croft_tasks[index].socket >= 0) {\n            continue;\n        }\n        mark = croft_events_mark();\n        switch (croft_tasks[index].kind) {\n",
        );

        for name in &spawned {
            out.push_str(&format!(
                "        case {name}_TASK:\n            state = {name}_step(&croft_tasks[index].frame.{name});\n            break;\n"
            ));
        }

        out.push_str(
            "        default:\n            state = CROFT_TASK_DONE;\n            break;\n        }\n        croft_events_dispatch_from(mark);\n        if (croft_tasks_gave_up) {\n            croft_tasks[index].socket = croft_tasks_socket;\n            croft_tasks[index].events = croft_tasks_events;\n            croft_tasks_sockets++;\n            croft_tasks_watch(&croft_tasks[index], croft_tasks_socket, croft_tasks_events);\n            croft_tasks_gave_up = 0;\n        }\n        if (state != CROFT_TASK_WAITING) {\n            croft_tasks_moved = 1;\n        }\n        if (state == CROFT_TASK_DONE) {\n            croft_tasks[index].used = 0;\n            croft_task_count--;\n        }\n    }\n    croft_tasks_turning = 0;\n    croft_tasks_stalled = !croft_tasks_moved;\n    if (croft_tasks_stalled && (croft_tasks_sockets > 0 || croft_tasks_outside >= 0)) {\n        croft_tasks_ready(-1);\n        croft_tasks_stalled = 0;\n    }\n}\n\n",
        );

        out.push_str(START_AND_FINISH);

        for task in tasks.values() {
            prototypes.extend(task.prototype.clone());
            out.push_str(&task.functions);
        }

        out
    }
}
