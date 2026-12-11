//! The scheduler, written into a program that uses `spawn` or declares a
//! channel: a fixed number of task slots, each big enough for the largest
//! operation `spawn` starts, and the loop that gives each task a turn in
//! order, on one core. Each slot says which operation its task runs, and
//! the loop calls that operation's step by name, so `croft size` sees every
//! step it can call.
//!
//! It also holds the wait interface for native adapter functions, which
//! Croft code never sees. A native that would block on a socket or wait for
//! a time calls `croft_tasks_wait_socket` or `croft_tasks_wait_until`
//! first. When the call is a task's own port call, the task gives up its
//! turn and makes the call again once the socket is ready or the time has
//! come. Anywhere else the scheduler waits there and then, giving the tasks
//! turns while it does when that's safe. The parts that don't change from
//! program to program are C files in `scheduler/`.

use crate::Generator;

/// What every scheduler starts with: what a step gives back, whether the
/// tasks are stalled, the steady clock and waiting alone.
const PREAMBLE: &str = include_str!("scheduler/preamble.c");

/// The wait interface when the program has no tasks to give turns to.
const WITHOUT_TASKS: &str = include_str!("scheduler/without_tasks.c");

/// What a scheduler with tasks keeps about what they're waiting for.
const STATE: &str = include_str!("scheduler/state.c");

/// Watching sockets and waking the tasks whose socket is ready or whose
/// deadline has passed.
const WAITING: &str = include_str!("scheduler/waiting.c");

/// Starting a task, waiting, and waiting for every task to finish.
const START: &str = include_str!("scheduler/start.c");

/// What happens when a check fails inside a task: the scheduler goes back
/// to the task's turn, ends the task, and has adapters let go of what it
/// was using.
const FAILURE: &str = include_str!("scheduler/failure.c");

/// The interface `program.h` gives native adapter functions.
const INTERFACE: &str = "\
/* The program has a scheduler. A native adapter function about to wait on
   a socket calls croft_tasks_wait_socket first, or croft_tasks_wait_until
   to give up at a deadline, and returns at once when it gives back 1.
   Otherwise the socket may be ready or the time may have come, so it tries
   again. A native works out its deadline from croft_tasks_call_started,
   which stays the same each time a task makes the same call again. */
#define CROFT_HAS_TASKS
#define CROFT_WAIT_READ 1
#define CROFT_WAIT_WRITE 2
typedef unsigned long croft_ms;
croft_ms croft_tasks_clock(void);
croft_ms croft_tasks_call_started(void);
#define CROFT_PAST(deadline) ((long) (croft_tasks_clock() - (deadline)) >= 0)
croft_bool croft_tasks_wait_socket(int socket, int events);
croft_bool croft_tasks_wait_until(int socket, int events, croft_ms deadline);";

/// What `program.h` gives native adapter functions when the program spawns
/// tasks, so an adapter can let go of what a failed task was using, and can
/// fork the program.
const TASK_SLOTS_INTERFACE: &str = "\
/* A check that fails inside a task ends only that task. An adapter that
   keeps something for a task, such as a connection or an open file, notes
   croft_tasks_slot when the task takes it, and has croft_tasks_when_failed
   call it back with that slot when the task fails, to let go of it. */
typedef void (*croft_tasks_failure)(int slot);
void croft_tasks_when_failed(croft_tasks_failure let_go);
int croft_tasks_slot(void);
/* An adapter that forks the program calls this in each new process. */
void croft_tasks_forked(void);";

/// How `croft_fail` is written in the runtime, and how it's written in a
/// program that spawns tasks: it ends the failing task instead of the
/// program when a task has the turn.
/// The prototype goes at file scope: zsdcc takes a function declared
/// inside a body for a variable.
pub(crate) const FAIL: [&str; 2] = [
    "/* Prints the failure on standard error,",
    "/* Ends the task whose check failed, in a program with tasks. */\nvoid croft_tasks_fail(void);\n\n/* Prints the failure on standard error,",
];

/// The same, for the line that stops the program.
pub(crate) const FAIL_STOP: [&str; 2] = [
    "    fputc('\\n', stderr);\n    exit(1);\n}",
    "    fputc('\\n', stderr);\n    croft_tasks_fail();\n    exit(1);\n}",
];

/// What `program.c` defines before its first `#include` when it has a
/// scheduler: Linux declares the steady clock only for POSIX programs.
pub(crate) const FEATURES: &str = "\
/* The scheduler reads POSIX's steady clock. */
#if defined(__linux__) && !defined(_POSIX_C_SOURCE)
#define _POSIX_C_SOURCE 200112L
#endif
";

impl<'a> Generator<'a> {
    /// Whether the program has task slots, so a check that fails inside a
    /// task ends only that task.
    pub(crate) fn has_task_slots(&self) -> bool {
        !self.tasks.borrow().is_empty()
    }

    /// The scheduler and every operation a task can pause in, written as a
    /// step, or nothing when the program neither spawns a task nor declares
    /// a channel.
    pub(crate) fn tasks(&self, prototypes: &mut Vec<String>) -> String {
        let tasks = self.tasks.borrow();

        if tasks.is_empty() && self.declared_channels().is_empty() {
            return String::new();
        }

        prototypes.push("void croft_tasks_wait(void);".to_string());
        prototypes.push(
            "/* Gives the tasks turns until `done`, such as a send to a channel with room. */\n#define CROFT_WAIT_FOR(done) while (!(done)) croft_tasks_wait()".to_string(),
        );
        prototypes.push(INTERFACE.to_string());

        let mut out = String::from(PREAMBLE);

        if tasks.is_empty() {
            out.push_str(WITHOUT_TASKS);

            return out;
        }

        prototypes.push("void croft_tasks_finish(void);".to_string());
        prototypes.push(TASK_SLOTS_INTERFACE.to_string());
        prototypes.push(format!(
            "/* How many tasks can run at once: the target's task slots. */\n#define CROFT_TASK_SLOTS {}",
            self.task_slots
        ));

        out.push_str(STATE);
        out.push_str("/* Which operation each task runs. */\n");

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
            "/* A task in a slot: which operation it runs, whether the slot is in\n   use, what it's waiting for, where its deadline is among the timers\n   (one past its place, or 0 when it has none), and when its native call\n   started. The frame its operation's variables live in is kept in\n   croft_task_frames, apart from these, so looking through the slots\n   touches no frame. */\ntypedef struct {\n    croft_u16 kind;\n    croft_bool used;\n    croft_bool waiting;\n    croft_bool calling;\n    croft_bool timed;\n    croft_u16 timer;\n    int socket;\n    int events;\n    croft_ms deadline;\n    croft_ms started;\n} croft_task;\n\n",
        );

        out.push_str(
            "static croft_task croft_tasks[CROFT_TASK_SLOTS];\nstatic croft_task_frame croft_task_frames[CROFT_TASK_SLOTS];\nstatic croft_u16 croft_task_count = 0;\n\n/* The slots of the tasks due a turn, in the order they became due, and\n   the slots taking the turn under way. A turn only looks at these, so\n   tasks waiting on sockets cost it nothing. */\nstatic croft_u16 croft_tasks_due[CROFT_TASK_SLOTS];\nstatic croft_u16 croft_tasks_due_count = 0;\nstatic croft_u16 croft_tasks_this_turn[CROFT_TASK_SLOTS];\n\n/* The slots of the tasks waiting with a deadline, as a heap with the\n   soonest deadline first. */\nstatic croft_u16 croft_tasks_timers[CROFT_TASK_SLOTS];\nstatic croft_u16 croft_tasks_timer_count = 0;\n\n",
        );

        out.push_str(WAITING);

        for task in tasks.values() {
            out.push_str(&task.step);
            out.push('\n');
        }

        out.push_str(FAILURE);
        out.push_str(
            "\n/* Runs one step of `task`, giving back its state, or CROFT_TASK_FAILED\n   when a check fails inside it. */\nstatic int croft_tasks_run(croft_task *task)\n{\n    if (CROFT_TASKS_SAVE(croft_tasks_escape) != 0) {\n        return CROFT_TASK_FAILED;\n    }\n    switch (task->kind) {\n",
        );

        for name in &spawned {
            out.push_str(&format!(
                "    case {name}_TASK:\n        return {name}_step(&croft_task_frames[task - croft_tasks].{name});\n"
            ));
        }

        out.push_str("    default:\n        return CROFT_TASK_DONE;\n    }\n}\n");

        out.push_str(
            "\n/* Gives every task due a turn one, in the order they became due: those\n   waiting on a socket that isn't ready or a time that hasn't come aren't\n   due. The events a task raises in its turn go to their policies when the\n   turn ends, unless a check fails inside it, which ends only that task.\n   When the tasks are stalled and some are waiting on sockets or the time,\n   or code outside them is, waits until one of those is ready. */\nstatic void croft_tasks_turn(void)\n{\n    croft_u16 index;\n    croft_u16 mark;\n    croft_u16 count;\n    croft_u16 at;\n    croft_task *task;\n    int state;\n\n    croft_tasks_moved = 0;\n    if (croft_tasks_waiting > 0) {\n        croft_tasks_ready(0);\n    }\n    croft_tasks_turning = 1;\n    croft_tasks_turn_clock_read = 0;\n    count = croft_tasks_due_count;\n    for (at = 0; at < count; at++) {\n        croft_tasks_this_turn[at] = croft_tasks_due[at];\n    }\n    croft_tasks_due_count = 0;\n    for (at = 0; at < count; at++) {\n        index = croft_tasks_this_turn[at];\n        task = &croft_tasks[index];\n        if (!task->used || task->waiting) {\n            continue;\n        }\n        croft_tasks_current = task;\n        mark = croft_events_mark();\n        state = croft_tasks_run(task);\n        if (state == CROFT_TASK_FAILED) {\n            croft_events_rollback(mark);\n            croft_tasks_giving_up = 0;\n            croft_tasks_gave_up = 0;\n            croft_tasks_let_go((int) index);\n            state = CROFT_TASK_DONE;\n        }\n        croft_events_dispatch_from(mark);\n        if (croft_tasks_gave_up) {\n            task->waiting = 1;\n            task->socket = croft_tasks_socket;\n            task->events = croft_tasks_events;\n            task->timed = croft_tasks_timed;\n            task->deadline = croft_tasks_deadline;\n            croft_tasks_waiting++;\n            if (croft_tasks_timed) {\n                croft_tasks_timer_add(index);\n            }\n            if (croft_tasks_socket >= 0) {\n                croft_tasks_watch(task, croft_tasks_socket, croft_tasks_events);\n            }\n            croft_tasks_gave_up = 0;\n        }\n        if (state != CROFT_TASK_WAITING) {\n            croft_tasks_moved = 1;\n        }\n        if (state == CROFT_TASK_DONE) {\n            task->used = 0;\n            croft_task_count--;\n        } else if (!task->waiting) {\n            croft_tasks_due[croft_tasks_due_count++] = index;\n        }\n    }\n    croft_tasks_current = 0;\n    croft_tasks_turning = 0;\n    croft_tasks_stalled = !croft_tasks_moved;\n    if (croft_tasks_stalled && (croft_tasks_waiting > 0 || croft_tasks_outside >= 0 || croft_tasks_outside_timed)) {\n        croft_tasks_ready(-1);\n        croft_tasks_stalled = 0;\n    }\n}\n\n",
        );

        out.push_str(START);

        for task in tasks.values() {
            prototypes.extend(task.prototype.clone());
            out.push_str(&task.functions);
        }

        out
    }
}
