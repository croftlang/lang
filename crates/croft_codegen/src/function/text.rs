//! String and `Bytes` fields kept in a `croft_text_N` or `croft_bytes_N` of
//! their own size: read where they are, and written with a check, when checks
//! are on, that they fit. A whole number given to a field kept in a narrower
//! C type is checked against the field's `Range` before it's cut down. Strings
//! and `Bytes` added to in place are written the same way.

use croft_analysis::types::Resolved;
use croft_analysis::{Meaning, Type};
use croft_syntax::ast::{BinaryOp, Expr, ExprKind};

use super::builtin::is_place;
use super::range::{narrowed, Span};
use super::{usage, Writer};
use crate::names::c_field;
use crate::types::bounds::{is_bytes, is_string};
use crate::types::fields::is_text_or_bytes;

impl<'g, 'a> Writer<'g, 'a> {
    /// Writes `value`, any string, into the field at `place`. Text that
    /// doesn't fit is cut short, and stops the program.
    pub fn store_text(&mut self, place: &str, value: &str, capacity: i64, label: &str) {
        let value = self.view_of(value);

        self.open(format!(
            "if (!croft_string_copy({value}, CROFT_OUT({place})))"
        ));

        let longer = croft_analysis::naming::counted(capacity, "character");
        let message = self.gen.c_text(&format!("{label} is longer than {longer}"));

        self.line(format!("CROFT_CHECK(0, {message});"));

        self.close();
    }

    /// `text = text + a + b` on a string or `Bytes`: `a`, then `b`,
    /// written straight onto the end of `target`, the place `text` is kept
    /// in, rather than joined into a new value and copied back. `bytes =
    /// bytes.add(byte)` writes its byte onto the end the same way. `ty` is
    /// the type of `text`. Gives `false`, writing nothing, when `value` doesn't start with
    /// `text +` or `bytes.add(`, or when a later part reads `text`, which
    /// must see it as it was.
    pub fn join_in_place(&mut self, target: &str, ty: &Type, name: &str, value: &Expr) -> bool {
        let mut added = Vec::new();
        let mut first = value;

        // The byte `bytes.add(byte)` adds, when that's the value.
        let byte = self.added_byte(value);

        match byte {
            Some((receiver, _)) => first = receiver,
            None => {
                while let ExprKind::Binary(BinaryOp::Add, left, right) = &first.kind {
                    added.push(&**right);
                    first = left;
                }
            }
        }

        let is_target = matches!(&first.kind, ExprKind::Name(read) if read == name);
        let first_type = self.type_of(first, None);
        let bytes = is_bytes(&first_type);

        if !is_target || (added.is_empty() && byte.is_none()) || !(bytes || is_string(&first_type))
        {
            return false;
        }

        if byte.is_some() && !bytes {
            return false;
        }

        if added.iter().any(|part| usage::uses(part, name)) {
            return false;
        }

        // A value kept as a view of another can't be added to.
        if self.views.contains(target) || matches!(ty, Type::Borrowed(_)) {
            return false;
        }

        // Too long for its room says what copying it there would say, naming
        // a `let` kept in the size its `Length` gives it.
        let to = self.bounded_type(target, ty);
        let room = self.gen.bound(&to);

        let plain = match bytes {
            true => format!("bytes hold at most {room}"),
            false => format!(
                "text is longer than {}",
                croft_analysis::naming::counted(room, "character")
            ),
        };

        let message = self.too_long_message(target, &first_type, &to, &plain);

        // The byte is checked before it's written, as `croft_bytes_add`
        // checks it, then the room.
        if let Some((_, added)) = byte {
            let value = self.byte_value(added);
            let kept = self.raw_variable("byte", "unsigned char");

            self.line(format!("{kept} = {value};"));
            self.line(format!("CROFT_CHECK({target}.length < {room}, {message});"));
            self.line(format!("{target}.items[{target}.length] = {kept};"));
            self.line(format!("{target}.length++;"));

            return true;
        }

        for part in added.into_iter().rev() {
            let append = match bytes {
                true => {
                    let part = self.bytes_view(part);
                    format!("croft_bytes_append({part}, CROFT_BYTES_OUT({target}))")
                }
                false => {
                    self.append_text(target, part, &message);
                    continue;
                }
            };

            self.open(format!("if (!{append})"));
            self.line(format!("CROFT_CHECK(0, {message});"));
            self.close();
        }

        true
    }

    /// `bytes.add(byte)`'s `bytes` and `byte`, when `value` is that call.
    fn added_byte<'e>(&self, value: &'e Expr) -> Option<(&'e Expr, &'e Expr)> {
        let ExprKind::Call(callee, arguments) = &value.kind else {
            return None;
        };

        let ExprKind::Field(receiver, method) = &callee.kind else {
            return None;
        };

        let [argument] = arguments.as_slice() else {
            return None;
        };

        let is_method = matches!(self.gen.facts.meaning(value.id), Some(Meaning::Method));

        if !is_method || method.name != "add" {
            return None;
        }

        Some((receiver, &argument.value))
    }

    /// Writes `part`, a string, onto the end of `target`, stopping a checked
    /// build with `message` when it doesn't fit. A part that holds at most
    /// one character, such as `"a"` or a `String & Length(1, 1)` field,
    /// is written straight in while there's room, without a call into the
    /// runtime: fasta adds each letter of its lines that way. Anything else,
    /// a full `target`, or any part on z88dk (`CROFT_HAS_ROOM` in croft.h),
    /// goes through `croft_string_append` as before.
    fn append_text(&mut self, target: &str, part: &Expr, message: &str) {
        let (view, bounded) = self.bounded_view(part);
        let append = format!("!croft_string_append({view}, CROFT_OUT({target}))");

        // The string the view reads, or the view itself, kept in a variable:
        // either has a `length` and `text`.
        let c = (view
            .strip_prefix("CROFT_VIEW(")
            .and_then(|inner| inner.strip_suffix(')')))
        .unwrap_or(&view)
        .to_string();

        let letter = match &part.kind {
            ExprKind::String(text) if text.len() == 1 => {
                Some((String::new(), format!("{}[0]", self.gen.c_text(text))))
            }
            _ if self.gen.bound(&bounded) == 1 && is_place(&c) => {
                Some((format!(" && {c}.length == 1"), format!("{c}.text[0]")))
            }
            _ => None,
        };

        let Some((one, letter)) = letter else {
            self.open(format!("if ({append})"));
            self.line(format!("CROFT_CHECK(0, {message});"));
            self.close();

            return;
        };

        self.open(format!("if (CROFT_HAS_ROOM({target}){one})"));
        self.line(format!("{target}.text[{target}.length++] = {letter};"));
        self.close();

        self.open(format!("else if ({append})"));
        self.line(format!("CROFT_CHECK(0, {message});"));
        self.close();
    }

    /// Writes `value`, any `Bytes`, into the field at `place`. Values that
    /// don't fit are cut short, and stop the program.
    pub fn store_bytes(&mut self, place: &str, value: &str, capacity: i64, label: &str) {
        self.open(format!(
            "if (!croft_bytes_copy(CROFT_BYTES_VIEW({value}), CROFT_BYTES_OUT({place})))"
        ));

        let most = croft_analysis::naming::counted(capacity, "byte");
        let message = self.gen.c_text(&format!("{label} holds at most {most}"));

        self.line(format!("CROFT_CHECK(0, {message});"));

        self.close();
    }

    /// Writes `value` into field `field` of `owner` at `place`: by
    /// assignment, or through `store_text` or `store_bytes` when it is kept
    /// in its own size. `given` is the expression written for the field,
    /// when there's one, whose values, when they're known, may show that
    /// it needs no check to fit the field.
    pub fn write_given_field(
        &mut self,
        owner: Option<&Resolved>,
        place: &str,
        field: &str,
        value: &str,
        given: Option<&Expr>,
    ) {
        if let Some((byte, mask)) = owner.and_then(|owner| self.gen.flag_bit(owner, field)) {
            let flags = format!("{place}.croft_flags[{byte}]");

            self.line(format!(
                "{flags} = (croft_u8) ({value} ? ({flags} | {mask}) : ({flags} & ~{mask}));"
            ));

            return;
        }

        let label = format!("{}: {field}", owner.map_or("", |o| o.name.as_str()));
        let target = format!("{place}.{}", c_field(field));

        // A large value given to a field is copied into it.
        if let Some(owner) = owner {
            let kept = (self.gen.own_size(owner, field)).or_else(|| {
                (self.field_types(owner).into_iter())
                    .find(|(name, _)| name == field)
                    .map(|(_, ty)| ty)
            });

            // What `value` holds, when that's known: a string's size, or a
            // name's type.
            let is_temporary = self.handed.iter().any(|(_, temp)| temp == value);

            let from = kept
                .as_ref()
                .and_then(|kept| match self.bounded.get(value) {
                    Some(bounded) => Some(bounded.clone()),
                    None if is_temporary || self.name_of(value).is_some() => Some(kept.clone()),
                    None => None,
                });

            if let (Some(kept), Some(from)) = (kept, from) {
                let advice = self.copy_advice.clone().unwrap_or_else(|| {
                    format!(
                        "A `{owner}` holds its own `{field}`. Make the value right where \
                         the `{owner}` is made, or give it a smaller `Length`",
                        owner = owner.name
                    )
                });

                self.advising(None, advice, |writer| writer.note_copy(value, &from, &kept));
            }
        }

        match owner.and_then(|owner| self.gen.own_size(owner, field)) {
            Some(Type::SizedBytes(capacity)) => {
                self.store_bytes(&target, value, i64::from(capacity), &label);
            }
            // A list, map, set, option or result is already in the field's
            // size: `value` made it so.
            Some(kept) if !is_text_or_bytes(&kept) => self.line(format!("{target} = {value};")),
            Some(kept) => self.store_text(&target, value, self.gen.bound(&kept), &label),
            None => {
                let known = given.and_then(|given| self.range_of(given));
                self.check_before_narrowing(owner, field, value, known);

                // A whole number kept in a narrower C type is cast to it. An
                // answer picked with `?:` goes through a local first when
                // the field is reached through a pointer: cc65 with `-Cl`
                // reads a narrow parameter from the wrong place on its
                // stack when it stores such an answer straight there
                // (croftlang/lang#433).
                let kept = owner.and_then(|owner| self.gen.narrow_field_type(owner, field));
                let value = match kept {
                    Some(c_type) if chooses(value) && is_through_pointer(&target) => {
                        let chosen = self.raw_variable("chosen", &c_type);
                        self.line(format!("{chosen} = {};", narrowed(value, &c_type)));
                        chosen
                    }
                    Some(c_type) => narrowed(value, &c_type),
                    None => value.to_string(),
                };

                self.line(format!("{target} = {value};"));
            }
        }
    }

    /// Checks `value`, a whole number given to field `field` of `owner`,
    /// against the `Range` that keeps the field in a narrower C type, before
    /// it's cut down to fit. A value known to be inside that `Range`, from
    /// `known`, what's known of the expression it was worked out from, isn't
    /// checked.
    fn check_before_narrowing(
        &mut self,
        owner: Option<&Resolved>,
        field: &str,
        value: &str,
        known: Option<Span>,
    ) {
        let Some(owner) = owner else { return };
        let Some(range) = self.gen.field_range(owner, field) else {
            return;
        };

        let known = known
            .or_else(|| {
                value
                    .trim_end_matches('L')
                    .parse::<i64>()
                    .ok()
                    .map(|n| Span::new(n, n))
            })
            .or_else(|| self.ranges.get(value).copied());

        if known.is_some_and(|known| known.low >= range.low && known.high <= range.high) {
            return;
        }

        let Some(check) = self.gen.narrow_field_check(owner, field) else {
            return;
        };

        self.line(format!("{check}({value});"));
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

/// The macros in `croft.h` that pick their answer with C's `?:`.
const CHOOSING_MACROS: [&str; 5] = [
    "CROFT_MIN(",
    "CROFT_MAX(",
    "CROFT_CLAMP(",
    "CROFT_ABS(",
    "CROFT_SIGN(",
];

/// Whether `c` picks its answer with C's `?:`, written out or through one
/// of `CHOOSING_MACROS`.
fn chooses(c: &str) -> bool {
    c.contains('?') || CHOOSING_MACROS.iter().any(|name| c.contains(name))
}

/// Whether writing to `place`, such as `(*out).count`, goes through a
/// pointer.
fn is_through_pointer(place: &str) -> bool {
    place.contains("(*") || place.contains("->")
}
