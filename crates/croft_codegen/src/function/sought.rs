//! The value `contains`, `index_of` and the lookups of maps and sets look
//! for. A value longer than any item can be is never equal to one, so it's
//! never copied into an item's size, where it wouldn't fit and would stop
//! the program: `words.contains(typed)` with a long `typed` gives back
//! `false`.

use croft_analysis::Type;
use croft_syntax::ast::{Argument, ExprKind};

use super::Writer;
use crate::types::bounds::{is_bytes, is_string, list_item};

/// What a search looks for: `key`, ready to compare with items of the type
/// it was sought among, or a value that must first be copied into an
/// item's size, which it only fits when `test` holds.
pub(super) struct Sought {
    key: String,
    copied: Option<(Type, Type, String)>,
}

impl Sought {
    /// Whether the key is copied into an item's size inside a test that it
    /// fits.
    pub(super) fn is_copied(&self) -> bool {
        self.copied.is_some()
    }
}

impl<'g, 'a> Writer<'g, 'a> {
    /// `value`, the first of `arguments`, looked for among items of `item`.
    /// A string or `Bytes` is compared where it is, with no copy. Anything
    /// else is copied into an item's size, and when it can be too large for
    /// one, only after a test that it fits: `start_search` writes that.
    pub(super) fn sought(&mut self, arguments: &[Argument], item: &Type) -> Sought {
        let key = |key: String| Sought { key, copied: None };

        let Some(value) = arguments.first().map(|argument| &argument.value) else {
            return key("0".to_string());
        };

        if is_string(item) {
            // A literal, or a string the function borrows, is a view
            // already.
            let is_view = match &value.kind {
                ExprKind::String(_) => true,
                ExprKind::Name(name) => {
                    (self.lookup(name)).is_some_and(|(c, _)| self.views.contains(&c))
                }
                _ => false,
            };

            if is_view {
                return key(self.bounded_view(value).0);
            }

            let (c, made) = self.eval(value, Some(item));

            if is_string(&made) {
                return key(c);
            }

            return key(self.convert(c, &made, item));
        }

        if is_bytes(item) {
            let (c, made) = self.bytes_place(value);

            if is_bytes(&made) {
                return key(c);
            }

            return key(self.convert(c, &made, item));
        }

        // A list written out that fits is made straight in an item's size,
        // and so is anything that can't be larger than an item.
        let fitting_list = match &value.kind {
            ExprKind::List(items) => items.len() as i64 <= self.gen.capacity(item),
            _ => false,
        };

        if fitting_list
            || self.gen.model.single_value_inner(item).is_some()
            || list_item(item).is_none()
        {
            return key(self.value(value, item));
        }

        // A list written out that doesn't fit is made in a size of its own.
        let (c, made) = match (&value.kind, list_item(item)) {
            (ExprKind::List(items), Some(inner)) => {
                let made = (self.gen).list_with_room(inner.clone(), items.len() as i64);
                (self.value(value, &made), made)
            }
            _ => self.eval(value, None),
        };

        if !self.can_test_fit(&made, item) {
            return key(self.convert(c, &made, item));
        }

        let test = self.fits(&c, &made, item);

        if test.is_empty() {
            return key(self.convert(c, &made, item));
        }

        Sought {
            key: c,
            copied: Some((made, item.clone(), test)),
        }
    }

    /// The key `sought` compares with items, copied into an item's size
    /// inside `if (it fits) {` when it needs to be, which `end_search`
    /// closes.
    pub(super) fn start_search(&mut self, sought: &Sought) -> String {
        let Some((made, item, test)) = &sought.copied else {
            return sought.key.clone();
        };

        self.open(format!("if ({test})"));
        self.convert(sought.key.clone(), made, item)
    }

    /// Ends the search for `sought`: when its key didn't fit an item,
    /// `otherwise` is written, giving back that nothing was found.
    pub(super) fn end_search(&mut self, sought: &Sought, otherwise: Option<String>) {
        if sought.copied.is_none() {
            return;
        }

        self.close();

        if let Some(otherwise) = otherwise {
            self.open("else");
            self.line(otherwise);
            self.close();
        }
    }

    /// Whether `fits` can write a test that a value of `from` fits in `to`.
    fn can_test_fit(&self, from: &Type, to: &Type) -> bool {
        if self.gen.c_type(from) == self.gen.c_type(to) {
            return true;
        }

        if is_string(from) && is_string(to) || is_bytes(from) && is_bytes(to) {
            return true;
        }

        match (list_item(from), list_item(to)) {
            (Some(from), Some(to)) => self.can_test_fit(from, to),
            _ => false,
        }
    }

    /// Whether every value of `from` fits in `to`.
    fn always_fits(&self, from: &Type, to: &Type) -> bool {
        if self.gen.c_type(from) == self.gen.c_type(to) {
            return true;
        }

        if is_string(to) || is_bytes(to) {
            return self.gen.bound(from) <= self.gen.bound(to);
        }

        match (list_item(from), list_item(to)) {
            (Some(from_item), Some(to_item)) => {
                self.gen.capacity(from) <= self.gen.capacity(to)
                    && self.always_fits(from_item, to_item)
            }
            _ => true,
        }
    }

    /// A C test that `c`, of `from`, fits in `to`, writing any lines it
    /// needs first, or nothing when it always fits.
    fn fits(&mut self, c: &str, from: &Type, to: &Type) -> String {
        if self.always_fits(from, to) {
            return String::new();
        }

        if is_string(to) || is_bytes(to) {
            return format!("{c}.length <= {}", self.gen.bound(to));
        }

        let (Some(from_item), Some(to_item)) = (list_item(from), list_item(to)) else {
            return String::new();
        };

        let (from_item, to_item) = (from_item.clone(), to_item.clone());
        let room = self.gen.capacity(to);

        let length = match self.gen.capacity(from) <= room {
            true => String::new(),
            false => format!("{c}.length <= {room}"),
        };

        if self.always_fits(&from_item, &to_item) {
            return length;
        }

        let fitting = self.raw_variable("fits", "int");
        let index = self.index_variable();

        let first = match length.is_empty() {
            true => "1".to_string(),
            false => length,
        };

        self.line(format!("{fitting} = {first};"));

        self.open(format!(
            "for ({index} = 0; {fitting} && {index} < {c}.length; {index}++)"
        ));

        let item = self.fits(&format!("{c}.items[{index}]"), &from_item, &to_item);
        self.line(format!("{fitting} = {item};"));

        self.close();

        fitting
    }
}
