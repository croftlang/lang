/* With no tasks, nothing can ever send or take from a channel. */
void croft_tasks_wait(void)
{
    croft_tasks_stalled = 1;
}

/* With no tasks, a native's call starts when it asks. */
croft_ms croft_tasks_call_started(void)
{
    return croft_tasks_clock();
}

/* With no tasks to give turns to, a native waits until its socket is
   ready. */
croft_bool croft_tasks_wait_socket(int socket, int events)
{
    croft_tasks_wait_alone(socket, events, 0, 0);
    return 0;
}

/* The same, giving up at `deadline`. */
croft_bool croft_tasks_wait_until(int socket, int events, croft_ms deadline)
{
    croft_tasks_wait_alone(socket, events, 1, deadline);
    return 0;
}

