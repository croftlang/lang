//! Raising events and calling native code.

use croft_syntax::ast::{Argument, FieldValue, Identifier, Path};
use croft_syntax::Span;

use super::{BodyChecker, BodyKind};
use crate::symbols::SymbolKind;
use crate::types::Type;

impl<'c, 'a> BodyChecker<'c, 'a> {
    /// `emit EnemyDamaged { ... }`, in a command or factory, for one of its
    /// aggregate's events.
    pub(super) fn emit(&mut self, event: &Path, fields: &[FieldValue], span: Span) -> Type {
        let (BodyKind::Command(aggregate) | BodyKind::Factory(aggregate)) = self.kind else {
            self.error("only a command or factory can raise an event", span);
            return Type::Unit;
        };

        let name = format!("{}.{}", aggregate.name.name, event.text());

        let Some(found) = self
            .checker
            .lookup(&self.scope.context.name.name, &name)
            .filter(|f| f.kind == SymbolKind::Event)
        else {
            self.error(
                format!("`{}` has no event `{}`", aggregate.name.name, event.text()),
                event.span(),
            );

            return Type::Unit;
        };

        let last = event.last();

        self.checker
            .references
            .get_mut()
            .push(crate::facts::Reference {
                span: last.span,
                name: last.name.clone(),
                target: found.clone(),
            });

        let declared = self.checker.fields_of(&found).unwrap_or(&[]);

        for field in declared.iter().filter(|field| field.value.is_none()) {
            if !fields
                .iter()
                .any(|given| given.name.name == field.name.name)
            {
                self.error(
                    format!("`{}` needs a value for `{}`", event.text(), field.name.name),
                    span,
                );
            }
        }

        self.field_values(&Type::Named(found), fields);

        Type::Unit
    }

    /// `native zx_cls()`: C code, only from an adapter. Its type is the one
    /// expected where it is used, such as the port operation's return type.
    pub(super) fn native(
        &mut self,
        function: &Identifier,
        arguments: &[Argument],
        span: Span,
        expected: Option<&Type>,
    ) -> Type {
        if !matches!(self.kind, BodyKind::Adapter(_)) {
            self.error(
                format!(
                    "only an adapter can call native code such as `{}`",
                    function.name
                ),
                span,
            );
        }

        for argument in arguments {
            self.expr(&argument.value, None);
        }

        self.native_once(function);

        expected.cloned().unwrap_or(Type::Unknown)
    }

    /// Notes that this context's package calls the native function, and
    /// reports it when another package, or the program, already calls one
    /// of that name: each defines it in its own C, so the C would hold two.
    fn native_once(&mut self, function: &Identifier) {
        let package = self.scope.context.package().map(str::to_string);

        let Some(first) = self.checker.natives.get(&function.name) else {
            self.checker.natives.insert(function.name.clone(), package);
            return;
        };

        if *first == package {
            return;
        }

        let other = match first {
            Some(prefix) => format!("the package imported as `{prefix}`"),
            None => "the program".to_string(),
        };

        let message = format!(
            "`{}` is already a native function of {other}, and the C can't have two functions with one name: give one of them another name",
            function.name
        );

        self.error(message, function.span);
    }
}
