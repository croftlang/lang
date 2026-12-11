//! The scheduler, written into a program that uses `spawn`: a fixed number
//! of task slots, each big enough for the largest operation `spawn` starts,
//! and the loop that gives each task a turn in order, on one core. Each
//! slot says which operation its task runs, and the loop calls that
//! operation's step by name, so `croft size` sees every step it can call.

use crate::Generator;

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

        prototypes.push("void croft_tasks_finish(void);".to_string());

        let mut out = format!(
            "/* What a task's step gives back: it finished, or it paused before a\n   port call and wants another turn. */\n#define CROFT_TASK_DONE 0\n#define CROFT_TASK_PAUSED 1\n#define CROFT_TASK_SLOTS {}\n\n/* Which operation each task runs. */\n",
            self.task_slots
        );

        for (kind, name) in tasks.keys().enumerate() {
            out.push_str(&format!("#define {name}_TASK {kind}\n"));
        }

        out.push('\n');

        for task in tasks.values() {
            out.push_str(&task.frame);
        }

        out.push_str(
            "/* Every frame a task slot can hold, so a slot has one known size. */\ntypedef union {\n",
        );

        for name in tasks.keys() {
            out.push_str(&format!("    {name}_frame {name};\n"));
        }

        out.push_str("} croft_task_frame;\n\n");

        out.push_str(
            "/* A task in a slot: which operation it runs, whether the slot is in\n   use, and the frame its operation's variables live in. */\ntypedef struct {\n    croft_u16 kind;\n    croft_bool used;\n    croft_task_frame frame;\n} croft_task;\n\n",
        );

        out.push_str(
            "static croft_task croft_tasks[CROFT_TASK_SLOTS];\nstatic croft_u16 croft_task_count = 0;\n\n",
        );

        for task in tasks.values() {
            out.push_str(&task.step);
            out.push('\n');
        }

        out.push_str(
            "\n/* Gives every task one turn, in slot order. The events a task raises in its\n   turn go to their policies when the turn ends. */\nstatic void croft_tasks_turn(void)\n{\n    croft_u16 index;\n    croft_u16 mark;\n    int state;\n\n    for (index = 0; index < CROFT_TASK_SLOTS; index++) {\n        if (!croft_tasks[index].used) {\n            continue;\n        }\n        mark = croft_events_mark();\n        switch (croft_tasks[index].kind) {\n",
        );

        for name in tasks.keys() {
            out.push_str(&format!(
                "        case {name}_TASK:\n            state = {name}_step(&croft_tasks[index].frame.{name});\n            break;\n"
            ));
        }

        out.push_str(
            "        default:\n            state = CROFT_TASK_DONE;\n            break;\n        }\n        croft_events_dispatch_from(mark);\n        if (state == CROFT_TASK_DONE) {\n            croft_tasks[index].used = 0;\n            croft_task_count--;\n        }\n    }\n}\n\n",
        );

        out.push_str(START_AND_FINISH);

        for task in tasks.values() {
            prototypes.push(task.prototype.clone());
            out.push_str(&task.functions);
        }

        out
    }
}
