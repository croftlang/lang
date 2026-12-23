//! Names in a function: C variables, temporaries, and what each Croft name refers to.

use std::collections::HashMap;

use croft_analysis::Type;
use croft_syntax::Span;

use super::{Into, Returns, Writer};
use crate::names::source_place;
use crate::report::StaticDeclared;
use crate::types::bounds::has_bound;
use crate::types::memory::Layout;

/// The most bytes one value takes on the stack on a target whose lengths
/// are 32 bits: a larger one is kept in static storage instead, with no
/// change to the program. It's a sixteenth of the default `stack` of 1 MiB,
/// so the values left on the stack can't add up past it quickly, and few
/// programs have a value this big, so their C doesn't change and their
/// small values still share the stack between functions that never run
/// together. A target with 16-bit lengths keeps every value on the stack,
/// as it always has.
pub(crate) const MOST_ON_STACK: i64 = 64 * 1024;

impl<'g, 'a> Writer<'g, 'a> {
    /// Declares a C variable with a name not used yet in this function.
    pub fn variable(&mut self, base: &str, ty: &Type) -> String {
        let mut name = base.to_string();
        let mut count = 1;

        while !self.names.insert(name.clone()) {
            count += 1;
            name = format!("{base}_{count}");
        }

        let c_type = self.gen.c_type(ty);
        let kept_static = self.declare(&c_type, &name, "", |writer| writer.gen.memory_size(ty));

        // A large map or set is emptied by clearing only the slots its
        // entries fill, so it must always be one: static storage starts
        // empty, and one on the stack is cleared when its function starts.
        if !kept_static && self.gen.holds_large_index(ty) {
            self.cleared_first.push(name.clone());
        }

        self.typed(name, ty)
    }

    /// Declares `name`, a C variable of `c_type` followed by `array`, such
    /// as `[16]` for an array, which takes the bytes `bytes` works out. One
    /// larger than `MOST_ON_STACK` is kept in static storage when the
    /// function may keep values there, and noted for `croft size`.
    /// Gives back whether it's kept in static storage.
    fn declare(
        &mut self,
        c_type: &str,
        name: &str,
        array: &str,
        bytes: impl FnOnce(&Self) -> i64,
    ) -> bool {
        if array.is_empty() {
            self.c_types.insert(name.to_string(), c_type.to_string());
        }

        let function = (self.keeps_static.clone())
            .filter(|_| self.gen.sizes.long_lengths() && bytes(self) > MOST_ON_STACK);

        let Some(function) = function else {
            self.declarations
                .push(format!("    {}{name}{array};", spaced(c_type)));
            return false;
        };

        self.declarations
            .push(format!("    static {}{name}{array};", spaced(c_type)));

        if self.gen.settling.get() {
            return true;
        }

        let mut kept = self.gen.static_values.borrow_mut();
        let found = (kept.iter()).any(|value| value.function == function && value.variable == name);

        if !found {
            kept.push(StaticDeclared {
                function,
                variable: name.to_string(),
                held: Vec::new(),
            });
        }

        true
    }

    /// Notes that the `let` `name`, written at `span`, is held in the C
    /// variable `c`, when that's kept in static storage, so `croft size`
    /// can name it.
    pub(super) fn note_static_let(&self, c: &str, name: &str, span: Span) {
        if !self.is_kept_static(c) {
            return;
        }

        // The file and line, as size hints give them.
        let place = source_place(self.gen.program, span);
        let place = place
            .rsplit_once(':')
            .map_or(place.as_str(), |(line, _)| line);

        self.note_static_holds(c, format!("`{name}` at {place}"));
    }

    /// Whether the C variable `c` is kept in static storage.
    fn is_kept_static(&self, c: &str) -> bool {
        let Some(function) = &self.keeps_static else {
            return false;
        };

        (self.gen.static_values.borrow().iter())
            .any(|value| &value.function == function && value.variable == c)
    }

    /// Notes what the C variable `c` holds, such as `` `counts` at
    /// runs.croft:21 ``, when it's kept in static storage, so `croft size`
    /// can say.
    pub(super) fn note_static_holds(&self, c: &str, holds: String) {
        let Some(function) = &self.keeps_static else {
            return;
        };

        let mut kept = self.gen.static_values.borrow_mut();
        let found =
            (kept.iter_mut()).find(|value| &value.function == function && value.variable == c);

        if let Some(value) = found {
            if !value.held.contains(&holds) {
                value.held.push(holds);
            }
        }
    }

    /// Records that `c`, a C name or place, holds a value of `ty`, when that
    /// has a bounded string in it, and gives back `c`.
    pub fn typed(&mut self, c: String, ty: &Type) -> String {
        if has_bound(ty) {
            self.bounded.insert(c.clone(), ty.clone());
        }

        c
    }

    /// Notes a value of `ty` written to `target`, when that is the result.
    pub fn note_result(&mut self, target: &str, ty: &Type) {
        let Returns::Value(result) = &self.returns else {
            return;
        };

        if target != "(*out)" || self.result_let.is_some() {
            return;
        }

        // What leaves the function is copied out of anything it borrows from.
        let given = self.gen.owned_type(&self.gen.keep_bound(ty, result));

        self.returned = Some(match &self.returned {
            Some(earlier) => self.gen.wider(earlier, &given),
            None => given,
        });
    }

    /// Whether the string a view borrows stays put until the function
    /// returns: a literal, a parameter, a part of one, or a temporary.
    pub fn is_stable(&self, view: &str) -> bool {
        if view.starts_with("croft_string_view_from(\"") || self.views.contains(view) {
            return true;
        }

        if matches!(self.bounded.get(view), Some(Type::Borrowed(_))) {
            return true;
        }

        let Some(inner) = view
            .strip_prefix("CROFT_VIEW(")
            .and_then(|v| v.strip_suffix(')'))
        else {
            return false;
        };

        let root = inner.split(['.', '[']).next().unwrap_or(inner);

        self.stable.contains(root) || matches!(self.bounded.get(inner), Some(Type::Borrowed(_)))
    }

    /// The type of the value `c` holds: `ty` with the bounds of its strings,
    /// when `c` was recorded with them.
    pub fn bounded_type(&self, c: &str, ty: &Type) -> Type {
        match self.bounded.get(c) {
            Some(bounded) => self.gen.keep_bound(bounded, ty),
            None => ty.clone(),
        }
    }

    /// Declares a C variable of a type that is not a Croft type, such as `croft_event`.
    pub fn raw_variable(&mut self, base: &str, c_type: &str) -> String {
        let mut name = base.to_string();
        let mut count = 1;

        while !self.names.insert(name.clone()) {
            count += 1;
            name = format!("{base}_{count}");
        }

        self.declare(c_type, &name, "", |writer| {
            (writer.gen.c_type_layout(c_type)).map_or(0, |layout| layout.size)
        });

        name
    }

    /// A new C array of `length` items of `c_type`, whose name starts with
    /// `base`. `length` is a whole number, so `croft size` can count the
    /// array in the function's stack frame.
    pub fn array_variable(&mut self, base: &str, c_type: &str, length: &str) -> String {
        let mut name = base.to_string();
        let mut count = 1;

        while !self.names.insert(name.clone()) {
            count += 1;
            name = format!("{base}_{count}");
        }

        self.declare(c_type, &name, &format!("[{length}]"), |writer| {
            let item = (writer.gen.c_type_layout(c_type)).unwrap_or(Layout { size: 0, align: 1 });
            let count = length.trim().parse::<i64>().unwrap_or(1);

            Layout::array(item, count).size
        });

        name
    }

    /// A temporary. Options and results start cleared, so a `None` or a
    /// failure never carries an unset value around.
    pub fn temp(&mut self, ty: &Type) -> String {
        self.temp_cleared(ty, true)
    }

    /// A temporary, which starts cleared when `clear` is set and it's an
    /// option or a result.
    fn temp_cleared(&mut self, ty: &Type, clear: bool) -> String {
        let c_type = self.gen.c_type(ty);

        let temp = match self.free.iter().position(|(free, _)| *free == c_type) {
            Some(index) => {
                let (_, name) = self.free.remove(index);
                self.bounded.remove(&name);
                self.fewest.remove(&name);
                self.written_ranges.remove(&name);

                // What it held before, and so the values it could be, are gone.
                if self.ranges.remove(&name).is_some() {
                    self.forget_ranges();
                }

                self.typed(name, ty)
            }
            None => self.variable("t", ty),
        };

        self.stable.insert(temp.clone());
        self.handed.push((c_type, temp.clone()));

        if clear && matches!(ty, Type::Option(_) | Type::Result(..)) {
            self.clear_unset(&temp, ty);
        }

        temp
    }

    /// Clears the slots of `place`, a list, set or map of type `ty` just
    /// filled, past its length: its items, or its keys and values. Copying
    /// the whole of it then reads nothing unset, which gcc warns about once
    /// it can see the copy. One filled to capacity clears nothing, so the
    /// cost is only the room it has left.
    pub fn clear_unused(&mut self, place: &str, ty: &Type) {
        // A large one is only ever copied as far as it's in use.
        if self.gen.copied_in_parts(ty) {
            return;
        }

        let arrays: &[&str] = match ty {
            Type::List(_) | Type::SizedList(..) | Type::Set(_) => &["items"],
            Type::Map(..) => &["keys", "values"],
            _ => return,
        };

        for array in arrays {
            let items = format!("{place}.{array}");

            self.line(format!(
                "croft_clear_unused({items}, sizeof ({items}), sizeof ({items}[0]), {place}.length);"
            ));
        }
    }

    /// Starts `place`, an option or a result of `ty`, as `None` or as a
    /// failure with no error yet. A small one is cleared whole, so it never
    /// carries an unset value around; a large one is only ever copied as far
    /// as it's in use, so only whether it's set, and a result's small error,
    /// are written.
    pub fn clear_unset(&mut self, place: &str, ty: &Type) {
        // A `let` made in the result's value already holds it, so only the
        // rest is cleared.
        let kept = self.kept_value.as_deref() == Some(&format!("{place}.value"));

        match (self.gen.copied_in_parts(ty) || kept, ty) {
            (true, Type::Option(_)) => self.line(format!("{place}.some = 0;")),
            // Its error is small, and cleared so a failure never carries an
            // unset one around.
            (true, _) => {
                self.line(format!("{place}.ok = 0;"));
                self.line(format!(
                    "croft_clear(&{place}.error, sizeof ({place}.error));"
                ));
            }
            (false, _) => self.line(format!("croft_clear(&{place}, sizeof ({place}));")),
        }
    }

    /// Where a value of `ty` is made: straight in `into` when that place has
    /// its C type, or else in a new temporary. Either starts cleared when it
    /// is an option or a result.
    pub fn place_for(&mut self, ty: &Type, into: Into<'_>) -> String {
        self.place_cleared(ty, into, true)
    }

    /// Where a value of `ty` is made, as `place_for` gives it, left as it is
    /// for a call that writes the whole of its result itself.
    pub fn place_to_fill(&mut self, ty: &Type, into: Into<'_>) -> String {
        self.place_cleared(ty, into, false)
    }

    /// Where a value of `ty` is made, cleared first when `clear` is set and
    /// it's an option or a result.
    fn place_cleared(&mut self, ty: &Type, into: Into<'_>, clear: bool) -> String {
        match into {
            Some((target, wanted)) if self.gen.c_type(wanted) == self.gen.c_type(ty) => {
                if clear && matches!(ty, Type::Option(_) | Type::Result(..)) {
                    self.clear_unset(target, ty);
                }

                self.note_result(target, ty);
                target.to_string()
            }
            _ => self.temp_cleared(ty, clear),
        }
    }

    /// Marks where the temporaries handed out from now on begin.
    pub fn temps_mark(&self) -> usize {
        self.handed.len()
    }

    /// Whether `c` is a temporary handed out since `mark`.
    pub fn handed_since(&self, mark: usize, c: &str) -> bool {
        self.handed[mark..].iter().any(|(_, name)| name == c)
    }

    /// Lets the temporaries handed out since `mark` be handed out again: the
    /// code that used them, a branch that has returned or a `match` arm that
    /// has written its value, is done with them.
    pub fn release_since(&mut self, mark: usize) {
        for (c_type, name) in &self.handed[mark..] {
            if !self.free.iter().any(|(_, free)| free == name) {
                self.free.push((c_type.clone(), name.clone()));
            }
        }
    }

    /// Makes a Croft name refer to a C expression in the innermost scope.
    pub fn bind(&mut self, name: &str, c: String, ty: Type) {
        let c = self.typed(c, &ty);

        self.forget_ranges();
        self.scopes
            .last_mut()
            .expect("a scope")
            .insert(name.to_string(), (c, ty));
    }

    /// What a Croft name refers to, from the innermost scope out.
    pub fn lookup(&self, name: &str) -> Option<(String, Type)> {
        self.scopes
            .iter()
            .rev()
            .find_map(|scope| scope.get(name).cloned())
    }

    /// Reserves a C name, such as a parameter's, so no variable reuses it.
    pub fn reserve(&mut self, name: &str) {
        self.names.insert(name.to_string());
    }

    /// Records a C parameter, so an unused one can be marked as such.
    pub fn parameter(&mut self, name: &str) {
        self.reserve(name);
        self.parameters.push(name.to_string());
    }

    /// Starts a new innermost scope.
    pub fn push_scope(&mut self) {
        self.forget_ranges();
        self.scopes.push(HashMap::new());
    }

    /// Ends the innermost scope, and the names it held.
    pub fn pop_scope(&mut self) {
        self.forget_ranges();
        self.scopes.pop();
    }
}

/// `c_type` as a declaration writes it before a name: with a space after
/// it, unless it's a pointer, whose `*` sits against the name.
fn spaced(c_type: &str) -> String {
    match c_type.ends_with('*') {
        true => c_type.to_string(),
        false => format!("{c_type} "),
    }
}
