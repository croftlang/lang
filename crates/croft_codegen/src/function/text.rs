//! String and `Bytes` fields kept in a `croft_text_N` or `croft_bytes_N` of
//! their own size: read where they are, and written with a check, when checks
//! are on, that they fit. A whole number given to a field kept in a narrower
//! C type is checked against the field's `Range` before it's cut down.

use croft_analysis::types::Resolved;
use croft_analysis::Type;

use super::range::Span;
use super::Writer;
use crate::names::{c_field, c_string};

impl<'g, 'a> Writer<'g, 'a> {
    /// Writes `value`, any string, into the field at `place`. Text that
    /// doesn't fit is cut short, and stops a checked build.
    pub fn store_text(&mut self, place: &str, value: &str, capacity: i64, label: &str) {
        let value = self.view_of(value);

        self.open(format!(
            "if (!croft_string_copy({value}, CROFT_OUT({place})))"
        ));

        let message = c_string(&format!("{label} is longer than {capacity} characters"));

        self.line(format!("CROFT_CHECK(0, {message});"));

        self.close();
    }

    /// Writes `value`, any `Bytes`, into the field at `place`. Values that
    /// don't fit are cut short, and stop a checked build.
    pub fn store_bytes(&mut self, place: &str, value: &str, capacity: i64, label: &str) {
        self.open(format!(
            "if (!croft_bytes_copy(CROFT_BYTES_VIEW({value}), CROFT_BYTES_OUT({place})))"
        ));

        let message = c_string(&format!("{label} holds at most {capacity} bytes"));

        self.line(format!("CROFT_CHECK(0, {message});"));

        self.close();
    }

    /// Writes `value` into field `field` of `owner` at `place`: by
    /// assignment, or through `store_text` or `store_bytes` when it is kept
    /// in its own size.
    pub fn write_field(&mut self, owner: Option<&Resolved>, place: &str, field: &str, value: &str) {
        if let Some((byte, mask)) = owner.and_then(|owner| self.gen.flag_bit(owner, field)) {
            let flags = format!("{place}.croft_flags[{byte}]");

            self.line(format!(
                "{flags} = (croft_u8) ({value} ? ({flags} | {mask}) : ({flags} & ~{mask}));"
            ));

            return;
        }

        let label = format!("{}: {field}", owner.map_or("", |o| o.name.as_str()));
        let target = format!("{place}.{}", c_field(field));

        match owner.and_then(|owner| self.gen.own_size(owner, field)) {
            Some(Type::SizedBytes(capacity)) => {
                self.store_bytes(&target, value, i64::from(capacity), &label);
            }
            // A list is already in the field's size: `value` made it so.
            Some(Type::SizedList(..)) => self.line(format!("{target} = {value};")),
            Some(kept) => self.store_text(&target, value, self.gen.bound(&kept), &label),
            None => {
                self.check_before_narrowing(owner, field, value);
                self.line(format!("{target} = {value};"));
            }
        }
    }

    /// Checks `value`, a whole number given to field `field` of `owner`,
    /// against the `Range` that keeps the field in a narrower C type, when
    /// checks are on, before it's cut down to fit. A value known to be
    /// inside that `Range` isn't checked.
    fn check_before_narrowing(&mut self, owner: Option<&Resolved>, field: &str, value: &str) {
        let Some(owner) = owner else { return };
        let Some(range) = self.gen.field_range(owner, field) else {
            return;
        };

        let known = (value.trim_end_matches('L').parse::<i64>().ok())
            .map(|number| Span::new(number, number))
            .or_else(|| self.ranges.get(value).copied());

        if known.is_some_and(|known| known.low >= range.low && known.high <= range.high) {
            return;
        }

        let Some(check) = self.gen.narrow_field_check(owner, field) else {
            return;
        };

        self.checked_call(&format!("{check}({value});"));
    }

    /// Reads field `field` of `owner` at `place`.
    pub fn read_field(&mut self, owner: Option<&Resolved>, place: &str, field: &str) -> String {
        if let Some((byte, mask)) = owner.and_then(|owner| self.gen.flag_bit(owner, field)) {
            return format!("(({place}.croft_flags[{byte}] & {mask}) != 0)");
        }

        let place = format!("{place}.{}", c_field(field));

        match owner.and_then(|owner| self.gen.own_size(owner, field)) {
            Some(kept) => self.typed(place, &kept),
            None => place,
        }
    }
}
