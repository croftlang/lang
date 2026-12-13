//! Aggregates: their root fields, entities, invariants, errors, events,
//! commands and factories.

use croft_syntax::ast::{AggregateDecl, Field, Identifier, IdentityDecl};

use super::{Checker, Scope};
use crate::program::Context;

impl<'a> Checker<'a> {
    /// Checks an aggregate's fields, identity, entities, invariants, errors,
    /// events, commands and factories.
    pub(super) fn check_aggregate(&mut self, context: &'a Context, aggregate: &'a AggregateDecl) {
        let scope = Scope {
            context,
            aggregate: Some(&aggregate.name.name),
            service: None,
            arguments: &[],
            instance: None,
        };

        self.check_fields(&scope, &aggregate.fields);
        self.check_aggregate_identity(&scope, aggregate);

        let owner = format!("aggregate `{}`", aggregate.name.name);
        self.check_no_signature_fields(&scope, &owner, &aggregate.fields);

        for entity in &aggregate.entities {
            self.check_entity(&scope, entity);

            let owner = format!("entity `{}`", entity.name.name);
            self.check_no_signature_fields(&scope, &owner, &entity.fields);

            let identity = context.identity_for(&aggregate.name.name, Some(&entity.name.name));
            self.check_identity_field("entity", &entity.name, &entity.fields, identity);
        }

        let owner = self.declared_type(&scope, &aggregate.name.name);

        for invariant in &aggregate.invariants {
            self.check_invariant(&scope, invariant, &owner);
        }

        for record in aggregate.errors.iter().chain(&aggregate.events) {
            self.check_fields(&scope, &record.fields);
        }

        let errors = (aggregate.errors.iter()).map(|e| ("error", e));
        let events = (aggregate.events.iter()).map(|e| ("event", e));

        for (kind, record) in errors.chain(events) {
            let owner = format!("{kind} `{}`", record.name.name);
            self.check_no_signature_fields(&scope, &owner, &record.fields);
        }

        for error in &aggregate.errors {
            let name = format!("{}.{}", aggregate.name.name, error.name.name);
            self.check_held_errors(&scope, &name, &error.fields);
        }

        for function in aggregate.commands.iter().chain(&aggregate.factories) {
            self.check_function(&scope, function);
        }
    }

    /// An aggregate root has exactly one field of the identity declared for it.
    fn check_aggregate_identity(&mut self, scope: &Scope, aggregate: &AggregateDecl) {
        let identity = scope.context.identity_for(&aggregate.name.name, None);
        self.check_identity_field("aggregate", &aggregate.name, &aggregate.fields, identity);
    }

    /// An aggregate or entity holds its identity in exactly one field.
    pub(super) fn check_identity_field(
        &mut self,
        kind: &str,
        name: &Identifier,
        fields: &[Field],
        identity: Option<&IdentityDecl>,
    ) {
        let owner = &name.name;

        let Some(identity) = identity else {
            let message = format!(
                "{kind} `{owner}` has no identity; declare one in the context: \
                 `identity {owner}Id for {owner}: Int`"
            );

            self.error(message, name.span);
            return;
        };

        let id = &identity.name.name;
        let holding: Vec<_> = fields.iter().filter(|field| field.is_identity).collect();

        match holding[..] {
            [_] => {}
            [] => {
                let message = format!("{kind} `{owner}` needs a field of its identity: `id: {id}`");
                self.error(message, name.span);
            }
            [_, ref extra @ ..] => {
                for field in extra {
                    let message = format!(
                        "{kind} `{owner}` already has a field of its identity `{id}`; \
                         it holds only one"
                    );

                    self.error(message, field.name.span);
                }
            }
        }
    }
}
