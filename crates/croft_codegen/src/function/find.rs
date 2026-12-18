//! Finding a key in a map or an item in a set. A small one goes through its
//! keys in order; a large one, with room for more than `INDEXED_ABOVE`
//! entries, looks its key up in a hash index kept beside the entries, which
//! stay in the order they were added.

use croft_analysis::Type;

use super::Writer;
use crate::types::bounds::{is_bytes, is_string};

/// Where a key was looked for: `index`, its place among the entries, or
/// the length when it isn't there, and for a large map or set `slot`, the
/// index slot that holds it or would.
pub(super) struct Found {
    pub index: String,
    pub slot: Option<String>,
}

impl<'g, 'a> Writer<'g, 'a> {
    /// Where `key`, of `key_type`, is among `entries` (`keys` or `items`)
    /// of `place`, a map or set of type `ty`.
    pub(super) fn find_entry(
        &mut self,
        place: &str,
        entries: &str,
        key: &str,
        key_type: &Type,
        ty: &Type,
    ) -> Found {
        let index = self.index_variable();

        let Some(hashed) = self.gen.sizes.index(ty) else {
            let same = self.equal(&format!("{place}.{entries}[{index}]"), key, key_type);

            self.open(format!(
                "for ({index} = 0; {index} < {place}.length; {index}++)"
            ));

            self.open(format!("if ({same})"));
            self.line("break;");
            self.close();
            self.close();

            return Found { index, slot: None };
        };

        let slot = self.raw_variable("slot", "croft_length");
        let hash = self.hash(key, key_type);
        let held = format!("{place}.slots[{slot}]");
        let same = self.equal(&format!("{place}.{entries}[{held} - 1]"), key, key_type);

        self.line(format!("{slot} = CROFT_SLOT({hash}, {});", hashed.shift));

        // Until the slot holding the key, or an empty one: there's always
        // one, since there are more slots than entries.
        self.open(format!("while ({held} != 0 && !{same})"));

        self.line(format!(
            "{slot} = (croft_length) (({slot} + 1) & {}U);",
            hashed.slots - 1
        ));

        self.close();

        // An `if`, not `?:`: zsdcc stops with an internal error on that
        // choice in a function with many of them.
        self.line(format!("{index} = {place}.length;"));
        self.open(format!("if ({held} != 0)"));
        self.line(format!("{index} = (croft_length) ({held} - 1);"));
        self.close();

        Found {
            index,
            slot: Some(slot),
        }
    }

    /// Notes in the index of `place`, a map or set, that its last entry,
    /// just added, is the key `found` looked for.
    pub(super) fn note_added(&mut self, place: &str, found: &Found, ty: &Type) {
        let (Some(slot), Some(index)) = (&found.slot, self.gen.sizes.index(ty)) else {
            return;
        };

        self.line(format!(
            "{place}.slots[{slot}] = ({}) {place}.length;",
            index.entry
        ));
    }

    /// Makes `place`, a list, set or map of `ty`, empty: its length 0, and
    /// for a large map or set every index slot empty too.
    pub fn make_empty(&mut self, place: &str, ty: &Type) {
        // A large one only clears the slots its entries fill: whatever
        // holds it is always a map or set, kept in static storage, which
        // starts empty, or cleared when its function starts.
        if self.gen.sizes.index(ty).is_some() && self.gen.is_large(ty) {
            let name = self.gen.empty_function(&self.gen.canonical(ty));
            self.line(format!("{name}(&{place});"));
            return;
        }

        self.line(format!("{place}.length = 0;"));

        if self.gen.sizes.index(ty).is_some() {
            self.line(format!(
                "croft_clear({place}.slots, sizeof ({place}.slots));"
            ));
        }
    }

    /// Fills the index of `place`, a large map or set of `ty`, again from
    /// the entries it holds, after they were written or moved some other
    /// way. A small one has nothing to fill.
    pub fn fill_index(&mut self, place: &str, ty: &Type) {
        if self.gen.sizes.index(ty).is_none() {
            return;
        }

        let name = self.gen.index_function(ty);
        self.line(format!("{name}(&{place});"));
    }

    /// The hash of `key`, of `ty`, which may be a borrowed string.
    fn hash(&self, key: &str, ty: &Type) -> String {
        if is_string(ty) {
            return format!("croft_string_hash({})", self.view_of(key));
        }

        if is_bytes(ty) {
            return format!("croft_bytes_hash(CROFT_BYTES_VIEW({key}))");
        }

        self.gen.hash_call(key, ty)
    }
}
