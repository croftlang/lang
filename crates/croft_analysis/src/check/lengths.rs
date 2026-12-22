//! Where a `Length` must be written: on struct, error and variant fields,
//! on `@port` results, inside `@port` parameters, and on a channel's
//! messages, wherever their types hold a `String`, `Bytes`, list, map or
//! set. The compiler works out every other size from the values a program
//! makes, but a value keeps room for the most each of its fields holds, and
//! it can't see what a port's adapter gives back or keeps. A port's
//! parameter itself borrows what it's given, as any parameter does, so only
//! what it holds needs a `Length`.

use croft_syntax::ast::{ChannelDecl, ConstraintUse, Field, FunctionDecl, TypeExpr, ValueDecl};
use croft_syntax::span::Span;

use std::collections::HashSet;

use super::Checker;
use crate::generics::Request;
use crate::program::{Context, Program};
use crate::types::Type;

/// The length shown in a suggested `Length` for each kind of type that
/// needs one, named in full or not (`std.collections.Map`): what a value
/// without one held before sizes were worked out.
fn suggested_most(path: &str) -> Option<i64> {
    let name = path.rsplit('.').next().unwrap_or(path);

    match name {
        "String" => Some(32),
        "Bytes" => Some(64),
        "List" | "Map" | "Set" => Some(16),
        _ => None,
    }
}

/// Whether `constraints` hold a `Length` on the value itself.
fn has_length(constraints: &[ConstraintUse]) -> bool {
    (constraints.iter()).any(|constraint| !constraint.each && constraint.name.text() == "Length")
}

/// The type as written with a `Length` added wherever one is missing, and
/// whether any was. `constraints` are those written beside the type, which
/// for a type argument are its own.
fn with_lengths(ty: &TypeExpr, constraints: &[ConstraintUse]) -> (String, bool) {
    sized(ty, constraints, false)
}

/// `with_lengths` for a type that borrows what it's given, as a port's
/// parameter does: only what it holds needs a `Length`, so a `String`
/// needs none but a `List<String>`'s items do.
fn borrowed_with_lengths(ty: &TypeExpr, constraints: &[ConstraintUse]) -> (String, bool) {
    sized(ty, constraints, true)
}

/// The type as `with_lengths` writes it. With `covered`, a `Length` outside
/// already counts for this type itself, so only what it holds may need one:
/// a `Length` on a `Result` counts for the value it holds when it works, as
/// a port reading a file has.
fn sized(ty: &TypeExpr, constraints: &[ConstraintUse], covered: bool) -> (String, bool) {
    let path = ty.path.text();
    let mut missing = false;
    let mut text = path.clone();

    if let Some(number) = ty.number {
        text.push_str(&format!("<{number}>"));
    }

    if !ty.arguments.is_empty() {
        let covers_value = path == "Result" && has_length(constraints);
        let mut parts = Vec::new();

        for (index, argument) in ty.arguments.iter().enumerate() {
            // A `Result`'s error side is an `error`, whose fields say their
            // own sizes.
            if path == "Result" && index == 1 {
                parts.push(argument.text());
                continue;
            }

            let (part, missed) = sized(argument, &argument.constraints, covers_value && index == 0);

            missing |= missed;
            parts.push(part);
        }

        text.push_str(&format!("<{}>", parts.join(", ")));
    }

    for constraint in constraints {
        text.push_str(&format!(" & {}", constraint.text()));
    }

    let needed = suggested_most(&path).filter(|_| !covered && !has_length(constraints));

    if let Some(most) = needed {
        text.push_str(&format!(" & Length(0, {most})"));
        missing = true;
    }

    (text, missing)
}

/// Adds to `held` the module and name of each instance of a generic
/// struct, enum or error `ty` is or holds.
fn instances_in(ty: &Type, held: &mut HashSet<(String, String)>) {
    match ty {
        Type::Named(named) if named.name.contains('<') => {
            held.insert((named.context.clone(), named.name.clone()));
        }
        Type::List(item) | Type::SizedList(item, _) | Type::Set(item) | Type::Option(item) => {
            instances_in(item, held)
        }
        Type::Map(key, value) | Type::Result(key, value) => {
            instances_in(key, held);
            instances_in(value, held);
        }
        Type::Errors(errors) => errors.iter().for_each(|error| instances_in(error, held)),
        _ => {}
    }
}

/// Whether `ty` names the type parameter `parameter` anywhere, as
/// `List<T>` names `T`.
fn mentions(ty: &TypeExpr, parameter: &str) -> bool {
    ty.path.text() == parameter
        || (ty.arguments.iter()).any(|argument| mentions(argument, parameter))
}

/// Where each type argument written inside a field's, a port's or a
/// channel's type is, at any depth. A missing `Length` in one is reported
/// as that field's, port's or channel's own.
fn written_type_arguments(program: &Program) -> Vec<Span> {
    let mut spans = Vec::new();
    let mut waiting: Vec<&TypeExpr> = Vec::new();

    for context in program.contexts.values() {
        let records = (context.values.iter().map(|v| &v.fields))
            .chain(context.errors.iter().map(|e| &e.fields))
            .chain((context.enums.iter()).flat_map(|e| e.variants.iter().map(|v| &v.fields)));

        waiting.extend(records.flatten().map(|field| &field.ty));

        for operation in context.ports.iter().flat_map(|port| port.operations.iter()) {
            waiting.extend(operation.return_type.iter());
            waiting.extend((operation.parameters.iter().flatten()).filter_map(|p| p.types.first()));
        }

        waiting.extend(context.channels.iter().map(|channel| &channel.item));
    }

    while let Some(ty) = waiting.pop() {
        for argument in &ty.arguments {
            spans.push(argument.path.span());
            waiting.push(argument);
        }
    }

    spans
}

impl<'a> Checker<'a> {
    /// Reports each field of struct `value` with no `Length` where one is
    /// needed. A generic struct's own fields are checked on its template,
    /// where they're written, and an instance's type arguments once the
    /// bodies are checked (`check_instance_lengths`).
    pub(super) fn check_value_lengths(&mut self, context: &Context, value: &ValueDecl) {
        if (self.instance_index(&context.name.name, &value.name.name)).is_some() {
            return;
        }

        if value.single {
            self.check_single_value_length(value);
            return;
        }

        let owner = format!("`{}`", value.name.name);
        self.check_field_lengths(&owner, &value.fields);
    }

    /// Reports each type argument of an instance of a generic struct that
    /// fills a field with a string, `Bytes`, list, map or set with no
    /// `Length`, as `Box<String>` does for `struct Box<T> { item: T }`.
    /// Only instances some value in a body has count, as checking can ask
    /// for one it doesn't keep. It's reported where the type argument is
    /// written, or at the record or call it was worked out from, and asks
    /// for the `Length` on the type argument, since the field's written
    /// type is only `T`. One written inside a field's, a port's or a
    /// channel's type is reported there already, as its own `Length`.
    pub(super) fn check_instance_lengths(&mut self) {
        let mut held = HashSet::new();

        for ty in self.facts.types.values() {
            instances_in(ty, &mut held);
        }

        let written = written_type_arguments(self.program);

        for request in &self.program.instances {
            if held.contains(&(request.context.clone(), request.name())) {
                self.check_instance(request, &written);
            }
        }
    }

    /// Reports each type argument of `request`'s instance that needs a
    /// `Length`, unless `written` holds where it's written.
    fn check_instance(&mut self, request: &Request, written: &[Span]) {
        let Some(context) = self.program.contexts.get(&request.context) else {
            return;
        };

        let template = (context.values.iter()).find(|value| value.name.name == request.template);

        let Some(template) = template else {
            return;
        };

        let parameters: Vec<&str> = (template.type_parameters.iter())
            .map(|parameter| parameter.name.as_str())
            .collect();

        // The first field each type argument fills, for those needing a
        // `Length`.
        let mut filled: Vec<Option<&str>> = vec![None; request.arguments.len()];

        for field in &template.fields {
            for (place, parameter) in parameters.iter().enumerate() {
                let Some(argument) = request.arguments.get(place) else {
                    continue;
                };

                let needs = with_lengths(argument, &argument.constraints).1;

                if needs && mentions(&field.ty, parameter) && filled[place].is_none() {
                    filled[place] = Some(&field.name.name);
                }
            }
        }

        if filled.iter().all(Option::is_none) {
            return;
        }

        let fixed: Vec<String> = (request.arguments.iter().zip(&filled))
            .map(|(argument, filled)| match filled {
                Some(_) => with_lengths(argument, &argument.constraints).0,
                None => argument.text(),
            })
            .collect();
        let form = format!("{}<{}>", request.template, fixed.join(", "));
        let instance = request.name();

        for (argument, field) in request.arguments.iter().zip(&filled) {
            let Some(field) = field else {
                continue;
            };

            let span = argument.path.span();

            if written.contains(&span) {
                continue;
            }

            let message = format!(
                "the type argument `{}` of `{instance}` needs a `Length`, since it fills field \
                 `{field}` and a value keeps room for the most each of its fields can hold: \
                 write `{form}`",
                argument.text()
            );

            self.error(message, span);
        }
    }

    /// Reports each field of `fields` whose type holds a string, `Bytes`,
    /// list, map or set with no `Length`. `owner` names what declares
    /// them, as `` `Player` `` or `` error `Overbooked` ``.
    pub(super) fn check_field_lengths(&mut self, owner: &str, fields: &[Field]) {
        for field in fields {
            let mut constraints = field.constraints.clone();
            constraints.extend(field.ty.constraints.iter().cloned());

            let (fixed, missing) = with_lengths(&field.ty, &constraints);

            if !missing {
                continue;
            }

            let place = format!("field `{}` of {owner}", field.name.name);
            let form = format!("{}: {fixed}", field.name.name);
            let reason = "a value keeps room for the most each of its fields can hold";

            self.length_needed(&place, reason, &form, field.name.span);
        }
    }

    /// Reports a single-value struct, `struct Name: String`, whose type
    /// holds a string, `Bytes`, list, map or set with no `Length`.
    pub(super) fn check_single_value_length(&mut self, value: &ValueDecl) {
        let Some(field) = value.fields.first() else {
            return;
        };

        let mut constraints = field.constraints.clone();
        constraints.extend(field.ty.constraints.iter().cloned());

        let (fixed, missing) = with_lengths(&field.ty, &constraints);

        if !missing {
            return;
        }

        let place = format!("struct `{}`", value.name.name);
        let form = format!("struct {}: {fixed}", value.name.name);
        let reason = "a value keeps room for the most it can hold";

        self.length_needed(&place, reason, &form, value.name.span);
    }

    /// Reports the result of `@port` function `operation`, and each of its
    /// parameters, whose type holds a string, `Bytes`, list, map or set with
    /// no `Length`. A parameter borrows what it's given, so a `Length` on
    /// the parameter itself is optional and only what it holds needs one.
    pub(super) fn check_port_lengths(&mut self, operation: &FunctionDecl) {
        let name = &operation.name.name;

        for parameter in operation.parameters.iter().flatten() {
            let Some(ty) = parameter.types.first() else {
                continue;
            };

            let (fixed, missing) = borrowed_with_lengths(ty, &parameter.constraints);

            if !missing {
                continue;
            }

            let message = format!(
                "parameter `{}` of port `{name}` needs a `Length` on each `String`, `Bytes`, \
                 list, map or set its type holds, since the compiler can't see what a port's \
                 adapter keeps: write `{}: {fixed}`",
                parameter.name.name, parameter.name.name
            );

            self.error(message, parameter.name.span);
        }

        let Some(ty) = &operation.return_type else {
            return;
        };

        let (fixed, missing) = with_lengths(ty, &operation.return_constraints);

        if !missing {
            return;
        }

        let parameters: Vec<String> = (operation.parameters.iter().flatten())
            .map(|parameter| {
                let ty = parameter
                    .types
                    .first()
                    .map(TypeExpr::text)
                    .unwrap_or_default();
                let constraints = parameter
                    .constraints
                    .iter()
                    .map(|c| format!(" & {}", c.text()));

                format!(
                    "{}: {ty}{}",
                    parameter.name.name,
                    constraints.collect::<String>()
                )
            })
            .collect();

        let place = format!("the result of port `{name}`");
        let form = format!("fn {name}({}): {fixed}", parameters.join(", "));
        let reason = "the compiler can't see where a port's results come from";

        self.length_needed(&place, reason, &form, operation.name.span);
    }

    /// Reports a channel whose message type, `T` in `Channel<T>`, holds a
    /// string, `Bytes`, list, map or set with no `Length`. The channel's own
    /// `Length` counts its messages, and the message's says how long each is.
    pub(super) fn check_channel_lengths(&mut self, channel: &ChannelDecl) {
        let name = &channel.name.name;
        let item = &channel.item;

        let (fixed, missing) = with_lengths(item, &item.constraints);

        if !missing {
            return;
        }

        let constraints: Vec<String> = channel.constraints.iter().map(|c| c.text()).collect();
        let form = match constraints.is_empty() {
            true => format!("channel {name}: Channel<{fixed}>"),
            false => format!(
                "channel {name}: Channel<{fixed}> & {}",
                constraints.join(" & ")
            ),
        };

        let message = format!(
            "channel `{name}` needs a `Length` on each `String`, `Bytes`, list, map or set its \
             messages hold, since the compiler can't see which task sends them: write `{form}`"
        );

        self.error(message, item.path.span());
    }

    /// Reports that `place` needs a `Length` for `reason`, showing `form`.
    fn length_needed(&mut self, place: &str, reason: &str, form: &str, span: Span) {
        let message = format!(
            "{place} needs a `Length` wherever its type holds a `String`, `Bytes`, list, map or \
             set, since {reason}: write `{form}`"
        );

        self.error(message, span);
    }
}

/// Tests for the type written with the `Length`s it needs.
#[cfg(test)]
mod tests {
    use super::with_lengths;
    use croft_syntax::ast::{ContextItem, TypeExpr};

    /// Parses `ty` as the type of a field and writes it with the `Length`s
    /// it needs.
    fn fixed(ty: &str) -> (String, bool) {
        let source = format!("module m\nstruct S {{ f: {ty} }}\n");
        let file = croft_syntax::parse(&source, croft_syntax::SourceId(0)).expect("parses");

        let Some(ContextItem::Value(value)) = file.contexts[0].items.first() else {
            panic!("no struct in {source}");
        };

        let field = &value.fields[0];

        let mut constraints = field.constraints.clone();
        constraints.extend(field.ty.constraints.iter().cloned());
        let ty: &TypeExpr = &field.ty;

        with_lengths(ty, &constraints)
    }

    /// A type that holds nothing with a length needs none.
    #[test]
    fn plain_types_need_nothing() {
        assert_eq!(fixed("Int"), ("Int".to_string(), false));
        assert_eq!(fixed("Option<Int>"), ("Option<Int>".to_string(), false));
    }

    /// A missing `Length` is added on the value and on its items.
    #[test]
    fn adds_each_missing_length() {
        assert_eq!(
            fixed("String"),
            ("String & Length(0, 32)".to_string(), true)
        );
        assert_eq!(
            fixed("List<String> & Length(0, 9)"),
            (
                "List<String & Length(0, 32)> & Length(0, 9)".to_string(),
                true
            )
        );
        assert_eq!(
            fixed("Map<String & Length(0, 8), Bytes>"),
            (
                "Map<String & Length(0, 8), Bytes & Length(0, 64)> & Length(0, 16)".to_string(),
                true
            )
        );
        assert_eq!(
            fixed("Option<List<Int>>"),
            ("Option<List<Int> & Length(0, 16)>".to_string(), true)
        );
    }

    /// A type with every `Length` it needs is written as it is.
    #[test]
    fn keeps_written_lengths() {
        assert_eq!(
            fixed("List<String & Length(0, 8)> & Length(0, 9)"),
            (
                "List<String & Length(0, 8)> & Length(0, 9)".to_string(),
                false
            )
        );
    }
}
