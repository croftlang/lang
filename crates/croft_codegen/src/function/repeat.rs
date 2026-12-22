//! Loops: `loop { ... }` until `break`, or once for each value of a counter.

use croft_analysis::Type;
use croft_syntax::ast::{Expr, ExprKind, LoopCounter};

use super::range::{narrowed, Span, WHOLE_HIGH};
use super::{usage, Writer};
use crate::names::c_local;
use crate::types::width::width_for;

impl<'g, 'a> Writer<'g, 'a> {
    /// `loop { ... }`, with a counter when it has one.
    pub fn repeat(&mut self, counter: Option<&LoopCounter>, block: &Expr) -> String {
        let ExprKind::Block(statements) = &block.kind else {
            return "0".to_string();
        };

        self.push_scope();

        // A counter that may reach the highest whole number stops there
        // itself, since one more would go past 32 bits.
        let mut last = None;

        // A counter's constraints besides the `Range` that gives its bounds,
        // as tests that say whether the body runs for its value.
        let mut allowed = Vec::new();

        match counter {
            Some(counter) => {
                let found = (counter.constraints.iter())
                    .position(|constraint| !constraint.each && constraint.name.text() == "Range");

                let range = found.map(|at| &counter.constraints[at]);

                let arguments = range.map_or(&[][..], |r| &r.arguments[..]);

                let bounds: Vec<String> = (arguments.iter())
                    .map(|a| self.value(a, &Type::Int))
                    .collect();

                let base = c_local(&counter.name.name);

                // When its bounds are known the counter is kept in the
                // smallest type that holds them, and one past the last, which
                // ends the loop.
                let known = match arguments {
                    [low, high] => self.range_of(low).zip(self.range_of(high)),
                    _ => None,
                };

                let (variable, c_type) = match known {
                    Some((low, high)) => {
                        let c_type = width_for(low.low, high.high.saturating_add(1));
                        let variable = self.raw_variable(&base, c_type);

                        self.note_range(&variable, Span::new(low.low, high.high));
                        (variable, c_type)
                    }
                    None => (self.variable(&base, &Type::Int), "croft_int"),
                };

                // A native given the counter takes it in a type that holds
                // its `Range`, when both of its ends are constants.
                let written = self.declared_let_range(&counter.constraints);
                self.note_written_range(&variable, written);

                let (low, high) = (
                    bounds.first().cloned().unwrap_or_default(),
                    bounds.get(1).cloned().unwrap_or_default(),
                );

                // A counter that ends at the highest whole number always
                // keeps to it, so only the break at the end stops the loop.
                let condition = match known {
                    Some((_, high)) if high.low >= WHOLE_HIGH => String::new(),
                    _ => format!(" {variable} <= {high}"),
                };

                // The other constraints' arguments are worked out once,
                // before the loop starts, as its bounds are.
                let others: Vec<_> = (counter.constraints.iter().enumerate())
                    .filter(|(at, _)| Some(*at) != found)
                    .map(|(_, constraint)| {
                        (constraint, self.hold_arguments(&Type::Int, constraint))
                    })
                    .collect();

                // The first value is cast to the counter's type, as a `let`'s is.
                let first = narrowed(&low, c_type);

                self.open(format!(
                    "for ({variable} = {first};{condition}; {variable}++)"
                ));

                if known.is_none_or(|(_, high)| high.high >= WHOLE_HIGH) {
                    last = Some(format!("if ({variable} == {high}) break;"));
                }

                for (constraint, held) in &others {
                    if let Some(test) =
                        self.constraint_test(&variable, &Type::Int, constraint, held)
                    {
                        allowed.push(test);
                    }
                }

                self.bind(&counter.name.name, variable, Type::Int);
            }
            None => self.open("for (;;)"),
        }

        // The body runs only for the values every constraint allows. The
        // break at the end stays outside it, so a counter whose last value is
        // ruled out still stops there.
        if !allowed.is_empty() {
            self.open(format!("if ({})", allowed.join(" && ")));
        }

        self.block(statements, &Type::Unit);

        if !allowed.is_empty() {
            self.close();
        }

        if let Some(last) = last {
            self.line(last);
        }

        self.close();
        self.pop_scope();

        // A `loop` with no counter and no `break` of its own never ends, so
        // nothing written after it could run.
        if counter.is_none() && !usage::breaks_out(block) {
            self.never_carry_on();
        }

        "0".to_string()
    }
}
