//! Places `set` and `insert` can never use. A list has no place below 0, and
//! none at or past the most items its `Length` lets it hold, so `set` there
//! always stops the program, and so does `insert`, which also needs room for
//! one more item. When the place is known, `croft check` reports it. `get`
//! at such a place is allowed: it gives `None`.

use std::collections::HashMap;

use croft_syntax::ast::{ConstraintUse, Parameter};

use super::evaluate::Bindings;
use super::known::Known;
use super::{Checker, Scope};
use crate::types::Type;

/// The most items a list can hold, from the `Length` written on it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Room {
    /// The most items: the `Length`'s last argument.
    pub(crate) most: i128,
    /// The `Length` as written, such as `Length(0, 10)`.
    pub(crate) length: String,
}

/// What's known of the list a place is used on.
pub(crate) enum ListSize<'r> {
    /// Nothing that limits its places.
    Unknown,
    /// Exactly this many items: the list itself is known.
    Items(usize),
    /// At most this many items, from its `Length`.
    Room(&'r Room),
}

/// The place given to `set` or `insert`: every value it can be, from `low`
/// to `high`, and how a message says what was found, `10` or "`i`, which
/// is from 10 to 12".
pub(crate) struct Place {
    pub(crate) low: i128,
    pub(crate) high: i128,
    pub(crate) found: String,
}

impl Place {
    /// A place known to be `value`.
    pub(crate) fn exactly(value: i128) -> Place {
        Place {
            low: value,
            high: value,
            found: value.to_string(),
        }
    }

    /// A place written as `written`, whose value is from `low` to `high`.
    pub(crate) fn between(written: &str, low: i128, high: i128) -> Place {
        if low == high {
            return Place::exactly(low);
        }

        Place {
            low,
            high,
            found: format!("`{written}`, which is from {low} to {high}"),
        }
    }
}

/// The message for `method`, `set` or `insert`, given `place` on a list of
/// `size`, when no value the place can be is one the list could ever have
/// there; `None` when some value might work.
pub(crate) fn place_fault(method: &str, place: &Place, size: ListSize) -> Option<String> {
    let found = &place.found;

    match (method, size) {
        ("set", ListSize::Items(0)) => Some(format!(
            "`set` has no place to change in an empty list, found {found}"
        )),
        ("set", ListSize::Items(items)) => (place.high < 0 || place.low >= items as i128)
            .then(|| format!("`set` needs a place from 0 to {}, found {found}", items - 1)),
        ("insert", ListSize::Items(items)) if place.low > items as i128 => Some(format!(
            "`insert` needs a place from 0 to {items}, found {found}"
        )),
        ("set", _) if place.high < 0 => Some(format!(
            "`set` needs a place from 0 to one less than the list's length, found {found}"
        )),
        ("insert", _) if place.high < 0 => Some(format!(
            "`insert` needs a place from 0 to the list's length, found {found}"
        )),
        (_, ListSize::Room(room)) if place.low < room.most => None,
        ("set", ListSize::Room(room)) if room.most == 0 => Some(format!(
            "`set` has no place to change in a list that `{}` keeps empty, found {found}",
            room.length
        )),
        ("insert", ListSize::Room(room)) if room.most == 0 => Some(format!(
            "`insert` has no room in a list that `{}` keeps empty, found {found}",
            room.length
        )),
        ("set", ListSize::Room(room)) => Some(format!(
            "`set` needs a place from 0 to one less than the list's length, \
             so from 0 to {} with `{}`, found {found}",
            room.most - 1,
            room.length
        )),
        ("insert", ListSize::Room(room)) => Some(format!(
            "`insert` needs a place from 0 to the list's length, with room for one more \
             item, so from 0 to {} with `{}`, found {found}",
            room.most - 1,
            room.length
        )),
        _ => None,
    }
}

impl<'a> Checker<'a> {
    /// The most items the built-in `Length` among `constraints`, written in
    /// `scope`, lets a list hold, when it's known now.
    pub(super) fn room_in(&self, scope: &Scope, constraints: &[ConstraintUse]) -> Option<Room> {
        let length = (constraints.iter())
            .find(|constraint| !constraint.each && constraint.name.text() == "Length")?;

        let most = self.known_value(scope, &Bindings::new(), length.arguments.last()?)?;

        let Known::Number { units, places: 0 } = most else {
            return None;
        };

        Some(Room {
            most: units.max(0),
            length: length.text(),
        })
    }

    /// Each list among `parameters`, written in `owner`, and each list
    /// field of a parameter, as `shelf.items`, by name, with its room when
    /// it has a `Length` whose most is known.
    pub(super) fn parameter_lists(
        &self,
        owner: &Scope,
        parameters: &[Parameter],
    ) -> HashMap<String, Option<Room>> {
        let mut lists = HashMap::new();

        for parameter in parameters {
            let name = &parameter.name.name;

            let named = match self.parameter_type(owner, parameter) {
                Type::List(_) => {
                    let room = self.room_in(owner, &parameter.constraints);
                    lists.insert(name.clone(), room);
                    continue;
                }
                Type::Named(named) => named,
                _ => continue,
            };

            let Some(fields) = self.fields_of(&named) else {
                continue;
            };

            let declared = self.scope_of(&named);

            for field in fields {
                if !matches!(self.lower_type(&declared, &field.ty), Type::List(_)) {
                    continue;
                }

                let room = self.room_in(&declared, &field.constraints);
                lists.insert(format!("{name}.{}", field.name.name), room);
            }
        }

        lists
    }
}
