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
    croft_tasks[index].waiting = 0;
    croft_tasks[index].calling = 0;
    croft_tasks[index].timer = 0;
    croft_tasks_due[croft_tasks_due_count++] = index;
    croft_task_count++;
    return &croft_task_frames[index];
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

/* When the native call being made started. A task's own call keeps the
   time it first started through every turn it gives up, so a native can
   work out its deadline from it each time it's called again. Calls that
   start in the same turn share one reading of the clock, so a deadline may
   start up to a turn early. */
croft_ms croft_tasks_call_started(void)
{
    if (croft_tasks_giving_up && croft_tasks_current != 0) {
        if (!croft_tasks_current->calling) {
            if (!croft_tasks_turn_clock_read) {
                croft_tasks_turn_clock = croft_tasks_clock();
                croft_tasks_turn_clock_read = 1;
            }
            croft_tasks_current->calling = 1;
            croft_tasks_current->started = croft_tasks_turn_clock;
        }
        return croft_tasks_current->started;
    }
    return croft_tasks_clock();
}

/* Gives back 1 when the caller is a task's own port call: the native
   returns at once, and the task makes the call again once `socket` is
   ready, or `deadline` passes when `timed` is set. Otherwise gives back 0
   when the native should try again. Code outside the tasks gives them a
   turn first. A call inside a task's turn that can't give it up waits
   alone, holding up every task. */
static croft_bool croft_tasks_wait_for(int socket, int events, croft_bool timed, croft_ms deadline)
{
    if (croft_tasks_giving_up) {
        croft_tasks_gave_up = 1;
        croft_tasks_socket = socket;
        croft_tasks_events = events;
        croft_tasks_timed = timed;
        croft_tasks_deadline = deadline;
        return 1;
    }
    if (croft_tasks_turning || croft_task_count == 0) {
        croft_tasks_wait_alone(socket, events, timed, deadline);
        return 0;
    }
    croft_tasks_outside = socket;
    croft_tasks_outside_events = events;
    croft_tasks_outside_timed = timed;
    croft_tasks_outside_deadline = deadline;
    if (socket >= 0) {
        croft_tasks_watch(&croft_tasks_outside, socket, events);
    }
    croft_tasks_turn();
    croft_tasks_outside = -1;
    croft_tasks_outside_timed = 0;
    return 0;
}

/* Called by a native adapter function before it waits on `socket`. */
croft_bool croft_tasks_wait_socket(int socket, int events)
{
    return croft_tasks_wait_for(socket, events, 0, 0);
}

/* The same, but no later than `deadline`. With `socket` -1, waits only
   for the time. */
croft_bool croft_tasks_wait_until(int socket, int events, croft_ms deadline)
{
    return croft_tasks_wait_for(socket, events, 1, deadline);
}

/* Gives the tasks turns until every one has finished: where an operation
   that spawns tasks ends. */
void croft_tasks_finish(void)
{
    while (croft_task_count > 0) {
        croft_tasks_turn();
    }
}

