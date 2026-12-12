//! Chains. A function whose last parameter is a `Next` takes it as a
//! `const croft_next *`, and calling it runs the rest of the chain through
//! a C function written once for each shape of chain: it calls the next
//! item of the list, giving it a `croft_next` one further on, or the end of
//! the chain once the list is done. The values passed along aren't copied.

use croft_analysis::types::Resolved;
use croft_analysis::Type;
use croft_syntax::ast::{Argument, Expr, ExprKind};

use super::range::Span;
use super::{Into, Returns, Writer};
use crate::names::c_parameter;
use crate::Generator;

/// What calling a `Next` takes and gives back: the parameters before it,
/// with the values each whole number can be, the result, and the C name of
/// the `Next` parameter itself.
#[derive(Clone)]
pub(crate) struct Shape {
    parameters: Vec<(String, Type)>,
    ranges: Vec<Option<Span>>,
    result: Type,
    next: String,
}

impl<'a> Generator<'a> {
    /// The shape of the chain a function with `parameters` runs the rest
    /// of, when its last parameter is a `Next`.
    pub(crate) fn chain_shape(
        &self,
        parameters: &[(String, Type)],
        ranges: &[Option<Span>],
        returns: &Returns,
    ) -> Option<Shape> {
        let ((next, Type::Next(chain)), others) = parameters.split_last()? else {
            return None;
        };

        // A `Next<Middleware>` runs the rest of a chain of `Middleware`,
        // whatever else the function takes.
        if let Some(chain) = chain {
            let shape = self.signature_chain(chain)?;
            return Some(Shape {
                next: c_parameter(next),
                ..shape
            });
        }

        let Returns::Value(result) = returns else {
            return None;
        };

        Some(Shape {
            parameters: others.to_vec(),
            ranges: ranges.iter().take(others.len()).copied().collect(),
            result: result.clone(),
            next: c_parameter(next),
        })
    }

    /// The shape of a chain of `signature`, a named signature whose last
    /// parameter is a `Next`.
    fn signature_chain(&self, signature: &Resolved) -> Option<Shape> {
        let parameters = self.signature_parameters(signature);
        let ranges = self.signature_ranges(signature, &parameters);
        let result = self.signature_result(signature);

        self.chain_shape(&parameters, &ranges, &Returns::Value(result))
    }

    /// The C function that runs the rest of a chain of `shape`, written
    /// the first time a chain of that shape is run.
    fn chain_runner(&self, shape: &Shape) -> String {
        let parameters: Vec<(String, Type)> = (shape.parameters.iter().enumerate())
            .map(|(index, (_, ty))| (format!("given{index}"), ty.clone()))
            .collect();

        let mut with_next = parameters.clone();
        with_next.push(("chain".to_string(), Type::Next(None)));

        let mut ranges = shape.ranges.clone();
        ranges.push(None);

        let result = Some(&shape.result);
        let key = self.ranged_signature("", &[], &with_next, &ranges, result);

        if let Some((name, ..)) = self.chains.borrow().get(&key) {
            return name.clone();
        }

        let name = format!("croft_next_{}", self.chains.borrow().len());
        let written = self.ranged_signature(&name, &[], &with_next, &ranges, result);
        let item = self.ranged_signature("(* const *)", &[], &with_next, &ranges, result);
        let last = self.ranged_signature("(*)", &[], &parameters, &shape.ranges, result);

        let mut passed: Vec<String> = parameters
            .iter()
            .map(|(name, _)| c_parameter(name))
            .collect();
        passed.push("&rest".to_string());
        passed.push("out".to_string());
        let to_item = passed.join(", ");

        passed.remove(passed.len() - 2);
        let to_last = passed.join(", ");

        let code = format!(
            "{written}\n{{\n    croft_next rest;\n\n    \
             if (p_chain->at < p_chain->length) {{\n        \
             rest = *p_chain;\n        rest.at++;\n        \
             (({item})p_chain->items)[p_chain->at]({to_item});\n        \
             return;\n    }}\n\n    \
             (({last})p_chain->last)({to_last});\n}}\n\n"
        );

        let prototype = format!("{written};");
        (self.chains.borrow_mut()).insert(key, (name.clone(), prototype, code));

        name
    }

    /// The C function for each shape of chain the program runs, with its
    /// prototype added to `prototypes`.
    pub fn chain_functions(&self, prototypes: &mut Vec<String>) -> String {
        let chains = self.chains.borrow();
        let mut written: Vec<&(String, String, String)> = chains.values().collect();
        written.sort_by(|a, b| a.0.cmp(&b.0));

        prototypes.extend(written.iter().map(|(_, prototype, _)| prototype.clone()));
        written.iter().map(|(_, _, code)| code.as_str()).collect()
    }
}

impl<'g, 'a> Writer<'g, 'a> {
    /// `next(ctx)`: runs the rest of the chain, passing the arguments and
    /// this function's own `Next`.
    pub fn call_next(&mut self, arguments: &[Argument], into: Into<'_>) -> String {
        let Some(shape) = self.chain.clone() else {
            return "0".to_string();
        };

        let runner = self.gen.chain_runner(&shape);
        let mut passed = self.pass_all(arguments, &shape.parameters, "next");
        passed.push(shape.next.clone());

        self.call_to(&runner, passed, &shape.result, into)
    }

    /// `middleware.run(ctx, last)`: runs `list`'s items as a chain of
    /// `signature`, ending with `last`, a value of `end`.
    pub fn run_chain(
        &mut self,
        callee: &Expr,
        signature: &Resolved,
        end: &Resolved,
        arguments: &[Argument],
        into: Into<'_>,
    ) -> String {
        let (ExprKind::Field(list, _), Some((last, given))) =
            (&callee.kind, arguments.split_last())
        else {
            return "0".to_string();
        };

        let Some(shape) = self.gen.signature_chain(signature) else {
            return "0".to_string();
        };

        let list_type = self.gen.facts.type_of(list.id).clone();
        let items = self.value(list, &list_type);
        let ending = self.value(&last.value, &Type::Signature(end.clone()));
        let passed = self.pass_all(given, &shape.parameters, "run");

        let chain = self.temp(&Type::Next(None));
        self.line(format!("{chain}.items = (const void *){items}.items;"));
        self.line(format!("{chain}.length = {items}.length;"));
        self.line(format!("{chain}.at = 0;"));
        self.line(format!("{chain}.last = (void (*)(void)){ending};"));

        let runner = self.gen.chain_runner(&shape);
        let mut passed = passed;
        passed.push(format!("&{chain}"));

        self.call_to(&runner, passed, &shape.result, into)
    }
}
