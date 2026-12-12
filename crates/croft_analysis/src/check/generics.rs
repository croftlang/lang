//! Generic templates in checking: types and calls that name an instance,
//! and asking for instances that don't exist yet.

use croft_syntax::ast::{FunctionDecl, Identifier, TypeExpr, ValueDecl};

use super::{Checker, Resolved, Scope};
use crate::generics::{instance_name, is_type_parameter_name, Request};
use crate::program::Context;
use crate::symbols::SymbolKind;
use crate::types::Type;

impl<'a> Checker<'a> {
    /// The generic value a name refers to, if it is one.
    pub(super) fn generic_value(&self, found: &Resolved) -> Option<&'a ValueDecl> {
        if found.kind != SymbolKind::Value {
            return None;
        }

        let context = &self.program.contexts[&found.context];
        let value = context.values.iter().find(|v| v.name.name == found.name)?;

        (!value.type_parameters.is_empty()).then_some(value)
    }

    /// The generic function a name refers to, if it is one.
    pub(super) fn generic_function(&self, found: &Resolved) -> Option<&'a FunctionDecl> {
        let context = &self.program.contexts[&found.context];

        let function = context
            .functions
            .iter()
            .find(|f| f.name.name == found.name)?;

        (!function.type_parameters.is_empty()).then_some(function)
    }

    /// The instance of `template` for these type arguments, written out from
    /// the template's context, or its name once it has been asked for, to be
    /// made in the next round. Every instance is made in the template's
    /// context, whoever uses it, so its body, fields and constraints mean
    /// what they mean there, and `Pair<Int, Int>` is one type everywhere.
    /// `scope` is where it's asked for, inside another instance or not.
    pub(super) fn instance(
        &self,
        scope: &Scope,
        template: &Resolved,
        arguments: Vec<TypeExpr>,
    ) -> Result<Resolved, String> {
        let context = &template.context;
        let name = instance_name(&template.name, &arguments);

        if let Some(found) = self.lookup(context, &name) {
            return Ok(found);
        }

        let mut request = Request {
            context: context.clone(),
            template: template.name.clone(),
            arguments,
            asked_by: scope.instance,
            growth: 0,
        };

        request.growth = self.growth(&request);

        let mut requests = self.requests.borrow_mut();

        if !requests.contains(&request) {
            requests.push(request);
        }

        Err(name)
    }

    /// How many times the instances that led to `request` asked for a bigger
    /// instance of a template they were made from, this request included.
    /// Only an instance asking for a bigger one of its own kind, directly or
    /// through others, can go on without end: a type nested by hand is asked
    /// for by the code that writes it, and a chain of different templates
    /// runs out of templates.
    fn growth(&self, request: &Request) -> usize {
        let instances = &self.program.instances;

        let Some(asker) = request.asked_by.and_then(|index| instances.get(index)) else {
            return 0;
        };

        let mut ancestor = Some(asker);

        while let Some(found) = ancestor {
            if found.context == request.context && found.template == request.template {
                let bigger = request.name().len() > found.name().len();

                return asker.growth + usize::from(bigger);
            }

            ancestor = found.asked_by.and_then(|index| instances.get(index));
        }

        asker.growth
    }

    /// Where the instance `name` in `context` is in the program's instances,
    /// or none when it isn't an instance.
    pub(super) fn instance_index(&self, context: &str, name: &str) -> Option<usize> {
        if !name.contains('<') {
            return None;
        }

        (self.program.instances.iter())
            .position(|request| request.context == context && request.name() == name)
    }

    /// The type arguments the instance at `index` was made for, or none
    /// outside an instance.
    pub(super) fn instance_type_arguments(&self, index: Option<usize>) -> &'a [TypeExpr] {
        (index.and_then(|index| self.program.instances.get(index)))
            .map_or(&[], |request| request.arguments.as_slice())
    }

    /// Where a declaration of `context` named `name` looks up its own names:
    /// the context, with the type arguments it was made for if it's an instance.
    pub(super) fn instance_scope(&self, context: &'a Context, name: &str) -> Scope<'a> {
        let instance = self.instance_index(&context.name.name, name);

        // An operation's declaration sees its service's named signatures.
        let service = crate::symbols::split_name(name).and_then(|(service, _)| {
            (context.services.iter())
                .find(|part| part.name.name == service)
                .map(|part| part.name.name.as_str())
        });

        Scope {
            context,
            aggregate: None,
            service,
            arguments: self.instance_type_arguments(instance),
            instance,
        }
    }

    /// A template's type parameters are single capital letters, each once.
    pub(super) fn check_type_parameters(&mut self, parameters: &[Identifier]) {
        for (index, parameter) in parameters.iter().enumerate() {
            if !is_type_parameter_name(&parameter.name) {
                let message = format!(
                    "a type parameter is a single capital letter, such as `T`, not `{}`",
                    parameter.name
                );

                self.error(message, parameter.span);
            }

            if parameters[..index].iter().any(|p| p.name == parameter.name) {
                let message = format!("type parameter `{}` is named twice", parameter.name);
                self.error(message, parameter.span);
            }
        }
    }

    /// Whether `ty` is an instance made from `template`.
    pub(super) fn is_instance_of(&self, ty: &Type, template: &Resolved) -> bool {
        matches!(ty, Type::Named(named) if named.name.starts_with(&format!("{}<", template.name)))
    }
}
