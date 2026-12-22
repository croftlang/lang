//! `main`: sets up the program and runs the operation the target's `main`
//! names. If it fails, the program prints the error's name and stops with
//! exit code 1.

use croft_analysis::Type;

use super::constant;
use crate::names::{c_name, error_code};
use crate::Generator;

impl<'a> Generator<'a> {
    /// The C `main`: stores the arguments, runs `croft_init` (left out
    /// later when it has nothing to set), then the operation the program
    /// starts at.
    pub fn main_function(&self) -> String {
        let context = &self.program.contexts[&self.start.context];

        let service = context
            .functions
            .iter()
            .find(|f| f.name.name == self.start.name);

        let result = service.map_or(Type::Unit, |s| self.function_result(&self.start.context, s));

        let failure = if matches!(result, Type::Result(..)) {
            "    if (!result.ok) {\n        croft_fail(croft_error_name(result.error.code));\n    }\n"
        } else {
            ""
        };

        // A program in which a task failed ends with status 1.
        let status = match self.has_task_slots() {
            true => "croft_tasks_failed",
            false => "0",
        };

        format!(
            "int main(int argc, char **argv)\n{{\n    {} result;\n\n    croft_arguments_set(argc, argv);\n{}    \
             {}(&result);\n{failure}    return {status};\n}}\n",
            self.c_type(&result),
            constant::INIT_CALL,
            c_name(&self.start)
        )
    }

    /// `croft_error_name`, which gives each error's name for messages.
    pub fn error_names(&self, prototypes: &mut Vec<String>) -> String {
        let signature = "const char *croft_error_name(croft_u16 code)";
        prototypes.push(format!("{signature};"));

        let mut body = String::new();

        for (error, _) in self.errors() {
            let name = format!("{}.{}", error.context, error.name);

            body.push_str(&format!(
                "    if (code == {}) {{\n        return {};\n    }}\n",
                error_code(&error),
                self.c_text(&name)
            ));
        }

        format!("{signature}\n{{\n{body}    (void) code;\n    return \"an unknown error\";\n}}\n\n")
    }
}
