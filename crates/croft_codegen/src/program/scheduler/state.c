/* While a task makes one of its own calls to a native adapter function,
   `croft_tasks_giving_up` is set: a native that would block notes what it
   waits for and returns at once, and the task gives up its turn and makes
   the call again on a later one. */
static croft_bool croft_tasks_giving_up = 0;
static croft_bool croft_tasks_gave_up = 0;
static int croft_tasks_socket = -1;
static int croft_tasks_events = 0;
static croft_bool croft_tasks_timed = 0;
static croft_ms croft_tasks_deadline = 0;

/* Set while a task has its turn, when nothing can give the tasks turns. */
static croft_bool croft_tasks_turning = 0;

/* The clock as the tasks' port calls in this turn first read it, once
   `croft_tasks_turn_clock_read` is set. */
static croft_ms croft_tasks_turn_clock = 0;
static croft_bool croft_tasks_turn_clock_read = 0;

/* What code outside the tasks is waiting for: a socket or -1, and a
   deadline when it has one. */
static int croft_tasks_outside = -1;
static int croft_tasks_outside_events = 0;
static croft_bool croft_tasks_outside_timed = 0;
static croft_ms croft_tasks_outside_deadline = 0;

/* How many tasks are waiting on a socket or the time. They don't take
   turns until their socket is ready or their deadline passes. */
static croft_u16 croft_tasks_waiting = 0;

#if defined(CROFT_HAS_EPOLL) || defined(CROFT_HAS_KQUEUE)
/* The epoll or kqueue the waiting sockets are watched through, made when
   the first one waits. */
static int croft_tasks_queue = -1;
#endif

