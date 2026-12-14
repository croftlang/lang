//! The built-in methods of lists.

use croft_syntax::ast::{Argument, Expr, ExprKind};
use croft_syntax::Span;

use super::method::entity_of;
use super::BodyChecker;
use crate::check::known::Known;
use crate::types::Type;

impl<'c, 'a> BodyChecker<'c, 'a> {
    /// A list of entities is also looked up, replaced and removed by identity.
    /// `written` is the list the method is called on, as written.
    pub(super) fn list_method(
        &mut self,
        (written, item): (&Expr, &Type),
        name: &str,
        arguments: &[Argument],
        span: Span,
        expected: Option<&Type>,
    ) -> Option<Type> {
        let list = Type::list(item.clone());

        let key = match entity_of(item) {
            Some(entity) => self.checker.identity_of(entity),
            None => Type::Int,
        };

        match name {
            "contains" if entity_of(item).is_some() => {
                self.fixed(name, arguments, &[key], Type::Bool, span)
            }
            "contains" => self.fixed(
                name,
                arguments,
                std::slice::from_ref(item),
                Type::Bool,
                span,
            ),
            "get" if entity_of(item).is_some() => {
                self.fixed(name, arguments, &[key], item.clone(), span)
            }
            "get" => self.fixed(
                name,
                arguments,
                &[Type::Int],
                Type::option(item.clone()),
                span,
            ),
            "remove" if entity_of(item).is_some() => {
                self.fixed(name, arguments, &[key], list, span)
            }
            "replace" if entity_of(item).is_some() => {
                self.fixed(name, arguments, std::slice::from_ref(item), list, span)
            }
            "index_of" if entity_of(item).is_none() => self.fixed(
                name,
                arguments,
                std::slice::from_ref(item),
                Type::option(Type::Int),
                span,
            ),
            "join" if *item == Type::String => {
                let context = self.scope.context;
                self.checker.check_standard(context, name, span);
                self.fixed(name, arguments, &[Type::String], Type::String, span)
            }
            "add" => self.fixed(name, arguments, std::slice::from_ref(item), list, span),
            "insert" => {
                self.check_insert_place(arguments);
                self.fixed(name, arguments, &[Type::Int, item.clone()], list, span)
            }
            // A list of entities changes an entity by its identity, with
            // `replace`, so it has no `set`.
            "set" if entity_of(item).is_none() => {
                self.check_set_place(written, arguments);
                self.fixed(name, arguments, &[Type::Int, item.clone()], list, span)
            }
            "drop" | "take" => self.fixed(name, arguments, &[Type::Int], list, span),
            "reverse" | "unique" => self.fixed(name, arguments, &[], list, span),
            // Numbers by size, and strings byte by byte.
            "sort" if item.is_number() || *item == Type::String => {
                self.fixed(name, arguments, &[], list, span)
            }
            "sort_by" => {
                self.lambda_returning(name, arguments, item, &Type::Int, span);
                Some(list)
            }
            "filter" => {
                self.lambda_returning(name, arguments, item, &Type::Bool, span);
                Some(list)
            }
            // The items between those the lambda gives back `true` for, as
            // one list each. Those items are dropped, and empty lists are kept.
            "split" => {
                self.lambda_returning(name, arguments, item, &Type::Bool, span);
                Some(Type::list(list))
            }
            "all" | "any" => {
                self.lambda_returning(name, arguments, item, &Type::Bool, span);
                Some(Type::Bool)
            }
            "count" => {
                self.lambda_returning(name, arguments, item, &Type::Bool, span);
                Some(Type::Int)
            }
            "find" => {
                self.lambda_returning(name, arguments, item, &Type::Bool, span);
                Some(Type::option(item.clone()))
            }
            "sum" => {
                self.lambda_returning(name, arguments, item, &Type::Int, span);
                Some(Type::Int)
            }
            "min_by" | "max_by" => {
                self.lambda_returning(name, arguments, item, &Type::Int, span);
                Some(Type::option(item.clone()))
            }
            "map" => Some(Type::list(
                self.lambda_argument(name, arguments, item, span),
            )),
            "fold" => Some(self.fold(arguments, item, expected, span)),
            _ => None,
        }
    }

    /// `items.fold(start, (total, item) -> ...)`: the lambda is given the
    /// total so far, `start` at first, and each item in turn, and gives back
    /// the next total. The last total is the result.
    fn fold(
        &mut self,
        arguments: &[Argument],
        item: &Type,
        expected: Option<&Type>,
        span: Span,
    ) -> Type {
        let example = "(total, item) -> total + item";

        let [start, lambda] = arguments else {
            self.error(
                format!("`fold` takes 2 arguments, a start and a lambda such as `{example}`"),
                span,
            );

            return Type::Unknown;
        };

        let total = self.expr(&start.value, expected);

        let empty = matches!(&start.value.kind, ExprKind::List(items) if items.is_empty());

        if empty && matches!(&total, Type::List(item) if item.is_unknown()) {
            self.error(
                "an empty list to start `fold` with needs its type from where the result goes, \
                 such as `let names: List<String> = items.fold([], ...)`",
                start.value.span,
            );

            return Type::Unknown;
        }

        let found = self.lambda_with(
            "fold",
            &lambda.value,
            &[total.clone(), item.clone()],
            example,
        );

        if !self.checker.accepts(&total, &found) {
            self.error(
                format!("the lambda passed to `fold` must give back `{total}`, found `{found}`"),
                span,
            );
        }

        total
    }

    /// Reports `insert` at a place known to be below zero, which no list has.
    fn check_insert_place(&mut self, arguments: &[Argument]) {
        let Some(place) = arguments.first() else {
            return;
        };

        let Some(Known::Number { units, places: 0 }) = self.known_local_value(&place.value) else {
            return;
        };

        if units < 0 {
            self.error(
                format!("`insert` needs a place from 0 to the list's length, found {units}"),
                place.value.span,
            );
        }
    }

    /// Reports a place for `set` that's known to be below 0, or known to be
    /// past the end of a list whose length is known.
    fn check_set_place(&mut self, written: &Expr, arguments: &[Argument]) {
        let Some(place) = arguments.first() else {
            return;
        };

        let Some(Known::Number { units, places: 0 }) = self.known_local_value(&place.value) else {
            return;
        };

        let length = match self.known_local_value(written) {
            Some(Known::List(items)) => Some(items.len()),
            _ => None,
        };

        let past_end = length.is_some_and(|length| units >= length as i128);

        if units >= 0 && !past_end {
            return;
        }

        let message = match length {
            Some(0) => format!("`set` has no place to change in an empty list, found {units}"),
            Some(length) => format!(
                "`set` needs a place from 0 to {}, found {units}",
                length - 1
            ),
            None => format!(
                "`set` needs a place from 0 to one less than the list's length, found {units}"
            ),
        };

        self.error(message, place.value.span);
    }

    /// The single lambda argument of a list method, which must give back `result`.
    pub(super) fn lambda_returning(
        &mut self,
        name: &str,
        arguments: &[Argument],
        item: &Type,
        result: &Type,
        span: Span,
    ) {
        let found = self.lambda_argument(name, arguments, item, span);

        if !self.checker.accepts(result, &found) {
            self.error(
                format!("the lambda passed to `{name}` must give back `{result}`, found `{found}`"),
                span,
            );
        }
    }

    /// `[a, b]`: every item has the same type. `[]` takes its item type from
    /// where it is used.
    pub(super) fn list_literal(
        &mut self,
        items: &[croft_syntax::ast::Expr],
        expected: Option<&Type>,
    ) -> Type {
        if expected == Some(&Type::Bytes) {
            return self.bytes_literal(items);
        }

        let expected_item = match expected {
            Some(Type::List(item)) if !item.is_unknown() => Some((**item).clone()),
            _ => None,
        };

        let Some((first, rest)) = items.split_first() else {
            return Type::list(expected_item.unwrap_or(Type::Unknown));
        };

        let item = match expected_item {
            Some(item) => {
                self.expect(first, &item);
                item
            }
            None => self.expr(first, None),
        };

        for other in rest {
            self.expect(other, &item);
        }

        Type::list(item)
    }
}
