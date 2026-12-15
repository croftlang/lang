//! Issuing commands: on an aggregate value held, or on one loaded by its identity.

use croft_syntax::ast::{Argument, Expr, ExprId, ExprKind, Identifier, Issue};
use croft_syntax::Span;

use super::{BodyChecker, BodyKind};
use crate::check::data::expr_path;
use crate::facts::Meaning;
use crate::symbols::SymbolKind;
use crate::types::{Resolved, Type};

impl<'c, 'a> BodyChecker<'c, 'a> {
    /// `issue Cmd(...) on room` gives back the changed room, in a `Result`
    /// unless the room can't fail. `issue Cmd(...) on Room(id)` loads,
    /// changes and saves it, so only services and policies can.
    pub(super) fn issue(&mut self, id: ExprId, issue: &Issue, span: Span) -> Type {
        if matches!(
            self.kind,
            BodyKind::Command(_) | BodyKind::Constraint | BodyKind::Constant
        ) {
            self.error("only services, policies and functions can issue commands; a command changes one aggregate", span);
        }

        if matches!(self.kind, BodyKind::Factory(_)) {
            self.error(
                "a factory can't issue commands; it only makes its own aggregate",
                span,
            );
        }

        let (aggregate, by_identity) = match self.loaded_aggregate(&issue.target) {
            Some(aggregate) => (Some(aggregate), true),
            None => match self.expr(&issue.target, None) {
                Type::Named(named) if named.kind == SymbolKind::Aggregate => (Some(named), false),
                Type::Unknown => (None, false),
                other => {
                    self.error(
                        format!("commands are issued on an aggregate, not on `{other}`"),
                        issue.target.span,
                    );

                    (None, false)
                }
            },
        };

        let Some(aggregate) = aggregate else {
            for argument in &issue.arguments {
                self.expr(&argument.value, None);
            }

            return Type::Unknown;
        };

        let meaning = if by_identity {
            Meaning::IssueByIdentity(aggregate.clone())
        } else {
            Meaning::IssueOnValue(aggregate.clone())
        };

        self.note(Some(id), meaning);
        self.issue_arguments(&aggregate, &issue.command, &issue.arguments);

        let errors = self
            .checker
            .lookup(&aggregate.context, &format!("{}.Error", aggregate.name));

        let errors = errors.map_or(Type::Unknown, Type::Named);

        if !by_identity && self.checker.never_fails(&aggregate) {
            return Type::Named(aggregate);
        }

        if !by_identity {
            return Type::result(Type::Named(aggregate), errors);
        }

        let mut all = vec![errors];
        let repository = self.checker.repository_for(&aggregate);

        match repository.and_then(|r| self.checker.find_and_save(&r)) {
            Some((find, save)) => {
                for result in [find.result, save.result] {
                    if let Type::Result(_, error) = result {
                        match *error {
                            Type::Errors(errors) => all.extend(errors),
                            error => all.push(error),
                        }
                    }
                }
            }
            None => all.push(self.checker.storage_error()),
        }

        let mut errors: Vec<Type> = Vec::new();

        for error in all {
            if !errors.contains(&error) {
                errors.push(error);
            }
        }

        Type::result(Type::Unit, Type::Errors(errors))
    }

    /// The aggregate named by an `on Room(id)` target, after checking `id`.
    pub(super) fn loaded_aggregate(&mut self, target: &Expr) -> Option<Resolved> {
        let ExprKind::Call(callee, arguments) = &target.kind else {
            return None;
        };

        let path = expr_path(callee)?;

        let aggregate = self
            .checker
            .resolve(&self.scope, &path)
            .filter(|f| f.kind == SymbolKind::Aggregate)?;

        if !matches!(self.kind, BodyKind::Service | BodyKind::Policy) {
            self.error(
                "only services and policies can load an aggregate by its identity",
                target.span,
            );
        }

        match self.checker.repository_for(&aggregate) {
            None => self.error(
                format!("`{}` has no repository to load it from", aggregate.name),
                target.span,
            ),
            Some(repository) if self.checker.find_and_save(&repository).is_none() => {
                let message = format!(
                    "issuing a command on `{}(...)` loads and saves it through `{}`, which needs a find by identity that fails with `{}.NotFound`, and a save",
                    aggregate.name, repository.name, aggregate.name
                );

                self.error(message, target.span);
            }
            Some(_) => {}
        }

        let identity = self.checker.identity_of(&aggregate);
        let parameters = [("identity".to_string(), identity)];
        self.check_arguments(arguments, &parameters, &aggregate.name, target.span, false);

        Some(aggregate)
    }

    /// Checks a command's arguments against its parameters and its contract,
    /// and notes the command for editors.
    pub(super) fn issue_arguments(
        &mut self,
        aggregate: &Resolved,
        command: &Identifier,
        arguments: &[Argument],
    ) {
        let scope = self.checker.scope_of(aggregate);

        let decl = scope
            .context
            .aggregates
            .iter()
            .find(|a| a.name.name == aggregate.name);

        let Some(command_decl) =
            decl.and_then(|a| a.commands.iter().find(|c| c.name.name == command.name))
        else {
            self.error(
                format!("`{}` has no command `{}`", aggregate.name, command.name),
                command.span,
            );

            return;
        };

        let reference = crate::facts::Reference {
            span: command.span,
            name: command.name.clone(),
            target: Resolved {
                context: aggregate.context.clone(),
                name: format!("{}.{}", aggregate.name, command.name),
                kind: crate::symbols::SymbolKind::Command,
            },
        };

        self.checker.references.get_mut().push(reference);

        let parameters: Vec<(String, Type)> = (command_decl.parameters.iter().flatten())
            .map(|p| (p.name.name.clone(), self.checker.parameter_type(&scope, p)))
            .collect();

        self.check_arguments(arguments, &parameters, &command.name, command.span, true);

        let names: Vec<&Identifier> = (command_decl.parameters.iter().flatten())
            .map(|p| &p.name)
            .collect();

        let owner = Resolved {
            context: aggregate.context.clone(),
            name: format!("{}.{}", aggregate.name, command.name),
            kind: crate::symbols::SymbolKind::Command,
        };

        let kind = crate::facts::MemberKind::Parameter;
        self.note_argument_names(arguments, &names, &parameters, owner, kind);

        let name = command.name.clone();
        self.check_known_contract(command_decl, &scope, arguments, &name, command.span);

        let declared = command_decl.parameters.as_deref().unwrap_or(&[]);
        let constraints = Self::parameter_constraints(declared);
        self.check_known_arguments(arguments, &constraints, &scope, &command.name.clone());
    }
}
