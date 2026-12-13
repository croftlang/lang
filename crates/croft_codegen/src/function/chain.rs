//! Chains. A function whose last parameter is a `Next` takes it as a
//! `const croft_next *`. `run` fills one in with the list, where the chain
//! has got to, the end, and the C function that runs the rest of a chain of
//! the list's named signature: it calls the next item, giving it a
//! `croft_next` one further on, or the end once the list is done. Calling
//! `next` calls that function through the `croft_next`, so a function can
//! run the rest of a chain of any named signature that ends the same way.
//! The values passed along aren't copied.

use croft_analysis::types::Resolved;
use croft_analysis::Type;
use croft_syntax::ast::{Argument, Expr, ExprKind};

use super::range::Span;
use super::{Into, Writer};
use crate::names::{c_name, c_parameter};
use crate::Generator;

/// What calling a `Next` takes and gives back, the parameters and result of
/// the named signature that ends its chain, with the values each whole
/// number can be, and the C name of the `Next` parameter itself.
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
    pub(crate) fn chain_shape(&self, parameters: &[(String, Type)]) -> Option<Shape> {
        let (next, Type::Next(Some(end))) = parameters.last()? else {
            return None;
        };

        let parameters = self.signature_parameters(end);
        let ranges = self.signature_ranges(end, &parameters);

        Some(Shape {
            parameters,
            ranges,
            result: self.signature_result(end),
            next: c_parameter(next),
        })
    }

    /// The parameters of the function that runs the rest of a chain of
    /// `shape`, with the values each whole number can be: the end's, under
    /// names of their own, then the `croft_next`.
    fn runner_parameters(&self, shape: &Shape) -> (Vec<(String, Type)>, Vec<Option<Span>>) {
        let mut parameters: Vec<(String, Type)> = (shape.parameters.iter().enumerate())
            .map(|(index, (_, ty))| (format!("given{index}"), ty.clone()))
            .collect();
        parameters.push(("chain".to_string(), Type::Next(None)));

        let mut ranges = shape.ranges.clone();
        ranges.push(None);

        (parameters, ranges)
    }

    /// The C function that runs the rest of a chain of `signature`, whose
    /// end is `end`, written the first time a list of it is run.
    fn chain_runner(&self, signature: &Resolved, end: &Resolved, shape: &Shape) -> String {
        let name = format!("{}_next", c_name(signature));

        if self.chains.borrow().contains_key(&name) {
            return name;
        }

        let (parameters, ranges) = self.runner_parameters(shape);
        let result = Some(&shape.result);
        let written = self.ranged_signature(&name, &[], &parameters, &ranges, result);

        let given: Vec<String> = (parameters.iter().take(shape.parameters.len()))
            .map(|(name, _)| c_parameter(name))
            .collect();

        let call = |held: &str, signature: &Resolved, rest: Option<&str>| {
            let mut passed = given.clone();
            passed.extend(rest.map(str::to_string));
            passed.push("out".to_string());

            if self.is_closing(signature) {
                passed.insert(0, format!("&{held}->captured"));
                format!("{held}->call({});", passed.join(", "))
            } else {
                format!("(*{held})({});", passed.join(", "))
            }
        };

        let item_type = c_name(signature);
        let end_type = c_name(end);
        let to_item = call("item", signature, Some("&rest"));
        let to_end = call("end", end, None);

        let code = format!(
            "{written}\n{{\n    croft_next rest;\n    const {item_type} *item;\n    \
             const {end_type} *end;\n\n    \
             if (p_chain->at < p_chain->length) {{\n        \
             item = (const {item_type} *)p_chain->items + p_chain->at;\n        \
             rest = *p_chain;\n        rest.at++;\n        {to_item}\n        \
             return;\n    }}\n\n    \
             end = (const {end_type} *)p_chain->last;\n    {to_end}\n}}\n\n"
        );

        let prototype = format!("{written};");
        (self.chains.borrow_mut()).insert(name.clone(), (name.clone(), prototype, code));

        name
    }

    /// The chain a list of `signature` runs: its end, and the shape of
    /// calling its `Next`.
    fn signature_chain(&self, signature: &Resolved) -> Option<(Resolved, Shape)> {
        let parameters = self.signature_parameters(signature);

        let Some((_, Type::Next(Some(end)))) = parameters.last() else {
            return None;
        };

        Some((end.clone(), self.chain_shape(&parameters)?))
    }

    /// The C function for each chain the program runs, with its prototype
    /// added to `prototypes`.
    pub fn chain_functions(&self, prototypes: &mut Vec<String>) -> String {
        let chains = self.chains.borrow();

        prototypes.extend(chains.values().map(|(_, prototype, _)| prototype.clone()));
        chains.values().map(|(_, _, code)| code.as_str()).collect()
    }
}

impl<'g, 'a> Writer<'g, 'a> {
    /// `next(ctx)`: runs the rest of the chain through the function its
    /// `croft_next` names, passing the arguments and the `croft_next`.
    pub fn call_next(&mut self, arguments: &[Argument], into: Into<'_>) -> String {
        let Some(shape) = self.chain.clone() else {
            return "0".to_string();
        };

        let (parameters, ranges) = self.gen.runner_parameters(&shape);
        let result = Some(&shape.result);
        let runner = self
            .gen
            .ranged_signature("(*)", &[], &parameters, &ranges, result);

        let mut passed = self.pass_all(arguments, &shape.parameters, "next");
        passed.push(shape.next.clone());

        let function = format!("(({runner}){}->run)", shape.next);
        self.call_to(&function, passed, &shape.result, into)
    }

    /// `middleware.run(ctx, end)`: runs `list`'s items as a chain of
    /// `signature`, ending with `end`.
    pub fn run_chain(
        &mut self,
        callee: &Expr,
        signature: &Resolved,
        arguments: &[Argument],
        into: Into<'_>,
    ) -> String {
        let (ExprKind::Field(list, _), Some((last, given))) =
            (&callee.kind, arguments.split_last())
        else {
            return "0".to_string();
        };

        let Some((end, shape)) = self.gen.signature_chain(signature) else {
            return "0".to_string();
        };

        let list_type = self.gen.facts.type_of(list.id).clone();
        let items = self.value(list, &list_type);

        // The end is pointed at, so it's kept in a place of its own.
        let end_type = Type::Signature(end.clone());
        let ending = self.temp(&end_type);
        self.value_into(&ending, &last.value, &end_type);

        let passed = self.pass_all(given, &shape.parameters, "run");
        let runner = self.gen.chain_runner(signature, &end, &shape);

        let chain = self.temp(&Type::Next(None));
        self.line(format!("{chain}.items = (const void *){items}.items;"));
        self.line(format!("{chain}.length = {items}.length;"));
        self.line(format!("{chain}.at = 0;"));
        self.line(format!("{chain}.last = (const void *)&{ending};"));
        self.line(format!("{chain}.run = (void (*)(void)){runner};"));

        let mut passed = passed;
        passed.push(format!("&{chain}"));

        self.call_to(&runner, passed, &shape.result, into)
    }
}
