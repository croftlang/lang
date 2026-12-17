//! Commands and factories. A command changes its aggregate in a place its
//! caller gives it, which may be where the aggregate already is, and a
//! factory makes a new one there; each says whether every constraint and
//! invariant held, unless its aggregate can't fail.

use croft_analysis::symbols::SymbolKind;
use croft_analysis::types::Resolved;
use croft_analysis::Type;
use croft_syntax::ast::{AggregateDecl, FunctionDecl, Invariant};

use super::constraints::{CheckPlace, Checked};
use crate::function::usage::computes_with;
use crate::function::{OwnFields, Returns, Writer};
use crate::names::{c_member_name, c_name, event_kind};
use crate::Generator;

impl<'a> Generator<'a> {
    /// Every factory and command of every aggregate, as C. Adds their
    /// prototypes to `prototypes`.
    pub fn commands(&self, prototypes: &mut Vec<String>) -> String {
        let mut out = String::new();

        for found in self.model.all(SymbolKind::Aggregate) {
            let context = &self.program.contexts[&found.context];

            let Some(aggregate) = context
                .aggregates
                .iter()
                .find(|a| a.name.name == found.name)
            else {
                continue;
            };

            for factory in &aggregate.factories {
                out.push_str(&self.factory(&found, aggregate, factory, prototypes));
            }

            for command in &aggregate.commands {
                out.push_str(&self.command(&found, aggregate, command, prototypes));
            }
        }

        out
    }

    /// A command as a C function taking its aggregate as `p_self` and the
    /// place for the changed one as `p_changed`, which may be the same: it
    /// copies the aggregate across unless they are, then runs the body on
    /// `p_changed`, so `set cargo = issue Load(...) on cargo?` changes the
    /// cargo where it is. One that can fail says whether every constraint
    /// and invariant held in `out`; whoever calls it gives it a `p_changed`
    /// that's only read if it didn't fail.
    fn command(
        &self,
        found: &Resolved,
        aggregate: &AggregateDecl,
        command: &FunctionDecl,
        prototypes: &mut Vec<String>,
    ) -> String {
        let aggregate_type = Type::Named(found.clone());
        let never_fails = self.never_fails(found);
        let result = (!never_fails).then(command_status);
        let parameters = self.command_parameters(found, &command.name.name);
        let c_type = self.c_type(&aggregate_type);
        let leading = [
            format!("const {c_type} *p_self"),
            format!("{c_type} *p_changed"),
        ];
        let name = c_member_name(found, &command.name.name);

        let declared: Vec<&[croft_syntax::ast::ConstraintUse]> = (command.parameters.iter())
            .flatten()
            .map(|p| p.constraints.as_slice())
            .collect();

        let ranges = self.parameter_ranges(&found.context, &parameters, &declared);
        let signature = self.signature(&name, &leading, &parameters, result.as_ref());
        prototypes.push(format!("{signature};"));

        let mut writer = Writer::new(self, &found.context, Returns::Command);
        writer.label = format!("{}.{}", found.name, command.name.name);
        writer.aggregate = Some(found.name.clone());
        writer.never_fails = never_fails;
        writer.undoes_events = !never_fails && self.raises_events(found);
        writer.keeps_static = self.keeps_static(found, &parameters).then(|| name.clone());

        let declared_fields = self.model.fields(found);

        let fields = (declared_fields.iter())
            .map(|(name, ty, _)| (name.clone(), ty.clone()))
            .collect();

        let constraints = (declared_fields.iter())
            .map(|(name, _, field)| (name.clone(), field.constraints.clone()))
            .collect();

        writer.reserve("p_self");
        writer.reserve("p_changed");

        let changed = "(*p_changed)";

        writer.own = Some(OwnFields {
            prefix: format!("{changed}."),
            fields,
            owner: Some(found.clone()),
            label: found.name.clone(),
            constraints,
        });

        writer.open("if (p_changed != p_self)");
        writer.line(format!("{changed} = *p_self;"));
        writer.close();

        // Where its events start, to undo them if it fails.
        if writer.undoes_events {
            writer.mark_events();
        }

        writer.bind_parameters(&parameters);
        writer.note_parameter_ranges(&parameters, &ranges);
        writer.note_parameter_lengths(&parameters, &declared);

        let label = format!("{}.{}", found.name, command.name.name);

        let place = CheckPlace {
            context: &found.context,
            aggregate: Some(&found.name),
            label: &label,
        };

        let declared = command.parameters.iter().flatten();

        let checked: Vec<Checked> = (parameters.iter().zip(declared))
            .map(|((name, ty), p)| {
                (
                    name.clone(),
                    ty.clone(),
                    &p.constraints[..],
                    p.types.first(),
                )
            })
            .collect();

        if let Some(call) = self.argument_check(&name, &place, &checked) {
            writer.line(&call);
        }

        writer.constraint_failures(&checked);

        // Once checked, a whole number whose `Range` fits a narrower C type
        // is worked with as a copy in that type.
        writer.narrow_parameters(&parameters, &ranges, |name| works_with(command, name));

        writer.preconditions(&command.preconditions, &command.name.name);

        if let Some(body) = &command.body {
            writer.value(body, &Type::Unit);
        }

        writer.invariants(found, aggregate, changed);
        writer.check_fields(changed, &aggregate_type);

        if !never_fails {
            writer.line("out->ok = 1;");
            writer.line("out->value = 0;");
        }

        writer.finish(&signature)
    }

    /// `Cargo_Book(p_made, args..., out)`: runs the body, which makes the
    /// aggregate straight in `p_made`, and says in `out` whether every
    /// constraint and invariant held, if it can fail.
    fn factory(
        &self,
        found: &Resolved,
        aggregate: &AggregateDecl,
        factory: &FunctionDecl,
        prototypes: &mut Vec<String>,
    ) -> String {
        let aggregate_type = Type::Named(found.clone());
        let never_fails = self.never_fails(found);
        let result = (!never_fails).then(command_status);
        let parameters = self.factory_parameters(found, &factory.name.name);
        let name = c_member_name(found, &factory.name.name);
        let leading = [format!("{} *p_made", self.c_type(&aggregate_type))];
        let signature = self.signature(&name, &leading, &parameters, result.as_ref());
        prototypes.push(format!("{signature};"));

        let mut writer = Writer::new(self, &found.context, Returns::Command);
        writer.label = format!("{}.{}", found.name, factory.name.name);
        writer.aggregate = Some(found.name.clone());
        writer.factory = true;
        writer.never_fails = never_fails;
        writer.undoes_events = !never_fails && self.raises_events(found);
        writer.keeps_static = self.keeps_static(found, &parameters).then(|| name.clone());
        writer.reserve("p_made");

        let made = "(*p_made)";

        // Where its events start, to undo them if it fails, and to give
        // them their source once the aggregate is made.
        writer.events_mark = self.raises_events(found).then(|| writer.mark_events());

        writer.bind_parameters(&parameters);

        let label = format!("{}.{}", found.name, factory.name.name);

        let place = CheckPlace {
            context: &found.context,
            aggregate: Some(&found.name),
            label: &label,
        };

        let declared = factory.parameters.iter().flatten();

        let checked: Vec<Checked> = (parameters.iter().zip(declared))
            .map(|((name, ty), p)| {
                (
                    name.clone(),
                    ty.clone(),
                    &p.constraints[..],
                    p.types.first(),
                )
            })
            .collect();

        if let Some(call) = self.argument_check(&name, &place, &checked) {
            writer.line(&call);
        }

        writer.constraint_failures(&checked);

        let declared: Vec<&[croft_syntax::ast::ConstraintUse]> = (factory.parameters.iter())
            .flatten()
            .map(|p| p.constraints.as_slice())
            .collect();

        let ranges = self.parameter_ranges(&found.context, &parameters, &declared);

        // Once checked, a whole number whose `Range` fits a narrower C type
        // is worked with as a copy in that type.
        writer.narrow_parameters(&parameters, &ranges, |name| works_with(factory, name));

        writer.preconditions(&factory.preconditions, &factory.name.name);

        if let Some(body) = &factory.body {
            writer.value_into(made, body, &aggregate_type);
        }

        writer.give_back_made(found, aggregate);
        writer.finish(&signature)
    }
}

/// What a command or factory that can fail gives back in `out`: whether it
/// did, and its error if so. The aggregate itself goes where its caller says.
pub fn command_status() -> Type {
    Type::result(Type::Unit, Type::Errors(Vec::new()))
}

impl<'g, 'a> Writer<'g, 'a> {
    /// Ends a factory whose body has made its aggregate in `(*p_made)`, at
    /// the end of the body or where a guard gives it back early: holds it to
    /// its invariants, gives its events their source, and says it worked.
    /// The record or `with` that made it checked its fields.
    pub(crate) fn give_back_made(&mut self, found: &Resolved, aggregate: &AggregateDecl) {
        let made = "(*p_made)";
        self.invariants(found, aggregate, made);

        if let Some(mark) = self.events_mark.clone() {
            self.claim_events(found, &mark, made);
        }

        if !self.never_fails {
            self.line("out->ok = 1;");
            self.line("out->value = 0;");
        }
    }

    /// `give_back_made` for the factory being written, found by name.
    pub(crate) fn give_back_this_made(&mut self) {
        let Some(name) = self.aggregate.clone() else {
            return;
        };

        let gen = self.gen;
        let context = &gen.program.contexts[&self.context];

        let Some(aggregate) = context.aggregates.iter().find(|a| a.name.name == name) else {
            return;
        };

        let found = Resolved {
            context: self.context.clone(),
            name,
            kind: SymbolKind::Aggregate,
        };

        self.give_back_made(&found, aggregate);
    }

    /// Keeps where the events raised from here on start in `mark`, and
    /// gives back its name.
    fn mark_events(&mut self) -> String {
        let mark = self.raw_variable("mark", "croft_u16");

        self.line(format!("{mark} = croft_events_mark();"));
        self.line(format!("(void) {mark};"));
        mark
    }

    /// Fails with an invariant's error when `value` breaks it.
    fn invariants(&mut self, found: &Resolved, aggregate: &AggregateDecl, value: &str) {
        for invariant in &aggregate.invariants {
            let Some(holds) = self.invariant_holds(found, invariant, value) else {
                continue;
            };

            self.open(format!("if (!{holds})"));

            let error = invariant
                .error
                .as_ref()
                .map_or("0".to_string(), |error| self.invariant_error(error));

            self.fail(&error);
            self.close();
        }
    }

    /// A C expression that is true when the aggregate `value` keeps
    /// `invariant`, or `None` when it names no constraint.
    pub(crate) fn invariant_holds(
        &mut self,
        found: &Resolved,
        invariant: &Invariant,
        value: &str,
    ) -> Option<String> {
        let constraint = self.gen.model.resolve(
            &found.context,
            Some(&found.name),
            &invariant.constraint.name,
        );

        let constraint = constraint.filter(|c| c.kind == SymbolKind::Constraint)?;

        let rest: Vec<(String, Type)> = self
            .gen
            .parameters_of(&constraint)
            .into_iter()
            .skip(1)
            .collect();

        let arguments: Vec<croft_syntax::ast::Argument> = (invariant.constraint.arguments.iter())
            .map(|value| croft_syntax::ast::Argument {
                name: None,
                value: value.clone(),
            })
            .collect();

        let mut passed = vec![(format!("&{value}"), Type::Named(found.clone()))];
        passed.extend(self.pass_to_constraint(&arguments, &rest));

        Some(self.call_constraint(&constraint, passed, None))
    }

    /// Gives each event a factory raised its source and key, which only
    /// exist once the body has made the aggregate.
    fn claim_events(&mut self, owner: &Resolved, mark: &str, made: &str) {
        let emitted = self.emitted.clone();

        if emitted.is_empty() {
            return;
        }

        let identity = format!("{made}.{}", self.gen.identity_field(owner));
        let key = self.gen.event_key(owner, &identity);
        let index = self.raw_variable("index", "croft_u16");

        self.open(format!(
            "for ({index} = {mark}; {index} < croft_events_mark(); {index}++)"
        ));

        self.line(format!("croft_events_at({index})->key = {key};"));

        for event in emitted {
            self.line(format!(
                "if (croft_events_at({index})->kind == {}) croft_events_at({index})->as.{}.source = {identity};",
                event_kind(&event),
                c_name(&event)
            ));
        }

        self.close();
    }

    /// The error after an invariant's `or`. Invariants are not bodies, so the
    /// checker left no notes on it; the name is looked up here.
    fn invariant_error(&mut self, error: &croft_syntax::ast::Expr) -> String {
        let path = crate::function::path_of(error);
        let aggregate = self.aggregate.clone();

        let found = path.and_then(|path| {
            self.gen
                .model
                .resolve(&self.context, aggregate.as_deref(), &path)
        });

        match found {
            Some(error) if error.kind == SymbolKind::Error => self.error_value(&error),
            _ => self.value(error, &Type::Errors(Vec::new())),
        }
    }
}

/// Whether `function`'s body or contract works anything out from its
/// parameter `name` (`computes_with`).
fn works_with(function: &FunctionDecl, name: &str) -> bool {
    function
        .body
        .as_ref()
        .is_some_and(|body| computes_with(body, name))
        || (function.preconditions.iter()).any(|line| computes_with(line, name))
}
