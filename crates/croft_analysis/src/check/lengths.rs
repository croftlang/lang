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

use super::Checker;
use crate::program::Context;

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

impl<'a> Checker<'a> {
    /// Reports each field of struct `value` with no `Length` where one is
    /// needed. A generic struct's instances are left to its template, whose
    /// fields are written where the user can fix them.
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

    /// Reports a channel carrying a string, `Bytes`, list, map or set with
    /// no `Length` inside it. Its own `Length` counts the values it holds,
    /// so one holding text itself goes in a struct whose field says how
    /// long it is.
    pub(super) fn check_channel_lengths(&mut self, channel: &ChannelDecl) {
        let name = &channel.name.name;
        let item = &channel.item;

        if suggested_most(&item.path.text()).is_some() {
            let (fixed, _) = with_lengths(item, &[]);

            let message = format!(
                "channel `{name}` carries a `{}`, but its `Length` counts the values it holds, so \
                 there's nowhere to say how long each is: carry a struct whose field says it, such \
                 as `struct Message {{ value: {fixed} }}` and `channel {name}: Message & Length(0, 8)`",
                item.text()
            );

            self.error(message, item.path.span());
            return;
        }

        let (fixed, missing) = with_lengths(item, &[]);

        if !missing {
            return;
        }

        let constraints: Vec<String> = channel.constraints.iter().map(|c| c.text()).collect();
        let form = match constraints.is_empty() {
            true => format!("channel {name}: {fixed}"),
            false => format!("channel {name}: {fixed} & {}", constraints.join(" & ")),
        };

        let place = format!("channel `{name}`");
        let reason = "the compiler can't see which task sends what it carries";

        self.length_needed(&place, reason, &form, channel.name.span);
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
