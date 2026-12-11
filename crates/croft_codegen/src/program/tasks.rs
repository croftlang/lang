//! The scheduler, written into a program that uses `spawn`: a fixed number
//! of task slots, each big enough for the largest operation `spawn` starts,
//! and the loop that gives each task a turn in order, on one core.

use crate::Generator;

/// The scheduler's C, after the frames and before the step functions.
const SCHEDULER: &str = "\
/* A task in a slot: the step that gives it a turn, whether the slot is in
   use, and the frame its operation's variables live in. */
typedef struct {
    int (*step)(void *frame);
    croft_bool used;
    croft_task_frame frame;
} croft_task;

static croft_task croft_tasks[CROFT_TASK_SLOTS];
static croft_u16 croft_task_count = 0;
static croft_bool croft_task_running = 0;

/* Gives every task one turn, in slot order. The events a task raises in its
   turn go to their policies when the turn ends. */
static void croft_tasks_turn(void)
{
    croft_u16 index;
    croft_u16 mark;
    int state;

    for (index = 0; index < CROFT_TASK_SLOTS; index++) {
        if (!croft_tasks[index].used) {
            continue;
        }
        mark = croft_events_mark();
        croft_task_running = 1;
        state = croft_tasks[index].step(&croft_tasks[index].frame);
        croft_task_running = 0;
        croft_events_dispatch_from(mark);
        if (state == CROFT_TASK_DONE) {
            croft_tasks[index].used = 0;
            croft_task_count--;
        }
    }
}

/* A free slot for a task that `step` gives turns to, and its frame. When
   every slot is in use, the tasks take turns until one finishes. */
void *croft_tasks_start(int (*step)(void *frame))
{
    croft_u16 index;

    if (croft_task_running) {
        croft_fail(\"a task can't spawn tasks of its own yet\");
    }
    while (croft_task_count == CROFT_TASK_SLOTS) {
        croft_tasks_turn();
    }
    for (index = 0; index < CROFT_TASK_SLOTS; index++) {
        if (!croft_tasks[index].used) {
            break;
        }
    }
    croft_tasks[index].used = 1;
    croft_tasks[index].step = step;
    croft_task_count++;
    return &croft_tasks[index].frame;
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

impl<'a> Generator<'a> {
    /// The scheduler and every operation `spawn` starts, written as a task,
    /// or nothing when the program never spawns one.
    pub(crate) fn tasks(&self, prototypes: &mut Vec<String>) -> String {
        let tasks = self.tasks.borrow();

        if tasks.is_empty() {
            return String::new();
        }

        prototypes.push("void *croft_tasks_start(int (*step)(void *frame));".to_string());
        prototypes.push("void croft_tasks_finish(void);".to_string());

        let mut out = format!(
            "/* What a task's step gives back: it finished, or it paused before a\n   port call and wants another turn. */\n#define CROFT_TASK_DONE 0\n#define CROFT_TASK_PAUSED 1\n#define CROFT_TASK_SLOTS {}\n\n",
            self.task_slots
        );

        for task in tasks.values() {
            out.push_str(&task.frame);
        }

        out.push_str("/* Every frame a task slot can hold, so a slot has one known size. */\ntypedef union {\n");

        for name in tasks.keys() {
            out.push_str(&format!("    {name}_frame {name};\n"));
        }

        out.push_str("} croft_task_frame;\n\n");
        out.push_str(SCHEDULER);

        for task in tasks.values() {
            prototypes.push(task.prototype.clone());
            out.push_str(&task.functions);
        }

        out
    }
}
