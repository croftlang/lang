//! Tasks. `spawn` hands an operation's arguments to a task slot, and each
//! operation a task can pause in is written a second time as a step: the
//! same lines, with every variable kept in a frame, so the task can pause
//! just before a port call and carry on from there on its next turn. A
//! step calls another step with that one's frame kept inside its own, and
//! pauses whenever it does.

use croft_analysis::types::Resolved;
use croft_analysis::{Meaning, Type};
use croft_syntax::ast::{Expr, ExprKind};

use super::channel::WAIT_FOR;
use super::output::declared_name;
use super::unused::mentions;
use super::Writer;
use crate::names::c_name;

/// The line a task's operation has where it pauses, just before a port
/// call. The plain function leaves it out.
pub(crate) const PAUSE: &str = "/* croft: pause */";

/// Marks the start of a task's own call to a native adapter function,
/// which may give up the task's turn while it waits on a socket.
pub(crate) const MAY_WAIT: &str = "/* croft: may wait */";

/// Marks the end of that call.
pub(crate) const WAITED: &str = "/* croft: waited */";

/// How a line marking a call to a step starts. The number after it is the
/// call's place in the writer's `step_calls`. The plain call follows on the
/// next line, which the plain function keeps and the step leaves out.
const STEP_CALL: &str = "/* croft: step call ";

/// A call from one step to another, kept until the caller's step is
/// written.
pub struct StepCall {
    /// The C name of the operation called.
    callee: String,
    /// Each parameter's C name, with the C value it's given.
    arguments: Vec<(String, String)>,
    /// Where the result goes.
    place: String,
}

/// The C for one operation a task can pause in.
pub struct TaskFunctions {
    /// Whether `spawn` starts it, so it has a spawn function and a kind of
    /// task slot of its own.
    pub spawned: bool,
    /// The C name of each step it calls, whose frames its own holds.
    pub calls: Vec<String>,
    /// The frame's `typedef`, named `<function>_frame`.
    pub frame: String,
    /// The step function's prototype, so the scheduler can call it before
    /// it's defined.
    pub step: String,
    /// The step and spawn functions.
    pub functions: String,
    /// The spawn function's prototype, for `program.h`, when `spawn`
    /// starts it.
    pub prototype: Option<String>,
}

/// How a parameter gets into a task's frame.
enum Copied {
    /// A number or other value passed as it is.
    Value,
    /// A string, copied into a buffer of `buffer`'s C type.
    String { buffer: String },
    /// `Bytes`, copied into a buffer of `buffer`'s C type.
    Bytes { buffer: String },
    /// A value passed by pointer: the frame keeps a copy of `kept`'s C type.
    Pointer { kept: String },
}

/// Whether `line` marks a call to a step.
pub(crate) fn is_step_call(line: &str) -> bool {
    line.trim().starts_with(STEP_CALL)
}

/// The name of the function that starts `function` as a task.
pub fn spawn_name(function: &str) -> String {
    format!("{function}_spawn")
}

impl<'g, 'a> Writer<'g, 'a> {
    /// `spawn operation(arguments)`: works out each argument and hands them
    /// to the operation's spawn function, which copies them into a task slot.
    pub fn spawn(&mut self, call: &Expr) -> String {
        let ExprKind::Call(_, arguments) = &call.kind else {
            return "0".to_string();
        };

        let Some(Meaning::Declared(found)) = self.gen.facts.meaning(call.id).cloned() else {
            return "0".to_string();
        };

        let parameters = self.gen.parameters_of(&found);
        let passed = self.pass_to(arguments, &parameters, &found);

        self.line(format!(
            "{}({});",
            spawn_name(&c_name(&found)),
            passed.join(", ")
        ));
        self.spawns = true;

        "0".to_string()
    }

    /// Marks where a task pauses, when this writer is writing an operation
    /// that `spawn` starts: just before one of its port calls.
    pub(super) fn pause_point(&mut self) {
        if self.task {
            self.line(PAUSE);
        }
    }

    /// A call to `found`, an operation written as a step, from a step: its
    /// frame is kept inside the caller's, and the caller pauses whenever it
    /// does.
    pub(super) fn step_call(
        &mut self,
        found: &Resolved,
        mut passed: Vec<String>,
        result: &Type,
        into: crate::function::Into<'_>,
    ) -> String {
        let place = self.place_for(result, into);
        let names = self.gen.parameters_of(found).into_iter();

        self.step_calls.push(StepCall {
            callee: c_name(found),
            arguments: (names.map(|(name, _)| crate::names::c_parameter(&name)))
                .zip(passed.iter().cloned())
                .collect(),
            place: place.clone(),
        });

        self.line(format!("{STEP_CALL}{} */", self.step_calls.len() - 1));

        passed.push(format!("&{place}"));
        self.line(format!("{}({});", c_name(found), passed.join(", ")));

        place
    }

    /// Writes a call to a native adapter function with `call`, marked so a
    /// task's step gives up its turn when the native has to wait on a
    /// socket, and makes the call again on a later turn.
    pub(super) fn may_wait(&mut self, call: impl FnOnce(&mut Self) -> String) -> String {
        if !self.task {
            return call(self);
        }

        self.line(MAY_WAIT);
        let result = call(self);
        self.line(WAITED);

        result
    }

    /// Has an operation that spawns tasks wait for them before it ends,
    /// wherever it returns.
    pub fn wait_for_tasks(&mut self) {
        if !self.spawns {
            return;
        }

        let mut lines = Vec::with_capacity(self.lines.len() + 1);

        for line in self.lines.drain(..) {
            if line.trim() == "return;" {
                let indent = &line[..line.len() - line.trim_start().len()];
                lines.push(format!("{indent}croft_tasks_finish();"));
            }

            lines.push(line);
        }

        self.lines = lines;
        self.line("croft_tasks_finish();");
    }

    /// The task version of the operation this writer wrote, called
    /// `function`, whose parameters are declared as `parameters` says (see
    /// `Generator::parameter_list`), with their Croft types in `types`.
    pub fn task_functions(
        &self,
        function: &str,
        parameters: &[String],
        types: &[(String, Type)],
        result: &Type,
        spawned: bool,
    ) -> TaskFunctions {
        let frame = format!("{function}_frame");
        let step = format!("{function}_step");

        let declarations: Vec<&String> = (self.declarations.iter())
            .filter(|declaration| {
                let name = declared_name(declaration);
                self.lines.iter().any(|line| mentions(line, name))
            })
            .collect();

        let mut names: Vec<String> = declarations
            .iter()
            .map(|declaration| declared_name(declaration).to_string())
            .collect();

        let mut fields = vec!["    croft_u16 resume;".to_string()];
        let mut copies = Vec::new();

        for (declaration, (_, ty)) in parameters.iter().zip(types) {
            let name = declared_name(declaration)
                .trim_start_matches('*')
                .to_string();
            // A step another step calls borrows its arguments from the
            // caller's frame, which stays put until it's done.
            let copied = match spawned {
                true => self.copied(declaration, ty),
                false => Copied::Value,
            };

            match &copied {
                Copied::Value => fields.push(format!("    {declaration};")),
                Copied::String { buffer } | Copied::Bytes { buffer } => {
                    fields.push(format!("    {buffer} a_{name};"));
                    fields.push(format!("    {declaration};"));
                }
                Copied::Pointer { kept } => {
                    fields.push(format!("    {kept} a_{name};"));
                    fields.push(format!("    {declaration};"));
                }
            }

            copies.push(copy_line(&name, &copied));
            names.push(name);
        }

        for declaration in &declarations {
            fields.push(declaration.to_string());
        }

        let mut calls: Vec<String> = Vec::new();

        for call in &self.step_calls {
            if !calls.contains(&call.callee) {
                calls.push(call.callee.clone());
            }
        }

        let mut frame_definition = String::new();

        // Only one call runs at a time, so the frames share their room.
        if !calls.is_empty() {
            frame_definition.push_str(&format!(
                "/* The frames of the steps {function} calls. */\ntypedef union {{\n"
            ));

            for callee in &calls {
                frame_definition.push_str(&format!("    {callee}_frame {callee};\n"));
            }

            frame_definition.push_str(&format!("}} {function}_calls;\n\n"));
            fields.push(format!("    {function}_calls calls;"));
        }

        let result_type = self.gen.c_type(result);
        fields.push(format!("    {result_type} result;"));

        frame_definition.push_str(&format!(
            "typedef struct {{\n{}\n}} {frame};\n\n",
            fields.join("\n")
        ));

        let mut body = Vec::new();
        let mut pauses = 0;
        let mut plain_call = false;

        for line in &self.lines {
            // The plain call after a step call's line.
            if std::mem::take(&mut plain_call) {
                continue;
            }

            let indent = &line[..line.len() - line.trim_start().len()];

            if line.trim() == PAUSE {
                pauses += 1;
                body.push(format!("{indent}f->resume = {pauses};"));
                body.push(format!("{indent}return CROFT_TASK_PAUSED;"));
                body.push(format!("resume_{pauses}:;"));
                continue;
            }

            if line.trim() == "return;" {
                body.push(format!("{indent}return CROFT_TASK_DONE;"));
                continue;
            }

            let called = (line.trim().strip_prefix(STEP_CALL))
                .and_then(|rest| rest.strip_suffix(" */"))
                .and_then(|index| index.parse::<usize>().ok())
                .and_then(|index| self.step_calls.get(index));

            if let Some(call) = called {
                plain_call = true;
                let callee = &call.callee;
                let frame = format!("f->calls.{callee}");

                pauses += 1;

                for (name, value) in &call.arguments {
                    body.push(in_frame(
                        &format!("{indent}{frame}.{name} = {value};"),
                        &names,
                    ));
                }

                body.push(format!("{indent}{frame}.resume = 0;"));
                body.push(format!("{indent}f->resume = {pauses};"));
                body.push(format!("resume_{pauses}:;"));
                body.push(format!("{indent}croft_state = {callee}_step(&{frame});"));
                body.push(format!("{indent}if (croft_state != CROFT_TASK_DONE) {{"));
                body.push(format!("{indent}    return croft_state;"));
                body.push(format!("{indent}}}"));
                body.push(in_frame(
                    &format!("{indent}{} = {frame}.result;", call.place),
                    &names,
                ));
                continue;
            }

            // The pause before the call left `f->resume` here, so a call
            // that gives up the turn is made again on the next one.
            if line.trim() == MAY_WAIT {
                body.push(format!("{indent}croft_tasks_giving_up = 1;"));
                continue;
            }

            if line.trim() == WAITED {
                body.push(format!("{indent}croft_tasks_giving_up = 0;"));
                body.push(format!("{indent}if (croft_tasks_gave_up) {{"));
                body.push(format!("{indent}    return CROFT_TASK_WAITING;"));
                body.push(format!("{indent}}}"));
                body.push(format!("{indent}croft_tasks_call_done();"));
                continue;
            }

            // A channel that isn't ready ends the turn, and the next turn
            // tries it again.
            let waiting =
                (line.trim().strip_prefix(WAIT_FOR)).and_then(|rest| rest.strip_suffix(");"));

            if let Some(done) = waiting {
                pauses += 1;
                body.push(format!("resume_{pauses}:;"));
                body.push(format!("{indent}if (!({})) {{", in_frame(done, &names)));
                body.push(format!("{indent}    f->resume = {pauses};"));
                body.push(format!("{indent}    return CROFT_TASK_WAITING;"));
                body.push(format!("{indent}}}"));
                continue;
            }

            body.push(in_frame(line, &names));
        }

        let step_signature = format!("static int {step}({frame} *f)");

        let state = match calls.is_empty() {
            true => "",
            false => "    int croft_state;\n",
        };

        let mut step_function = format!(
            "/* {function} as a task: one turn, up to its next pause. */\n{step_signature}\n{{\n    {result_type} *out = &f->result;\n{state}\n    (void) out;\n"
        );

        if pauses > 0 {
            step_function.push_str("    switch (f->resume) {\n");

            for pause in 1..=pauses {
                step_function.push_str(&format!(
                    "    case {pause}:\n        goto resume_{pause};\n"
                ));
            }

            step_function.push_str("    }\n");
        }

        for line in body {
            step_function.push_str(&line);
            step_function.push('\n');
        }

        step_function.push_str("    return CROFT_TASK_DONE;\n}\n\n");

        if !spawned {
            return TaskFunctions {
                spawned,
                calls,
                frame: frame_definition,
                step: format!("{step_signature};"),
                functions: step_function,
                prototype: None,
            };
        }

        let spawn = spawn_name(function);
        let list = if parameters.is_empty() {
            "void".to_string()
        } else {
            parameters.join(", ")
        };

        let signature = format!("void {spawn}({list})");

        let mut spawn_function = format!(
            "{signature}\n{{\n    {frame} *f = &croft_tasks_start({function}_TASK)->{function};\n\n    f->resume = 0;\n"
        );

        for copy in copies {
            spawn_function.push_str(&copy);
        }

        spawn_function.push_str("}\n\n");

        TaskFunctions {
            spawned,
            calls,
            frame: frame_definition,
            step: format!("{step_signature};"),
            functions: format!("{step_function}{spawn_function}"),
            prototype: Some(format!("{signature};")),
        }
    }

    /// How the parameter declared as `declaration`, of type `ty`, is copied
    /// into a task's frame.
    fn copied(&self, declaration: &str, ty: &Type) -> Copied {
        if declaration.starts_with("croft_string_view ") {
            let buffer = self.gen.text_type(self.gen.bound(ty));

            return Copied::String {
                buffer: self.gen.c_type(&buffer),
            };
        }

        if declaration.starts_with("croft_bytes_view ") {
            let buffer = self.gen.bytes_type(self.gen.bound(ty));

            return Copied::Bytes {
                buffer: self.gen.c_type(&buffer),
            };
        }

        if declaration.starts_with("const ") && declaration.contains(" *") {
            return Copied::Pointer {
                kept: self.gen.c_type(ty),
            };
        }

        Copied::Value
    }
}

/// The lines of a spawn function that copy the parameter `name` into the
/// task's frame, `f`.
fn copy_line(name: &str, copied: &Copied) -> String {
    match copied {
        Copied::Value => format!("    f->{name} = {name};\n"),
        Copied::String { .. } => format!(
            "    (void) croft_string_copy({name}, CROFT_OUT(f->a_{name}));\n    f->{name} = CROFT_VIEW(f->a_{name});\n"
        ),
        Copied::Bytes { .. } => format!(
            "    (void) croft_bytes_copy({name}, CROFT_BYTES_OUT(f->a_{name}));\n    f->{name} = CROFT_BYTES_VIEW(f->a_{name});\n"
        ),
        Copied::Pointer { .. } => {
            format!("    f->a_{name} = *{name};\n    f->{name} = &f->a_{name};\n")
        }
    }
}

/// `line` with each of `names` read through the frame, `f->name`, wherever
/// it's a whole C name of its own: not part of a longer name, not a field
/// after `.` or `->`, and not inside a string or character literal.
fn in_frame(line: &str, names: &[String]) -> String {
    if line.trim_start().starts_with('#') {
        return line.to_string();
    }

    let is_name = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let mut out = String::with_capacity(line.len() + 16);
    let mut quote: Option<char> = None;
    let mut word = String::new();
    let mut previous = String::new();

    let flush = |word: &mut String, out: &mut String, previous: &str| {
        if word.is_empty() {
            return;
        }

        let after_member = previous.ends_with('.') || previous.ends_with("->");
        let starts_name = word.starts_with(|c: char| !c.is_ascii_digit());

        if !after_member && starts_name && names.iter().any(|name| name == word) {
            out.push_str("f->");
        }

        out.push_str(word);
        word.clear();
    };

    let mut escaped = false;

    for c in line.chars() {
        if let Some(open) = quote {
            out.push(c);

            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == open {
                quote = None;
            }

            continue;
        }

        if is_name(c) {
            word.push(c);
            continue;
        }

        flush(&mut word, &mut out, &previous);
        out.push(c);
        previous = out.trim_end().to_string();

        if c == '"' || c == '\'' {
            quote = Some(c);
        }
    }

    flush(&mut word, &mut out, &previous);

    out
}
