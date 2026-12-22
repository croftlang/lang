//! Calls: functions, services, constraints, single-value types, enum
//! variants and built-in functions. Method calls are in `method`.

use croft_syntax::ast::{Argument, Expr, ExprId, ExprKind, Identifier};
use croft_syntax::Span;

use super::BodyChecker;
use crate::check::data::expr_path;
use crate::check::export::imported_standard;
use crate::facts::{BuiltinName, Meaning, MemberKind};
use crate::symbols::SymbolKind;
use crate::types::{Resolved, Type};

impl<'c, 'a> BodyChecker<'c, 'a> {
    /// The type of a call: a method, a declaration, a variant or a built-in function.
    pub(super) fn call(
        &mut self,
        id: ExprId,
        callee: &Expr,
        arguments: &[Argument],
        span: Span,
        expected: Option<&Type>,
    ) -> Type {
        if let ExprKind::Name(name) = &callee.kind {
            let held = match self.local(name) {
                Some(local) => Some(local.ty.clone()),
                None => self.captured(Some(callee.id), name, callee.span),
            };

            if held == Some(Type::Unknown) {
                self.unknown_arguments(arguments);
                return Type::Unknown;
            }

            match held {
                Some(Type::Signature(signature)) => {
                    return self.call_value(id, callee, &signature, arguments, span, false);
                }
                Some(Type::Next(_)) => return self.call_next(id, name, arguments, span),
                _ => {}
            }
        }

        if let ExprKind::Field(receiver, method) = &callee.kind {
            if let Some(port) = self.port_called_by_name(receiver, method) {
                self.checker.facts.types.insert(receiver.id, port.clone());
                self.note(Some(id), Meaning::Method);

                return self.method((receiver, &port), method, arguments, expected);
            }

            if self.as_type_path(callee).is_none() {
                let receiver_type = self.expr(receiver, None);

                if let Some(signature) = self.signature_field(&receiver_type, &method.name) {
                    let ty = Type::Signature(signature.clone());
                    self.checker.facts.types.insert(callee.id, ty);
                    self.note(Some(callee.id), Meaning::Property);

                    return self.call_value(id, callee, &signature, arguments, span, true);
                }

                if let (Type::List(item) | Type::SizedList(item, _), "run") =
                    (&receiver_type, method.name.as_str())
                {
                    if let Type::Signature(signature) = &**item {
                        let signature = signature.clone();
                        return self.run_chain(id, &signature, arguments, method.span);
                    }
                }

                self.note(Some(id), Meaning::Method);
                return self.method((receiver, &receiver_type), method, arguments, expected);
            }
        }

        let Some(path) = expr_path(callee) else {
            self.error("only a named function can be called", callee.span);
            return Type::Unknown;
        };

        let name = path.text();

        let Some(found) = self.checker.resolve(&self.scope, &path) else {
            if let Some(ty) = self.builtin_call(&name, arguments, span, expected) {
                self.note(Some(id), Meaning::Builtin(name.clone()));
                self.check_known_number_call(id, &name, arguments, span);

                self.checker.facts.builtins.push(BuiltinName {
                    span: path.last().span,
                    name: name.clone(),
                    from: imported_standard(self.scope.context, &name),
                });

                return ty;
            }

            if let Some((ty, variant)) = self.find_variant(&path, expected) {
                let parameters: Vec<(String, Type)> = (variant.fields.iter())
                    .map(|field| {
                        (
                            field.name.name.clone(),
                            self.checker.lower_type(&variant.scope, &field.ty),
                        )
                    })
                    .collect();

                self.check_arguments(arguments, &parameters, &name, span, false);

                let owner = variant.error.clone().unwrap_or_else(|| Resolved {
                    name: format!("{}.{}", variant.declared_in.name, variant.name),
                    ..variant.declared_in.clone()
                });

                let declared: Vec<&Identifier> = variant.fields.iter().map(|f| &f.name).collect();
                let kind = MemberKind::Field;
                self.note_argument_names(arguments, &declared, &parameters, owner, kind);

                let constraints = Self::field_constraints(variant.fields);
                let variant_name = path.last().name.clone();
                self.check_known_arguments(arguments, &constraints, &variant.scope, &variant_name);

                if let Type::Named(owner) = &ty {
                    self.note(
                        Some(id),
                        Meaning::Variant(
                            owner.clone(),
                            variant.name.clone(),
                            variant.error.clone(),
                        ),
                    );
                }

                return ty;
            }

            // A standard module's function, such as `read`, needs importing.
            let standard = (path.segments.len() == 1)
                .then(|| crate::standard::standard_context_exporting(&name))
                .flatten();

            // Imported under another name, it's called by that name.
            let renamed = (self.scope.context.imports.iter())
                .flat_map(|import| &import.names)
                .find(|imported| imported.alias.is_some() && imported.path.text() == name)
                .map(|imported| imported.local_name());

            // A standard method imported under another name is still a method.
            let method = (self.scope.context.imports.iter())
                .filter(|import| crate::standard::standard_names(&import.from.text()).is_some())
                .flat_map(|import| &import.names)
                .find(|imported| imported.local_name() == name && imported.alias.is_some())
                .map(|imported| imported.path.text());

            if let Some(method) = method {
                let message = format!(
                    "`{name}` is `{method}`, which is a method: call it on the value it works on, \
                     as in `text.{name}(...)`"
                );
                self.error(message, callee.span);
                return Type::Unknown;
            }

            match (renamed, standard) {
                (Some(local), _) => {
                    let message =
                        format!("`{name}` is imported as `{local}`, so call it `{local}`");
                    self.error(message, callee.span);
                }
                (None, Some(module)) => {
                    let message = format!("`{name}` needs `import {{ {name} }} from {module}`");
                    self.error(message, callee.span);
                }
                (None, None) => self.report_unknown_path(&path),
            }

            return Type::Unknown;
        };

        if self.checker.generic_function(&found).is_some() {
            return self.call_generic(id, &found, arguments, span, expected);
        }

        self.note(Some(id), Meaning::Declared(found.clone()));

        match found.kind {
            SymbolKind::Function | SymbolKind::Constraint => {
                let ty = self.call_declared(&found, arguments, span);
                self.check_next_passed(&found, span);
                ty
            }
            SymbolKind::Value => match self.checker.single_value_inner(&Type::Named(found.clone()))
            {
                Some(inner) => {
                    let parameters = [("value".to_string(), inner)];
                    self.check_arguments(arguments, &parameters, &name, span, false);

                    let owner = self.checker.scope_of(&found);
                    let fields = (owner.context.values.iter())
                        .find(|value| value.name.name == found.name)
                        .map_or(&[][..], |value| value.fields.as_slice());

                    let constraints = Self::field_constraints(fields);
                    self.check_known_arguments(arguments, &constraints, &owner, &found.name);

                    Type::Named(found)
                }
                None => {
                    let message = format!("`{name}` is made with its fields: `{name} {{ ... }}`");
                    self.error(message, span);
                    Type::Unknown
                }
            },
            SymbolKind::Port if matches!(self.kind, super::BodyKind::Constraint) => {
                let message = format!(
                    "`{name}` is a port, and a constraint function can't call one: the \
                     compiler runs a constraint to check the values it already knows, so its \
                     body must be pure"
                );

                self.error(message, span);
                Type::Unknown
            }
            kind => {
                self.error(
                    format!("`{name}` is {}, so it can't be called", kind.describe()),
                    span,
                );

                Type::Unknown
            }
        }
    }

    /// A call to a function, service operation or constraint declared in Croft.
    pub(super) fn call_declared(
        &mut self,
        found: &Resolved,
        arguments: &[Argument],
        span: Span,
    ) -> Type {
        if self.checker.is_faulty(&found.context, &found.name) {
            return self.call_faulty(arguments);
        }

        let scope = self.checker.scope_of(found);

        let (parameters, result) = if found.kind == SymbolKind::Constraint {
            let constraint = scope
                .context
                .constraints
                .iter()
                .find(|c| c.name.name == found.name);

            (constraint.map(|c| c.parameters.as_slice()), Type::Bool)
        } else {
            let function = scope
                .context
                .functions
                .iter()
                .find(|f| f.name.name == found.name);

            let result = function.and_then(|f| f.return_type.as_ref());
            let result = result.map_or(Type::Unit, |ty| self.checker.lower_type(&scope, ty));

            (function.and_then(|f| f.parameters.as_deref()), result)
        };

        let declared = parameters.unwrap_or(&[]);

        let parameters: Vec<(String, Type)> = (declared.iter())
            .map(|p| (p.name.name.clone(), self.checker.parameter_type(&scope, p)))
            .collect();

        self.check_arguments(arguments, &parameters, &found.name, span, false);

        let names: Vec<&Identifier> = declared.iter().map(|p| &p.name).collect();
        let kind = MemberKind::Parameter;
        self.note_argument_names(arguments, &names, &parameters, found.clone(), kind);

        let constraints = Self::parameter_constraints(declared);
        self.check_known_arguments(arguments, &constraints, &scope, &found.name);

        if found.kind == SymbolKind::Function {
            self.check_known_result(found, arguments, span);
            self.check_known_call_faults(found, arguments, span);
        }

        result
    }

    /// A call to a declaration with a mistake of its own, already reported:
    /// its arguments are checked on their own, and what it gives back is
    /// unknown, so nothing that uses it is reported for the same mistake.
    pub(super) fn call_faulty(&mut self, arguments: &[Argument]) -> Type {
        self.unknown_arguments(arguments);
        Type::Unknown
    }

    /// The arguments of a call to something unknown, each checked on its
    /// own. A lambda among them is left alone: what it's given is unknown,
    /// so it can't be checked, and it isn't a lambda in the wrong place.
    pub(super) fn unknown_arguments(&mut self, arguments: &[Argument]) {
        for argument in arguments {
            if !matches!(argument.value.kind, croft_syntax::ast::ExprKind::Lambda(..)) {
                self.expr(&argument.value, None);
            }
        }
    }
}
