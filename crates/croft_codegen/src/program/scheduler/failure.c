/* A check that fails inside a task comes back here, to the task's turn,
   which ends the task. On macOS and the BSDs, setjmp saves the signal mask
   with a system call each time, so the scheduler uses _setjmp, which
   doesn't. */
#include <setjmp.h>
#if defined(CROFT_HAS_KQUEUE)
#define CROFT_TASKS_SAVE(place) _setjmp(place)
#define CROFT_TASKS_JUMP(place) _longjmp(place, 1)
#else
#define CROFT_TASKS_SAVE(place) setjmp(place)
#define CROFT_TASKS_JUMP(place) longjmp(place, 1)
#endif

/* What a task's step gives back when a check fails inside it. */
#define CROFT_TASK_FAILED 3

static jmp_buf croft_tasks_escape;

/* Whether a task has failed, so the program exits with status 1 once it
   finishes. */
static croft_bool croft_tasks_failed = 0;

/* What adapters do when a task fails, to let go of what it was using. */
#define CROFT_TASKS_FAILURES 8
static croft_tasks_failure croft_tasks_failures[CROFT_TASKS_FAILURES];
static croft_u16 croft_tasks_failure_count = 0;

/* Has `let_go` called with a task's slot when the task fails. An adapter
   calls it once, when it first keeps something for a task. */
void croft_tasks_when_failed(croft_tasks_failure let_go)
{
    croft_u16 index;

    for (index = 0; index < croft_tasks_failure_count; index++) {
        if (croft_tasks_failures[index] == let_go) {
            return;
        }
    }
    if (croft_tasks_failure_count < CROFT_TASKS_FAILURES) {
        croft_tasks_failures[croft_tasks_failure_count++] = let_go;
    }
}

/* The slot of the task whose turn it is, or -1 for code outside them. */
int croft_tasks_slot(void)
{
    if (!croft_tasks_turning || croft_tasks_current == 0) {
        return -1;
    }
    return (int) (croft_tasks_current - croft_tasks);
}

/* Called by croft_fail once it has printed why: ends the task whose turn
   it is. Code outside the tasks goes on to stop the program. */
void croft_tasks_fail(void)
{
    if (croft_tasks_turning && croft_tasks_current != 0) {
        croft_tasks_failed = 1;
        CROFT_TASKS_JUMP(croft_tasks_escape);
    }
}

/* Has every adapter let go of what the failed task in `slot` was using. */
static void croft_tasks_let_go(int slot)
{
    croft_u16 index;

    for (index = 0; index < croft_tasks_failure_count; index++) {
        croft_tasks_failures[index](slot);
    }
}
