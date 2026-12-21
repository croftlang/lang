//! Sets in C: a length and the items, as many as the longest `Length`
//! constraint on that type of set allows, kept in the order they were added.
//! Like a map's keys, finding an item in a small set goes through them in
//! order, which is quick for the small sets a program keeps and needs no
//! hashing on an 8-bit machine; a large one also keeps a hash index (see
//! `find.rs`).

use croft_analysis::Type;
use croft_syntax::ast::{Argument, Expr};

use super::find::Found;
use super::sought::Sought;
use super::Writer;

impl<'g, 'a> Writer<'g, 'a> {
    /// `[1, 2, 3]` where a set is wanted: a set holding these items, each once.
    pub fn set_literal(&mut self, items: &[Expr], ty: &Type) -> String {
        let Type::Set(item) = ty else {
            return "0".to_string();
        };

        let set = self.temp(ty);
        self.make_empty(&set, ty);

        for value in items {
            let added = self.value(value, item);
            self.set_add_in_place(&set, &added, ty);
        }

        self.clear_unused(&set, ty);

        set
    }

    /// A method of `set`, a set of `item`.
    pub fn set_method(
        &mut self,
        set: &str,
        item: &Type,
        name: &str,
        arguments: &[Argument],
    ) -> String {
        let set_type = Type::set(item.clone());

        // Looking for an item never copies it into an item's size: one
        // that doesn't fit isn't there.
        if name == "contains" || name == "remove" {
            let sought = self.sought(arguments, item);
            return self.set_search(set, item, name, &sought);
        }

        let given = match arguments.first() {
            Some(argument) => self.value(&argument.value, item),
            None => "0".to_string(),
        };

        match name {
            "add" => {
                let copy = self.temp(&set_type);
                self.copy_whole(&copy, set, &set_type);
                self.set_add_in_place(&copy, &given, &set_type);
                self.typed(copy, &set_type)
            }
            _ => "0".to_string(),
        }
    }

    /// `set.contains(x)` or `set.remove(x)`, on `set`, a set of `item`,
    /// where `sought` is `x`.
    fn set_search(&mut self, set: &str, item: &Type, name: &str, sought: &Sought) -> String {
        let set_type = Type::set(item.clone());

        match name {
            "contains" => {
                let given = self.start_search(sought);
                let index = self.set_find(set, &given, item, &set_type).index;
                self.end_search(sought, Some(format!("{index} = {set}.length;")));
                format!("({index} < {set}.length)")
            }
            _ => {
                let copy = self.temp(&set_type);
                self.copy_whole(&copy, set, &set_type);

                // The items after it move down one place, so the rest keep
                // their order.
                let given = self.start_search(sought);
                let index = self.set_find(&copy, &given, item, &set_type).index;
                self.open(format!("if ({index} < {copy}.length)"));
                self.line(format!("{copy}.length--;"));

                self.open(format!("for (; {index} < {copy}.length; {index}++)"));

                self.line(format!(
                    "{copy}.items[{index}] = {copy}.items[{index} + 1];"
                ));

                self.close();
                self.fill_index(&copy, &set_type);
                self.close();
                self.end_search(sought, None);

                self.typed(copy, &set_type)
            }
        }
    }

    /// `set.items()`: the set's items as a list, in the order they were
    /// added, with room for every one of them even when a `Length` on
    /// another list of the same items holds fewer.
    pub fn set_items(&mut self, set: &str, set_type: &Type, item: &Type) -> String {
        let items = self.gen.sizes.set_capacity(set_type);
        let list_type = self.gen.list_with_room(item.clone(), items);
        let list = self.temp(&list_type);
        let index = self.index_variable();

        self.line(format!("{list}.length = {set}.length;"));

        self.open(format!(
            "for ({index} = 0; {index} < {set}.length; {index}++)"
        ));

        self.line(format!("{list}.items[{index}] = {set}.items[{index}];"));
        self.close();
        self.clear_unused(&list, &list_type);

        list
    }

    /// `items = items.add(item)`, where `target` is `items`, a set of
    /// type `ty` named `name`: the item is added to the set itself, with no
    /// copy of it. Gives back whether `value` was this and so has been
    /// written.
    pub fn add_item_in_place(&mut self, target: &str, ty: &Type, name: &str, value: &Expr) -> bool {
        let Type::Set(item) = ty else {
            return false;
        };

        let Some([argument]) = self.method_on_itself(value, name, "add", ty) else {
            return false;
        };

        let added = self.value(&argument.value, item);
        self.set_add_in_place(target, &added, ty);

        true
    }

    /// Where `item` is in `set`, a set of `ty`, or its length when it isn't
    /// there.
    fn set_find(&mut self, set: &str, item: &str, item_type: &Type, ty: &Type) -> Found {
        self.find_entry(set, "items", item, item_type, ty)
    }

    /// Adds `item` to the end of `set` when it isn't there already. A checked
    /// build stops when the set is full.
    fn set_add_in_place(&mut self, set: &str, item: &str, ty: &Type) {
        let Type::Set(item_type) = ty else {
            return;
        };

        let capacity = self.gen.sizes.set_capacity(ty);
        let found = self.set_find(set, item, item_type, ty);
        let index = found.index.clone();
        let full = self.full_message(ty, capacity, "a set is full");

        self.line(format!(
            "CROFT_CHECK({index} < {set}.length || {set}.length < {capacity}, {full});"
        ));

        self.open(format!("if ({index} == {set}.length)"));

        self.line(format!("{set}.items[{index}] = {item};"));
        self.line(format!("{set}.length++;"));
        self.note_added(set, &found, ty);
        self.close();
    }
}
