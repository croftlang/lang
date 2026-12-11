//! Tasks. `spawn` hands an operation's arguments to a task slot, and an
//! operation that `spawn` starts is written a second time as a step: the same
//! lines, with every variable kept in a frame, so the task can pause just
//! before a port call and carry on from there on its next turn.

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

/// The C for one operation that `spawn` starts.
pub struct TaskFunctions {
    /// The frame's `typedef`, named `<function>_frame`.
    pub frame: String,
    /// The step function's prototype, so the scheduler can call it before
    /// it's defined.
    pub step: String,
    /// The step and spawn functions.
    pub functions: String,
    /// The spawn function's prototype, for `program.h`.
    pub prototype: String,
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
            let copied = self.copied(declaration, ty);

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

        let result_type = self.gen.c_type(result);
        fields.push(format!("    {result_type} result;"));

        let frame_definition = format!("typedef struct {{\n{}\n}} {frame};\n\n", fields.join("\n"));

        let mut body = Vec::new();
        let mut pauses = 0;

        for line in &self.lines {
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

        let mut step_function = format!(
            "/* {function} as a task: one turn, up to its next pause. */\n{step_signature}\n{{\n    {result_type} *out = &f->result;\n\n    (void) out;\n"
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
            frame: frame_definition,
            step: format!("{step_signature};"),
            functions: format!("{step_function}{spawn_function}"),
            prototype: format!("{signature};"),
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
