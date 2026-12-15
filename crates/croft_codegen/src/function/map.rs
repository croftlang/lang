//! Maps in C: a length, and keys and values side by side in the order the
//! keys were added, as many as the longest `Length` constraint on that type
//! of map allows. A small map's
//! lookups go through the keys in order, which is quick for the small maps a
//! domain keeps and needs no hashing on an 8-bit machine; a large one also
//! keeps a hash index (see `find.rs`).

use croft_analysis::Type;
use croft_syntax::ast::{Argument, Expr};

use super::find::Found;
use super::Writer;

impl<'g, 'a> Writer<'g, 'a> {
    /// `["CNHKG": 4]`: a map holding these entries.
    pub fn map_literal(&mut self, entries: &[(Expr, Expr)], ty: &Type) -> String {
        let Type::Map(key, value) = ty else {
            return "0".to_string();
        };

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

        let k = argument(self, 0, key);

        match name {
            "get" | "contains" => {
                let index = self.map_find(map, &k, key, &map_type).index;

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

    /// `set map = map.set(key, value)`, where `target` is `map`, a map of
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
        let v = self.value(&value_argument.value, item);
        self.map_set_in_place(target, &k, &v, ty);

        true
    }

    /// Sets a key's value in `map`, adding the key when it isn't there. A
    /// checked build stops when the map is full. The value is written
    /// before the length grows, so a value read from the map itself (its
    /// length) is read as it was.
    fn map_set_in_place(&mut self, map: &str, key: &str, value: &str, ty: &Type) {
        let Type::Map(key_type, _) = ty else {
            return;
        };

        let capacity = self.gen.sizes.map_capacity(ty);
        let found = self.map_find(map, key, key_type, ty);
        let index = found.index.clone();
        let full = self.full_message(ty, capacity, "a map is full");

        // Found, or not found with room left.
        self.line(format!("CROFT_CHECK({index} < {capacity}, {full});"));
        self.open(format!("if ({index} < {capacity})"));
        self.line(format!("{map}.values[{index}] = {value};"));

        self.open(format!("if ({index} == {map}.length)"));
        self.line(format!("{map}.keys[{index}] = {key};"));
        self.line(format!("{map}.length++;"));
        self.note_added(map, &found, ty);
        self.close();

        self.close();
    }
}
