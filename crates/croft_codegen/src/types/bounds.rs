//! How long a string, a `Bytes` or a list can be. Code generation works out a
//! bound for each one it builds, from literals, `Length` constraints and the
//! methods that make one from another, and keeps it in a `croft_text_N`, a
//! `croft_bytes_N` or a `croft_listN_...` of just that size. A string or
//! `Bytes` with no bound is a full `croft_string` or `croft_bytes`, of the
//! shared string or `Bytes` size, and a list with no bound
//! below the shared size a full `croft_list_...`.

use croft_analysis::Type;

use crate::Generator;

/// Whether a value of `ty` is a string, of any size.
pub fn is_string(ty: &Type) -> bool {
    matches!(ty, Type::String | Type::Text(_) | Type::Borrowed(_))
}

/// Whether a value of `ty` is `Bytes`, of any size.
pub fn is_bytes(ty: &Type) -> bool {
    matches!(ty, Type::Bytes | Type::SizedBytes(_))
}

/// The type of a list's items, whatever its size.
pub fn list_item(ty: &Type) -> Option<&Type> {
    match ty {
        Type::List(item) | Type::SizedList(item, _) => Some(item),
        _ => None,
    }
}

/// `ty` with every bounded string a plain `String` again, every bounded
/// `Bytes` a plain `Bytes` and every sized list a plain `List`: the type the
/// checker gave it.
pub fn unbounded(ty: &Type) -> Type {
    match ty {
        Type::Text(_) | Type::Borrowed(_) => Type::String,
        Type::SizedBytes(_) => Type::Bytes,
        Type::List(item) | Type::SizedList(item, _) => Type::list(unbounded(item)),
        Type::Option(item) => Type::option(unbounded(item)),
        Type::Map(key, value) => Type::map(unbounded(key), unbounded(value)),
        Type::Set(item) => Type::set(unbounded(item)),
        Type::Result(value, error) => Type::result(unbounded(value), unbounded(error)),
        other => other.clone(),
    }
}

/// Whether `ty` holds a bounded string, `Bytes` or list anywhere.
pub fn has_bound(ty: &Type) -> bool {
    match ty {
        Type::Text(_) | Type::Borrowed(_) | Type::SizedBytes(_) | Type::SizedList(..) => true,
        Type::List(item) | Type::Set(item) | Type::Option(item) => has_bound(item),
        Type::Map(key, value) | Type::Result(key, value) => has_bound(key) || has_bound(value),
        _ => false,
    }
}

impl<'a> Generator<'a> {
    /// A string of at most `length` characters: a full string when that is
    /// the size a string with no `Length` has, and a size of its own, shorter
    /// or longer, otherwise. None is kept in more than the most any string
    /// can need, and as C has no empty arrays, each holds at least one.
    pub fn text_type(&self, length: i64) -> Type {
        let length = length.min(self.rough_text()).max(1);

        if length == self.sizes.string_capacity {
            return Type::String;
        }

        Type::Text(length as u32)
    }

    /// A string of exactly `length` characters, such as a literal: like
    /// `text_type`, but kept in a size of its own even past the longest
    /// `Length` in the program, since it's known to need that much, but no
    /// more than the target's `max_length`. It counts towards the longest
    /// string the program has, and the most a rough one can need.
    pub fn exact_text_type(&self, length: i64) -> Type {
        self.ask_literal(length, false);
        self.sized_text(length)
    }

    /// A string of exactly `length` characters made by joining others, as
    /// `exact_text_type` gives it. It counts towards the longest string the
    /// program has, but not the most a rough one can need, so a rough
    /// string joined to more can't grow its own bound.
    pub fn joined_text_type(&self, length: i64) -> Type {
        self.ask(length, false);
        self.sized_text(length)
    }

    /// A string of exactly `length` characters, of its own size past what a
    /// rough one can need.
    fn sized_text(&self, length: i64) -> Type {
        if length <= self.rough_text() {
            return self.text_type(length);
        }

        Type::Text(length.min(self.max_length()) as u32)
    }

    /// `Bytes` of exactly `length` values, such as `[1, 2, 3]`: like
    /// `bytes_type`, but kept in a size of its own even past the longest
    /// `Length` in the program, and at most the target's `max_length`.
    pub fn exact_bytes_type(&self, length: i64) -> Type {
        self.ask_literal(length, true);
        self.sized_bytes(length)
    }

    /// `Bytes` of exactly `length` values made by joining others, as
    /// `joined_text_type` makes a string.
    pub fn joined_bytes_type(&self, length: i64) -> Type {
        self.ask(length, true);
        self.sized_bytes(length)
    }

    /// `Bytes` of exactly `length` values, of their own size past what
    /// rough ones can need.
    fn sized_bytes(&self, length: i64) -> Type {
        if length <= self.rough_bytes() {
            return self.bytes_type(length);
        }

        Type::SizedBytes(length.min(self.max_length()) as u32)
    }

    /// `Bytes` of at most `length` values: a full `Bytes` when that is the
    /// size a `Bytes` with no `Length` has, and a size of its own, shorter or
    /// longer, otherwise. None is kept in more than the most any `Bytes` can
    /// need, and like a string, each holds at least one.
    pub fn bytes_type(&self, length: i64) -> Type {
        let length = length.min(self.rough_bytes()).max(1);

        if length == self.sizes.bytes_capacity {
            return Type::Bytes;
        }

        Type::SizedBytes(length as u32)
    }

    /// A list of at most `length` items: the shared list of `item` when
    /// that's its size, and a size of its own, fewer or more, otherwise.
    /// A list sized from its own values, such as text split into parts,
    /// keeps them all even when a `Length` on another value makes the
    /// shared size smaller. Like a string, it holds at least one, and like
    /// any list, at most the target's `max_length`.
    pub fn list_type(&self, item: Type, length: i64) -> Type {
        self.list_with_room(item, length)
    }

    /// The list `add` or `insert` gives back: room for one more item of
    /// `item` than `list` has. A list in the shared room a `Length` gives
    /// lists of `item` stays in it, so adding to a full one stops the
    /// program there, as it did before the item was added.
    pub fn one_more(&self, item: Type, list: &Type) -> Type {
        if matches!(list, Type::List(_)) && self.sizes.has_list_length(&item) {
            return Type::list(item);
        }

        self.list_with_room(item, self.capacity(list) + 1)
    }

    /// A list with room for `length` items, fewer or more than the shared
    /// size for lists of `item`: what a list made from another holds, such
    /// as `map`'s answer or a map's `keys`, since it has an item for each of
    /// the other's. Unlike `list_type`, it never has less room than that,
    /// so every item fits. Like any list, it holds at least one and at most
    /// the target's `max_length`.
    pub fn list_with_room(&self, item: Type, length: i64) -> Type {
        if length == self.sizes.list_capacity(&item) {
            return Type::list(item);
        }

        Type::SizedList(Box::new(item), length.clamp(1, self.max_length()) as u32)
    }

    /// The most items a list of `ty` holds.
    pub fn capacity(&self, ty: &Type) -> i64 {
        match ty {
            Type::SizedList(_, length) => i64::from(*length),
            Type::List(item) => self.sizes.list_capacity(item),
            _ => 0,
        }
    }

    /// A list of `ty`'s size holding items of `item`, even when lists of
    /// `item` hold fewer by default.
    pub fn with_item(&self, ty: &Type, item: Type) -> Type {
        self.list_with_room(item, self.capacity(ty))
    }

    /// `ty` with each string as short as it can be and each list as small:
    /// the type of `None`, `[]` or `Err(e)`, which hold nothing at all.
    pub fn narrowest(&self, ty: &Type) -> Type {
        match ty {
            Type::String | Type::Text(_) => self.text_type(1),
            Type::Bytes | Type::SizedBytes(_) => self.bytes_type(1),
            Type::List(item) | Type::SizedList(item, _) => self.list_type(self.narrowest(item), 1),
            Type::Option(item) => Type::option(self.narrowest(item)),
            Type::Map(key, value) => Type::map(self.narrowest(key), self.narrowest(value)),
            Type::Set(item) => Type::set(self.narrowest(item)),
            Type::Result(value, error) => {
                Type::result(self.narrowest(value), self.narrowest(error))
            }
            other => other.clone(),
        }
    }

    /// `ty` with each borrowed string a string of its own, as a value that
    /// leaves the function, or is written to, needs.
    pub fn owned_type(&self, ty: &Type) -> Type {
        match ty {
            Type::Borrowed(length) => self.joined_text_type(i64::from(*length)),
            Type::List(item) | Type::SizedList(item, _) => {
                self.with_item(ty, self.owned_type(item))
            }
            Type::Option(item) => Type::option(self.owned_type(item)),
            Type::Map(key, value) => Type::map(self.owned_type(key), self.owned_type(value)),
            Type::Set(item) => Type::set(self.owned_type(item)),
            Type::Result(value, error) => {
                Type::result(self.owned_type(value), self.owned_type(error))
            }
            other => other.clone(),
        }
    }

    /// The most characters a string of `ty` holds, or values a `Bytes` does.
    pub fn bound(&self, ty: &Type) -> i64 {
        match ty {
            Type::Text(length) | Type::Borrowed(length) | Type::SizedBytes(length) => {
                i64::from(*length)
            }
            Type::Bytes => self.sizes.bytes_capacity,
            _ => self.sizes.string_capacity,
        }
    }

    /// A type with room for a value of either `a` or `b`, which differ only
    /// in the bounds of their strings, `Bytes` and lists.
    /// Two borrowed strings give a borrowed string; a borrowed string and
    /// one of its own give one of its own.
    pub fn wider(&self, a: &Type, b: &Type) -> Type {
        if let (Some(a_item), Some(b_item)) = (list_item(a), list_item(b)) {
            let length = self.capacity(a).max(self.capacity(b));
            return self.list_with_room(self.wider(a_item, b_item), length);
        }

        match (a, b) {
            (Type::Borrowed(a), Type::Borrowed(b)) => Type::Borrowed((*a).max(*b)),
            // Each already has the room it needs, even a literal longer
            // than any `Length`, so the wider one keeps all of it.
            (a, b) if is_string(a) && is_string(b) => {
                self.joined_text_type(self.bound(a).max(self.bound(b)))
            }
            (a, b) if is_bytes(a) && is_bytes(b) => {
                self.joined_bytes_type(self.bound(a).max(self.bound(b)))
            }
            (Type::Option(a), Type::Option(b)) => Type::option(self.wider(a, b)),
            (Type::Map(ak, av), Type::Map(bk, bv)) => {
                Type::map(self.wider(ak, bk), self.wider(av, bv))
            }
            (Type::Set(a), Type::Set(b)) => Type::set(self.wider(a, b)),
            (Type::Result(av, ae), Type::Result(bv, be)) => {
                Type::result(self.wider(av, bv), self.wider(ae, be))
            }
            (a, _) => a.clone(),
        }
    }

    /// A type with room for no more than either `a` or `b` holds, which
    /// differ only in the bounds of their strings, `Bytes` and lists: what a
    /// function gives back, kept within its declared result.
    pub fn narrower(&self, a: &Type, b: &Type) -> Type {
        if let (Some(a_item), Some(b_item)) = (list_item(a), list_item(b)) {
            let length = self.capacity(a).min(self.capacity(b));
            return self.list_with_room(self.narrower(a_item, b_item), length);
        }

        match (a, b) {
            (a, b) if is_string(a) && is_string(b) => {
                self.text_type(self.bound(a).min(self.bound(b)))
            }
            (a, b) if is_bytes(a) && is_bytes(b) => {
                self.bytes_type(self.bound(a).min(self.bound(b)))
            }
            (Type::Option(a), Type::Option(b)) => Type::option(self.narrower(a, b)),
            (Type::Map(ak, av), Type::Map(bk, bv)) => {
                Type::map(self.narrower(ak, bk), self.narrower(av, bv))
            }
            (Type::Result(av, ae), Type::Result(bv, be)) => {
                Type::result(self.narrower(av, bv), self.narrower(ae, be))
            }
            (a, _) => a.clone(),
        }
    }

    /// `bounded` when it is `ty` with only its strings' bounds worked out;
    /// otherwise `ty`, as when a value is passed where a wider type is wanted.
    pub fn keep_bound(&self, bounded: &Type, ty: &Type) -> Type {
        if unbounded(bounded) == unbounded(ty) {
            return bounded.clone();
        }

        ty.clone()
    }
}
