//! Built-in names imported under another name, as in
//! `import { pad_left as padded } from std.text`. Before checking, each
//! module's uses of the alias are written back as the built-in name, so
//! everything after reads `pad_left` where the code says `padded`: a call
//! `padded(...)`, a method `text.padded(...)` and a type such as `Dict<...>`
//! for `import { Map as Dict } from std.collections`. A function or type
//! imported only under its alias is called by the alias, as any import is.

use std::collections::HashMap;

use croft_syntax::ast::{
    each_constraint_use, ContextDecl, ContextItem, Expr, ExprKind, Field, File, FunctionDecl,
    InterpolatedPart, Parameter, Statement, TypeExpr,
};
use croft_syntax::Diagnostic;

use crate::standard::{standard_names, STANDARD_FUNCTIONS};

/// Writes each alias of a built-in name in `files` back as the name, and
/// gives back an error for each built-in function or type called by its
/// own name where it's imported only under an alias.
pub(super) fn use_standard_names(files: &mut [File]) -> Vec<Diagnostic> {
    let mut errors = Vec::new();

    for file in files.iter_mut() {
        let mut aliases_by_context: HashMap<String, Aliases> = HashMap::new();

        for context in &mut file.contexts {
            let aliases = Aliases::of(context);

            if aliases.renamed.is_empty() {
                continue;
            }

            for item in &mut context.items {
                in_item(item, &aliases, &mut errors);
            }

            aliases_by_context.insert(context.name.name.clone(), aliases);
        }

        // The values given to constraints, wherever they're written.
        each_constraint_use(file, &mut |context, constraint| {
            let Some(aliases) = aliases_by_context.get(context) else {
                return;
            };

            for argument in &mut constraint.arguments {
                in_expr(argument, aliases, &mut errors);
            }

            if let Some(error) = &mut constraint.error {
                in_expr(error, aliases, &mut errors);
            }
        });
    }

    errors
}

/// The built-in names one module imports under an alias.
struct Aliases {
    /// Each alias and the built-in name it stands for.
    renamed: HashMap<String, String>,
    /// Each built-in name imported only under an alias, and that alias.
    only_as: HashMap<String, String>,
}

impl Aliases {
    /// The aliases `context` gives built-in names of standard modules.
    fn of(context: &ContextDecl) -> Aliases {
        let mut renamed = HashMap::new();
        let mut plain = Vec::new();

        for item in &context.items {
            let ContextItem::Import(import) = item else {
                continue;
            };

            let Some(provided) = standard_names(&import.from.text()) else {
                continue;
            };

            for name in &import.names {
                let text = name.path.text();

                if !provided.contains(&text.as_str()) {
                    continue;
                }

                match &name.alias {
                    Some(alias) => {
                        renamed.insert(alias.name.clone(), text);
                    }
                    None => plain.push(text),
                }
            }
        }

        let only_as = (renamed.iter())
            .filter(|(_, name)| !plain.contains(name))
            .map(|(alias, name)| (name.clone(), alias.clone()))
            .collect();

        Aliases { renamed, only_as }
    }

    /// Writes a function's or type's `name` back as the built-in name when
    /// it's an alias. A built-in name imported only under an alias, used as
    /// itself, is reported.
    fn restore(&self, name: &mut String, span: croft_syntax::Span, errors: &mut Vec<Diagnostic>) {
        if let Some(alias) = self.only_as.get(name.as_str()) {
            let message = format!("`{name}` is imported as `{alias}`, so call it `{alias}`");
            errors.push(Diagnostic::new(message, span));
            return;
        }

        if let Some(built_in) = self.renamed.get(name.as_str()) {
            *name = built_in.clone();
        }
    }

    /// Whether `name`, called on its own, is a built-in function or its
    /// alias. A method's alias called that way is left as written, for the
    /// checker to say how to call it.
    fn calls_function(&self, name: &str) -> bool {
        let built_in = self.renamed.get(name).map_or(name, String::as_str);
        STANDARD_FUNCTIONS.contains(&built_in)
    }

    /// Writes a method's name back as the built-in name when it's an alias.
    /// Its own name isn't reported: lists, maps and sets have methods
    /// called `contains` or `slice` that need no import.
    fn restore_method(&self, name: &mut String) {
        if let Some(built_in) = self.renamed.get(name.as_str()) {
            *name = built_in.clone();
        }
    }
}

/// The types and bodies of one declaration.
fn in_item(item: &mut ContextItem, aliases: &Aliases, errors: &mut Vec<Diagnostic>) {
    match item {
        ContextItem::Export(_) | ContextItem::Import(_) => {}
        ContextItem::Value(value) => in_fields(&mut value.fields, aliases, errors),
        ContextItem::Error(error) => in_fields(&mut error.fields, aliases, errors),
        ContextItem::Enum(enum_decl) => {
            for variant in &mut enum_decl.variants {
                in_fields(&mut variant.fields, aliases, errors);
            }
        }
        ContextItem::Const(constant) => {
            in_type(&mut constant.ty, aliases, errors);
            in_expr(&mut constant.value, aliases, errors);
        }
        ContextItem::Constraint(constraint) => {
            in_parameters(&mut constraint.parameters, aliases, errors);
            in_expr(&mut constraint.body, aliases, errors);
        }
        ContextItem::Signature(function) | ContextItem::Function(function) => {
            in_function(function, aliases, errors);
        }
        ContextItem::Channel(channel) => in_type(&mut channel.item, aliases, errors),
    }
}

/// Each field's type and starting value.
fn in_fields(fields: &mut [Field], aliases: &Aliases, errors: &mut Vec<Diagnostic>) {
    for field in fields {
        in_type(&mut field.ty, aliases, errors);

        if let Some(value) = &mut field.value {
            in_expr(value, aliases, errors);
        }
    }
}

/// Each parameter's types.
fn in_parameters(parameters: &mut [Parameter], aliases: &Aliases, errors: &mut Vec<Diagnostic>) {
    for parameter in parameters {
        for ty in &mut parameter.types {
            in_type(ty, aliases, errors);
        }
    }
}

/// A function's parameters, result and body.
fn in_function(function: &mut FunctionDecl, aliases: &Aliases, errors: &mut Vec<Diagnostic>) {
    if let Some(parameters) = &mut function.parameters {
        in_parameters(parameters, aliases, errors);
    }

    if let Some(ty) = &mut function.return_type {
        in_type(ty, aliases, errors);
    }

    if let Some(body) = &mut function.body {
        in_expr(body, aliases, errors);
    }
}

/// A type written with one name, and its type arguments.
fn in_type(ty: &mut TypeExpr, aliases: &Aliases, errors: &mut Vec<Diagnostic>) {
    if let [only] = ty.path.segments.as_mut_slice() {
        aliases.restore(&mut only.name, only.span, errors);
    }

    for argument in &mut ty.arguments {
        in_type(argument, aliases, errors);
    }
}

/// Every call and type in an expression, however deep.
fn in_expr(value: &mut Expr, aliases: &Aliases, errors: &mut Vec<Diagnostic>) {
    match &mut value.kind {
        ExprKind::Int(_)
        | ExprKind::Float(_)
        | ExprKind::String(_)
        | ExprKind::Bool(_)
        | ExprKind::Name(_)
        | ExprKind::Break => {}
        ExprKind::Map(entries) => {
            for (key, entry) in entries {
                in_expr(key, aliases, errors);
                in_expr(entry, aliases, errors);
            }
        }
        ExprKind::Field(inner, _)
        | ExprKind::Unary(_, inner)
        | ExprKind::Try(inner)
        | ExprKind::Spawn(inner)
        | ExprKind::Lambda(_, inner) => in_expr(inner, aliases, errors),
        ExprKind::Call(callee, arguments) => {
            match &mut callee.kind {
                ExprKind::Name(name) if aliases.calls_function(name) => {
                    aliases.restore(name, callee.span, errors);
                }
                ExprKind::Field(receiver, method) => {
                    aliases.restore_method(&mut method.name);
                    in_expr(receiver, aliases, errors);
                }
                _ => in_expr(callee, aliases, errors),
            }

            for argument in arguments {
                in_expr(&mut argument.value, aliases, errors);
            }
        }
        ExprKind::Native(_, arguments) => {
            for argument in arguments {
                in_expr(&mut argument.value, aliases, errors);
            }
        }
        ExprKind::Record(_, fields) => {
            for value in fields.iter_mut().filter_map(|field| field.value.as_mut()) {
                in_expr(value, aliases, errors);
            }
        }
        ExprKind::With(base, fields) => {
            in_expr(base, aliases, errors);

            for value in fields.iter_mut().filter_map(|field| field.value.as_mut()) {
                in_expr(value, aliases, errors);
            }
        }
        ExprKind::List(items) => {
            for item in items {
                in_expr(item, aliases, errors);
            }
        }
        ExprKind::Interpolated(parts) => {
            for value in parts.iter_mut().filter_map(InterpolatedPart::value_mut) {
                in_expr(value, aliases, errors);
            }
        }
        ExprKind::Binary(_, left, right)
        | ExprKind::OrElse(left, right)
        | ExprKind::If(left, right) => {
            in_expr(left, aliases, errors);
            in_expr(right, aliases, errors);
        }
        ExprKind::Match(subject, arms) => {
            in_expr(subject, aliases, errors);

            for arm in arms {
                in_expr(&mut arm.value, aliases, errors);
            }
        }
        ExprKind::Loop(_, body) => in_expr(body, aliases, errors),
        ExprKind::Block(statements) => {
            for statement in statements {
                match statement {
                    Statement::Let { ty, value, .. } => {
                        if let Some(ty) = ty {
                            in_type(ty, aliases, errors);
                        }

                        in_expr(value, aliases, errors);
                    }
                    Statement::Set(_, value) | Statement::Expr(value) => {
                        in_expr(value, aliases, errors);
                    }
                }
            }
        }
    }
}
