//! Maps in C: a length, and keys and values side by side in the order the
//! keys were added, as many as the longest `Length` constraint on that type
//! of map allows. A small map's
//! lookups go through the keys in order, which is quick for the small maps a
//! program keeps and needs no hashing on an 8-bit machine; a large one also
//! keeps a hash index (see `find.rs`).

use croft_analysis::{Meaning, Type};
use croft_syntax::ast::{Argument, Expr, ExprKind, InterpolatedPart};

use super::find::Found;
use super::Writer;

/// Where `m = m.set(k, ...)` found `k` in `m`, before working out the
/// new value: `map` and `key` are their C, `spelled` is `k` as
/// `spelling` gives it, and `index` the variable holding the key's place,
/// or the length when it isn't there.
pub(super) struct LookedUp {
    map: String,
    key: String,
    spelled: Option<String>,
    index: String,
}

impl<'g, 'a> Writer<'g, 'a> {
    /// `["CNHKG": 4]`: a map holding these entries.
    pub fn map_literal(&mut self, entries: &[(Expr, Expr)], ty: &Type) -> String {
        let Type::Map(key, value) = ty else {
            return "0".to_string();
        };

        // Its keys and values have room for the string literals among them.
        let (key, value) = &self.room_for_entries(entries, key, value);
        let ty = &Type::map(key.clone(), value.clone());

        let map = self.temp(ty);
        self.make_empty(&map, ty);

        for (entry_key, entry_value) in entries {
            let k = self.value(entry_key, key);
            let v = self.value(entry_value, value);
            self.map_set_in_place(&map, &k, &v, ty);
        }

        self.clear_unused(&map, ty);

        map
    }

    /// A method of `map`, a map from `key` to `value`.
    pub fn map_method(
        &mut self,
        map: &str,
        key: &Type,
        value: &Type,
        name: &str,
        arguments: &[Argument],
        ty: &Type,
    ) -> String {
        let map_type = Type::map(key.clone(), value.clone());

        let argument = |writer: &mut Self, index: usize, want: &Type| match arguments.get(index) {
            Some(argument) => writer.value(&argument.value, want),
            None => "0".to_string(),
        };

        // A `get` or `contains` of the key `m = m.set(k, ...)` already
        // looked up reads where that found it. When the key is written the
        // same way, of names that hold what they did then, it isn't worked
        // out again.
        let looked_up = |writer: &Self, k: Option<&str>| {
            let looked = writer
                .looked_up
                .as_ref()
                .filter(|looked| looked.map == map)?;
            let spelled = arguments
                .first()
                .and_then(|argument| writer.spelling(&argument.value));
            let same = match k {
                Some(k) => looked.key == k,
                None => spelled.is_some() && looked.spelled == spelled,
            };

            same.then(|| looked.index.clone())
        };

        let reused = match name {
            "get" | "contains" => looked_up(self, None),
            _ => None,
        };

        // Looking for a key never copies it into a key's size: one that
        // doesn't fit isn't there.
        let sought = match (&reused, name) {
            (None, "get" | "contains" | "remove") => Some(self.sought(arguments, key)),
            _ => None,
        };

        let k = match (&reused, &sought) {
            (None, None) => argument(self, 0, key),
            _ => String::new(),
        };

        match name {
            "get" | "contains" => {
                let index = match (reused, &sought) {
                    (Some(index), _) => index,
                    (None, Some(sought)) => {
                        let k = self.start_search(sought);

                        // An index found earlier isn't set again when the
                        // key doesn't fit.
                        let earlier = match sought.is_copied() {
                            true => None,
                            false => looked_up(self, Some(&k)),
                        };

                        let index = match earlier {
                            Some(index) => index,
                            None => self.map_find(map, &k, key, &map_type).index,
                        };

                        self.end_search(sought, Some(format!("{index} = {map}.length;")));
                        index
                    }
                    (None, None) => self.map_find(map, &k, key, &map_type).index,
                };

                if name == "contains" {
                    return format!("({index} < {map}.length)");
                }

                // The value found is kept in the size the map keeps it in.
                let found_type = self.gen.keep_bound(&Type::option(value.clone()), ty);
                let found = self.temp(&found_type);
                let found = self.typed(found, &found_type);

                self.open(format!("if ({index} < {map}.length)"));
                self.line(format!("{found}.some = 1;"));
                self.line(format!("{found}.value = {map}.values[{index}];"));
                self.close();

                found
            }
            "set" => {
                let v = argument(self, 1, value);
                let copy = self.temp(&map_type);
                self.copy_whole(&copy, map, &map_type);
                self.map_set_in_place(&copy, &k, &v, &map_type);
                self.typed(copy, &map_type)
            }
            "remove" => {
                let copy = self.temp(&map_type);
                self.copy_whole(&copy, map, &map_type);

                let k = match &sought {
                    Some(sought) => self.start_search(sought),
                    None => k,
                };

                // The entries after it move down one place, so the rest keep
                // the order they were added in, as a set's items do.
                let index = self.map_find(&copy, &k, key, &map_type).index;
                self.open(format!("if ({index} < {copy}.length)"));
                self.line(format!("{copy}.length--;"));

                self.open(format!("for (; {index} < {copy}.length; {index}++)"));

                self.line(format!("{copy}.keys[{index}] = {copy}.keys[{index} + 1];"));

                self.line(format!(
                    "{copy}.values[{index}] = {copy}.values[{index} + 1];"
                ));

                self.close();
                self.fill_index(&copy, &map_type);
                self.close();

                if let Some(sought) = &sought {
                    self.end_search(sought, None);
                }

                self.typed(copy, &map_type)
            }
            _ => "0".to_string(),
        }
    }

    /// `map.keys()` or `map.values()`, as a list with room for every entry,
    /// even when a `Length` on another list of the same items holds fewer.
    pub fn map_list(&mut self, map: &str, map_type: &Type, item: &Type, field: &str) -> String {
        let entries = self.gen.sizes.map_capacity(map_type);
        let list_type = self.gen.list_with_room(item.clone(), entries);
        let list = self.temp(&list_type);
        let index = self.index_variable();

        self.line(format!("{list}.length = {map}.length;"));

        self.open(format!(
            "for ({index} = 0; {index} < {map}.length; {index}++)"
        ));

        self.line(format!("{list}.items[{index}] = {map}.{field}[{index}];"));
        self.close();
        self.clear_unused(&list, &list_type);

        list
    }

    /// Where `key` is in `map`, a map of `ty`, or its length when it isn't
    /// there.
    fn map_find(&mut self, map: &str, key: &str, key_type: &Type, ty: &Type) -> Found {
        self.find_entry(map, "keys", key, key_type, ty)
    }

    /// `map = map.set(key, value)`, where `target` is `map`, a map of
    /// type `ty` named `name`: the key's value is set in the map itself,
    /// with no copy of it. Gives back whether `value` was this and so has
    /// been written.
    pub fn set_key_in_place(&mut self, target: &str, ty: &Type, name: &str, value: &Expr) -> bool {
        let Type::Map(key, item) = ty else {
            return false;
        };

        let Some([key_argument, value_argument]) = self.method_on_itself(value, name, "set", ty)
        else {
            return false;
        };

        let k = self.value(&key_argument.value, key);

        // `counts = counts.set(k, counts.get(k).unwrap_or(0) + 1)` looks
        // `k` up once: it's found before the new value is worked out, and
        // the `get` reads from that place, as the new value is then written
        // to it. Working the value out can't change the map or the key
        // between, as it holds no `set`. A task's operation looks up again,
        // since another task may change the map while it waits at a port.
        if !self.task
            && self.looks_up_itself(&value_argument.value, name)
            && sets_nothing(&value_argument.value)
        {
            let found = self.map_find(target, &k, key, ty);
            let looked_up = LookedUp {
                map: target.to_string(),
                key: k.clone(),
                spelled: self.spelling(&key_argument.value),
                index: found.index.clone(),
            };

            let before = self.looked_up.replace(looked_up);
            let v = self.value(&value_argument.value, item);
            self.looked_up = before;
            self.map_set_found(target, &k, &v, ty, found);

            return true;
        }

        let v = self.value(&value_argument.value, item);
        self.map_set_in_place(target, &k, &v, ty);

        true
    }

    /// `key`, written out with each name it reads as the C it's held in,
    /// when it's only names, fields and literals and can be skipped: two
    /// keys spelled the same then hold the same value, while nothing sets
    /// a name between.
    fn spelling(&self, key: &Expr) -> Option<String> {
        if !self.can_skip(key) {
            return None;
        }

        self.spelled(key)
    }

    /// `spelling`, without asking `can_skip`.
    fn spelled(&self, key: &Expr) -> Option<String> {
        match &key.kind {
            ExprKind::Int(number) => Some(number.to_string()),
            ExprKind::Float(number) => Some(number.clone()),
            ExprKind::Bool(truth) => Some(truth.to_string()),
            ExprKind::String(text) => Some(format!("{text:?}")),
            ExprKind::Name(name) => Some(match self.lookup(name) {
                Some((c, _)) => format!("({c})"),
                None => format!("[{name}]"),
            }),
            ExprKind::Field(inner, field) => {
                Some(format!("{}.{}", self.spelled(inner)?, field.name))
            }
            _ => None,
        }
    }

    /// Whether `value` reads `name.get(...)` or `name.contains(...)`, a
    /// lookup in the map called `name`, anywhere in it.
    fn looks_up_itself(&self, value: &Expr, name: &str) -> bool {
        let mut found = false;

        each_part(value, &mut |part| {
            let ExprKind::Call(callee, _) = &part.kind else {
                return;
            };

            let ExprKind::Field(receiver, method) = &callee.kind else {
                return;
            };

            let is_method = matches!(self.gen.facts.meaning(part.id), Some(Meaning::Method));
            let is_itself = matches!(&receiver.kind, ExprKind::Name(read) if read == name);

            if is_method && is_itself && matches!(method.name.as_str(), "get" | "contains") {
                found = true;
            }
        });

        found
    }

    /// Sets a key's value in `map`, adding the key when it isn't there. The
    /// program stops when the map is full. The value is written
    /// before the length grows, so a value read from the map itself (its
    /// length) is read as it was.
    fn map_set_in_place(&mut self, map: &str, key: &str, value: &str, ty: &Type) {
        let Type::Map(key_type, _) = ty else {
            return;
        };

        let found = self.map_find(map, key, key_type, ty);
        self.map_set_found(map, key, value, ty, found);
    }

    /// `map_set_in_place`, where `found` says where the key is in `map` or
    /// would go.
    fn map_set_found(&mut self, map: &str, key: &str, value: &str, ty: &Type, found: Found) {
        let capacity = self.gen.sizes.map_capacity(ty);
        let index = found.index.clone();
        let full = self.full_message(ty, capacity, "a map is full");

        // Found, or not found with room left.
        self.line(format!("CROFT_CHECK({index} < {capacity}, {full});"));
        self.line(format!("{map}.values[{index}] = {value};"));

        self.open(format!("if ({index} == {map}.length)"));
        self.line(format!("{map}.keys[{index}] = {key};"));
        self.line(format!("{map}.length++;"));
        self.note_added(map, &found, ty);
        self.close();
    }
}

/// Whether working out `value` can't `set` anything: it holds no block,
/// `if`, `match` or loop that could hold a `set`.
/// Calls are fine, since a function or operation called can only `set` its
/// own names.
pub(super) fn sets_nothing(value: &Expr) -> bool {
    let mut nothing = true;

    each_part(value, &mut |part| {
        if !matches!(
            part.kind,
            ExprKind::Int(_)
                | ExprKind::Float(_)
                | ExprKind::String(_)
                | ExprKind::Bool(_)
                | ExprKind::Name(_)
                | ExprKind::Field(..)
                | ExprKind::Call(..)
                | ExprKind::Record(..)
                | ExprKind::With(..)
                | ExprKind::List(_)
                | ExprKind::Map(_)
                | ExprKind::Interpolated(_)
                | ExprKind::Unary(..)
                | ExprKind::Binary(..)
                | ExprKind::OrElse(..)
                | ExprKind::Try(_)
                | ExprKind::Lambda(..)
        ) {
            nothing = false;
        }
    });

    nothing
}

/// Calls `each` with `value` and every expression inside it, down to the
/// bodies of lambdas but not into blocks, which `sets_nothing` turns down.
fn each_part(value: &Expr, each: &mut dyn FnMut(&Expr)) {
    each(value);

    match &value.kind {
        ExprKind::Field(inner, _) | ExprKind::Unary(_, inner) | ExprKind::Try(inner) => {
            each_part(inner, each)
        }
        ExprKind::Lambda(_, body) => each_part(body, each),
        ExprKind::Call(callee, arguments) => {
            each_part(callee, each);
            arguments
                .iter()
                .for_each(|argument| each_part(&argument.value, each));
        }
        ExprKind::Record(_, fields) => (fields.iter().filter_map(|field| field.value.as_ref()))
            .for_each(|v| each_part(v, each)),
        ExprKind::With(base, fields) => {
            each_part(base, each);
            (fields.iter().filter_map(|field| field.value.as_ref()))
                .for_each(|v| each_part(v, each));
        }
        ExprKind::List(items) => items.iter().for_each(|item| each_part(item, each)),
        ExprKind::Map(entries) => entries.iter().for_each(|(k, v)| {
            each_part(k, each);
            each_part(v, each);
        }),
        ExprKind::Interpolated(parts) => {
            (parts.iter().filter_map(InterpolatedPart::value)).for_each(|v| each_part(v, each))
        }
        ExprKind::Binary(_, left, right) | ExprKind::OrElse(left, right) => {
            each_part(left, each);
            each_part(right, each);
        }
        _ => {}
    }
}
