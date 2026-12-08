//! Types that hold themselves, directly or through other types. A value
//! is kept whole inside whatever holds it, in a list, an option or a field
//! alike, so a type that holds itself would need room for itself inside
//! itself and has no size. Every type needs a known size, so the way round
//! is to hold an id of the other one instead, or, for a value with no
//! identity, its index into a list.
//!
//! The fields of errors aren't followed: what an error can hold is checked
//! on its own (`held_errors`), and one that holds itself is reported there.

use std::collections::{HashMap, HashSet};

use croft_syntax::ast::{Field, TypeExpr};
use croft_syntax::Span;

use super::{Checker, Scope};
use crate::symbols::SymbolKind;
use crate::types::{Resolved, Type};

/// The kinds of type kept whole inside whatever holds them.
const HELD_KINDS: [SymbolKind; 5] = [
    SymbolKind::Value,
    SymbolKind::Entity,
    SymbolKind::Aggregate,
    SymbolKind::Enum,
    SymbolKind::Event,
];

impl<'a> Checker<'a> {
    /// Reports each circle of types once, at the first one written, naming
    /// every step. One that only holds a circle isn't in it, so it isn't
    /// reported. A generic instance is reported at its template, once
    /// however many instances hold themselves.
    pub(super) fn check_type_cycles(&mut self) {
        let mut declared = self.held_types();

        // A generic instance comes last, so a circle through one is
        // reported at the user's own type that asked for it.
        declared.sort_by_key(|(named, span)| {
            let instance = named.name.contains('<');

            (instance, span.source.0, span.line, span.column)
        });

        let holds: HashMap<Resolved, Vec<Resolved>> = (declared.iter())
            .map(|(named, _)| (named.clone(), self.types_held(named)))
            .collect();

        let mut reported = HashSet::new();
        let mut places = HashSet::new();

        for (named, span) in declared {
            if reported.contains(&named) {
                continue;
            }

            let Some(circle) = circle_from(&named, &holds) else {
                continue;
            };

            reported.extend(circle.iter().cloned());

            if places.insert((span.source.0, span.line, span.column)) {
                let message = self.circle_message(&circle);
                self.error(message, span);
            }
        }
    }

    /// Every value, entity, aggregate, enum and event in the program, with
    /// where its name is written. Generic templates are left out: their
    /// instances stand for them.
    fn held_types(&self) -> Vec<(Resolved, Span)> {
        let mut found = Vec::new();

        for context in self.program.contexts.values() {
            let named = |name: String, kind: SymbolKind| Resolved {
                context: context.name.name.clone(),
                name,
                kind,
            };

            for value in &context.values {
                if !value.type_parameters.is_empty() {
                    continue;
                }

                let name = value.name.name.clone();
                found.push((named(name, SymbolKind::Value), value.name.span));
            }

            for enum_decl in &context.enums {
                let name = enum_decl.name.name.clone();
                found.push((named(name, SymbolKind::Enum), enum_decl.name.span));
            }

            for aggregate in &context.aggregates {
                let owner = &aggregate.name.name;
                found.push((
                    named(owner.clone(), SymbolKind::Aggregate),
                    aggregate.name.span,
                ));

                for entity in &aggregate.entities {
                    let name = format!("{owner}.{}", entity.name.name);
                    found.push((named(name, SymbolKind::Entity), entity.name.span));
                }

                for event in &aggregate.events {
                    let name = format!("{owner}.{}", event.name.name);
                    found.push((named(name, SymbolKind::Event), event.name.span));
                }
            }
        }

        found
    }

    /// The types `named` keeps whole inside it, through its fields or its
    /// variants' fields, and the enums it includes, in the order they're
    /// written, once each. An enum of errors only counts what it includes,
    /// since the fields of errors are checked on their own.
    fn types_held(&self, named: &Resolved) -> Vec<Resolved> {
        let mut held = Vec::new();

        if !self.is_error_type(named) {
            for ty in self.field_types(named) {
                add_held(&ty, &mut held);
            }

            held.retain(|held| !self.is_error_type(held));
        }

        // An enum holds every variant of an enum it includes.
        for included in self.written_includes(named) {
            if included.kind == SymbolKind::Enum && !held.contains(&included) {
                held.push(included);
            }
        }

        held
    }

    /// The types of the fields of `named`, or of its variants if it's an enum.
    fn field_types(&self, named: &Resolved) -> Vec<Type> {
        if named.kind == SymbolKind::Enum {
            return (self.variants_of(named).into_iter())
                .filter(|variant| variant.error.is_none())
                .flat_map(|variant| {
                    (variant.fields.iter()).map(move |field| (variant.scope, field))
                })
                .map(|(scope, field)| self.lower_type(&scope, &field.ty))
                .collect();
        }

        let scope = self.scope_of(named);

        (self.fields_of(named).unwrap_or(&[]).iter())
            .map(|field| self.lower_type(&scope, &field.ty))
            .collect()
    }

    /// What the enum `named` names in its `include` lines, leaving out any
    /// that lead back round to it: following those would never end, and
    /// `check_type_cycles` reports them.
    pub(super) fn includes_of(&self, named: &Resolved) -> Vec<Resolved> {
        (self.written_includes(named).into_iter())
            .filter(|included| !self.includes_lead_to(included, named))
            .collect()
    }

    /// What the enum `named` names in its `include` lines, as written.
    fn written_includes(&self, named: &Resolved) -> Vec<Resolved> {
        if named.kind != SymbolKind::Enum {
            return Vec::new();
        }

        let context = &self.program.contexts[&named.context];

        let Some(decl) = context.enums.iter().find(|e| e.name.name == named.name) else {
            return Vec::new();
        };

        let scope = Scope {
            context,
            aggregate: None,
            service: None,
            arguments: &[],
            instance: None,
        };

        (decl.includes.iter())
            .filter_map(|include| self.resolve(&scope, include))
            .collect()
    }

    /// Whether `from` is `to`, or includes it through its `include` lines
    /// and theirs.
    fn includes_lead_to(&self, from: &Resolved, to: &Resolved) -> bool {
        let mut waiting = vec![from.clone()];
        let mut seen = HashSet::new();

        while let Some(at) = waiting.pop() {
            if at == *to {
                return true;
            }

            if seen.insert(at.clone()) {
                waiting.extend(self.written_includes(&at));
            }
        }

        false
    }

    /// What to tell the user about `circle`. Names from another context than
    /// the first are written in full.
    fn circle_message(&self, circle: &[Resolved]) -> String {
        let first = &circle[0];
        let word = kind_word(first.kind);
        let name = &first.name;
        let advice = self.circle_advice(circle);

        if circle.len() == 1 {
            return format!(
                "{word} `{name}` holds itself, so it has no known size, \
                 and every type needs one; {advice}"
            );
        }

        let named = |held: &Resolved| {
            if held.context == first.context {
                return format!("`{}`", held.name);
            }

            format!("`{}.{}`", held.context, held.name)
        };

        let steps: Vec<String> = circle.iter().chain(&circle[..1]).map(named).collect();

        format!(
            "{word} `{name}` goes round in a circle: {} holds {}, so they have no known size, \
             and every type needs one; {advice}",
            steps[0],
            steps[1..].join(", which holds "),
        )
    }

    /// What to hold instead, for the message about `circle`. An aggregate
    /// or entity in it has an identity, so the way round is its id; values,
    /// enums and events have none, so it's an index into a list, shown on
    /// the first type's own field when there's one to show.
    fn circle_advice(&self, circle: &[Resolved]) -> String {
        let instead = match circle {
            [only] => format!("`{}`", only.name),
            _ => "one of them".to_string(),
        };

        let identified = (circle.iter())
            .any(|held| matches!(held.kind, SymbolKind::Aggregate | SymbolKind::Entity));

        if identified {
            return format!("hold an id instead of {instead}, such as a list of ids");
        }

        let advice = format!("hold an index into a list instead of {instead}");
        let next = &circle[1 % circle.len()];

        match self.field_with_index(&circle[0], next) {
            Some(field) => format!("{advice}, such as `{field}`"),
            None => advice,
        }
    }

    /// The first field of `named` that holds `next`, written with an `Int`
    /// in its place: `next: Option<Int>` for `next: Option<Node>`, or
    /// `value Id: Int` for a single-value type. `None` when `named` only
    /// holds `next` through an `include` line.
    fn field_with_index(&self, named: &Resolved, next: &Resolved) -> Option<String> {
        let holds_next = |scope: &Scope, field: &Field| {
            let mut held = Vec::new();
            add_held(&self.lower_type(scope, &field.ty), &mut held);

            held.contains(next)
        };

        if named.kind == SymbolKind::Enum {
            return (self.variants_of(named).into_iter())
                .filter(|variant| variant.error.is_none())
                .find_map(|variant| {
                    let field =
                        (variant.fields.iter()).find(|field| holds_next(&variant.scope, field))?;
                    let ty = self.with_index(&variant.scope, &field.ty, next);

                    Some(format!("{}: {ty}", field.name.name))
                });
        }

        let scope = self.scope_of(named);
        let fields = self.fields_of(named)?;
        let field = fields.iter().find(|field| holds_next(&scope, field))?;
        let ty = self.with_index(&scope, &field.ty, next);

        if self.is_single_value(named) {
            return Some(format!("value {}: {ty}", named.name));
        }

        Some(format!("{}: {ty}", field.name.name))
    }

    /// `ty` as written, with `Int` wherever it names `next`.
    fn with_index(&self, scope: &Scope, ty: &TypeExpr, next: &Resolved) -> String {
        if self.lower_type(scope, ty) == Type::Named(next.clone()) {
            return "Int".to_string();
        }

        let mut text = ty.path.text();

        if let Some(number) = ty.number {
            text.push_str(&format!("<{number}>"));
        } else if !ty.arguments.is_empty() {
            let arguments: Vec<String> = (ty.arguments.iter())
                .map(|argument| self.with_index(scope, argument, next))
                .collect();

            text.push_str(&format!("<{}>", arguments.join(", ")));
        }

        text
    }

    /// Whether `named` is a value written around one value: `value Id: Int`.
    fn is_single_value(&self, named: &Resolved) -> bool {
        if named.kind != SymbolKind::Value {
            return false;
        }

        let context = &self.program.contexts[&named.context];

        (context.values.iter()).any(|value| value.name.name == named.name && value.single)
    }
}

/// Adds each type of a held kind that `ty` keeps whole inside it, through
/// lists, sets, options, maps and results, to `held`, once each.
fn add_held(ty: &Type, held: &mut Vec<Resolved>) {
    match ty {
        Type::List(item) | Type::SizedList(item, _) | Type::Set(item) | Type::Option(item) => {
            add_held(item, held);
        }
        Type::Map(key, value) | Type::Result(key, value) => {
            add_held(key, held);
            add_held(value, held);
        }
        Type::Named(named) if HELD_KINDS.contains(&named.kind) && !held.contains(named) => {
            held.push(named.clone());
        }
        _ => {}
    }
}

/// The way from `start` back to itself through the types each one holds,
/// starting with `start`, or `None` when there's none.
fn circle_from(
    start: &Resolved,
    holds: &HashMap<Resolved, Vec<Resolved>>,
) -> Option<Vec<Resolved>> {
    /// Follows what `at` holds, with `way` the steps taken from `start` so
    /// far, and gives back whether one leads back to `start`.
    fn follow(
        at: &Resolved,
        start: &Resolved,
        holds: &HashMap<Resolved, Vec<Resolved>>,
        way: &mut Vec<Resolved>,
        seen: &mut HashSet<Resolved>,
    ) -> bool {
        way.push(at.clone());

        for next in holds.get(at).into_iter().flatten() {
            if next == start {
                return true;
            }

            if seen.insert(next.clone()) && follow(next, start, holds, way, seen) {
                return true;
            }
        }

        way.pop();

        false
    }

    let mut way = Vec::new();
    let mut seen = HashSet::from([start.clone()]);

    follow(start, start, holds, &mut way, &mut seen).then_some(way)
}

/// The word a declaration of `kind` is written with.
fn kind_word(kind: SymbolKind) -> &'static str {
    match kind {
        SymbolKind::Entity => "entity",
        SymbolKind::Aggregate => "aggregate",
        SymbolKind::Enum => "enum",
        SymbolKind::Event => "event",
        _ => "value",
    }
}
