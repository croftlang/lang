//! Failing: `?` passes a failure up, and `or` fails with a chosen error.

use croft_analysis::Type;
use croft_syntax::ast::Expr;

use super::{Returns, Writer};

impl<'g, 'a> Writer<'g, 'a> {
    /// Ends the function with an error. A command also undoes its events.
    /// One that can't fail never gets here: the checker only lets it fail
    /// with its aggregate's errors, and it has none.
    pub fn fail(&mut self, error: &str) {
        match &self.returns {
            Returns::Value(Type::Result(..)) => {
                self.line("out->ok = 0;");
                self.line(format!("out->error = {error};"));
            }
            Returns::Command => {
                debug_assert!(!self.never_fails, "{} can't fail", self.label);

                if self.undoes_events {
                    self.line("croft_events_rollback(mark);");
                }

                self.line("out->ok = 0;");
                self.line(format!("out->error = {error};"));
            }
            _ => {}
        }

        self.line("return;");
    }

    /// `value?`. An `issue` or factory call that can't fail gives back its
    /// aggregate with nothing to check.
    pub fn try_value(&mut self, inner: &Expr) -> String {
        if self.never_failing(inner).is_some() {
            return self.made_never_failing(inner, None);
        }

        let (result, ty) = self.eval(inner, None);
        self.open(format!("if (!{result}.ok)"));
        self.fail(&format!("{result}.error"));
        self.close();

        match ty {
            Type::Result(value, _) => self.typed(format!("{result}.value"), &value),
            _ => format!("{result}.value"),
        }
    }

    /// `value or Error` on a `Result`, an `Option` or a `Bool`.
    pub fn or_else(&mut self, inner: &Expr, error: &Expr, _ty: &Type) -> String {
        let (value, inner_type) = self.eval(inner, None);

        let (failed, success) = match inner_type {
            Type::Result(item, _) => (
                format!("!{value}.ok"),
                self.typed(format!("{value}.value"), &item),
            ),
            Type::Option(item) => (
                format!("!{value}.some"),
                self.typed(format!("{value}.value"), &item),
            ),
            _ => (format!("!{value}"), "0".to_string()),
        };

        self.open(format!("if ({failed})"));

        let error = self.value(error, &Type::Errors(Vec::new()));
        self.fail(&error);
        self.close();

        success
    }
}
