//! A `match` on a plain enum or an `Int` whose arms each give back a
//! constant, written as a lookup in a `static const` table of those
//! constants instead of a chain of tests. The table is read at the enum's
//! number, or at the `Int` less the lowest number an arm names. Whole
//! numbers, `Bool`s and plain enum variants are kept in the table
//! themselves, and string literals as pointers to their text, which is
//! kept as every other string literal is.
//!
//! A number no arm names takes the `_` arm's value. An `Int` that may be
//! below or above the numbers the arms name is tested first, and takes the
//! `_` arm's value there. So does an enum whose first or last variants take
//! the `_` arm's value, since the table leaves them out. An enum is always
//! one of its own variants, so a table with an entry for each of them needs
//! no test.
//!
//! When every entry is the same, as when the arms for a run of variants all
//! give back `true` and `_` gives back `false`, there's no table, only the
//! test.
//!
//! A table costs a few bytes to read wherever it's used, so a `match` with
//! only a few arms is smaller as a chain, and so is one whose table would be
//! mostly the `_` arm's value: the rule is at least `FEWEST_ARMS` arms
//! besides `_`, and at most `MOST_ENTRIES_PER_ARM` entries for each of them.

use croft_analysis::symbols::SymbolKind;
use croft_analysis::types::Resolved;
use croft_analysis::{Meaning, Type};
use croft_syntax::ast::{Expr, ExprKind, MatchArm, Pattern};

use super::constraint::one_comparison;
use super::range::{c_number, Span};
use super::Writer;
use crate::names::c_member_name;
use crate::types::bounds::is_string;

/// The fewest arms, besides `_`, a `match` needs to be written as a table.
/// Measured on a match on an enum giving back strings, small and 32-bit
/// whole numbers, `Bool`s and variants: with four arms the table was
/// smaller for every kind on zsdcc, cc65 and m68k gcc, and with three a
/// chain of `Bool`s or small numbers was still smaller on the 68000.
const FEWEST_ARMS: usize = 4;

/// The most entries a table can have for each arm besides `_`, so at most
/// half of it is gaps the `_` arm's value fills. Measured the same way,
/// tables of strings, small numbers and variants with two entries an arm
/// were smaller than the chain on every machine. With four arms, 32-bit
/// numbers grew by 5 bytes on the Z80, and `Bool`s with gaps grew on the
/// 68000, where GCC tests the chain's numbers as bits, but both shrank on
/// the 6502 and `Bool`s shrank on the Z80. Past two entries an arm, 32-bit
/// numbers grew on the Z80 and the 68000.
const MOST_ENTRIES_PER_ARM: i64 = 2;

/// How many entries are written on each line of a table.
const ENTRIES_PER_LINE: usize = 8;

/// The C for a table's entries and the type each one is kept in.
struct Entries {
    /// The C type of each entry, such as `croft_u8` or `const char *`.
    item: String,
    /// The C of each entry, in the order the values were given.
    values: Vec<String>,
    /// Whether each entry is a string's text, set with `croft_string_set`.
    text: bool,
}

impl<'g, 'a> Writer<'g, 'a> {
    /// Writes a `match` on `subject`, of type `subject_type`, into
    /// `result`, of type `ty`, as a lookup in a table, when every arm gives
    /// back a constant and a table is smaller than a chain of tests.
    /// `range` is what's known of the numbers an `Int` subject can be.
    /// Gives back whether it did, and writes nothing when it didn't.
    pub(super) fn match_table(
        &mut self,
        subject: &str,
        subject_type: &Type,
        range: Option<Span>,
        arms: &[MatchArm],
        ty: &Type,
        result: &str,
    ) -> bool {
        let Some(can_be) = self.numbers_matched(subject_type, range) else {
            return false;
        };

        // Each arm's number and value, the first arm for a number winning
        // as in a chain, and the `_` arm's value.
        let mut keyed: Vec<(i64, &Expr)> = Vec::new();
        let mut rest = None;

        for (index, arm) in arms.iter().enumerate() {
            if arm.pattern.path.last().name == "_" {
                if index + 1 != arms.len() {
                    return false;
                }

                rest = Some(&arm.value);
                continue;
            }

            let Some(key) = self.pattern_key(subject_type, &arm.pattern) else {
                return false;
            };

            // An arm for a number the subject can't be never runs.
            let reached = can_be.is_none_or(|can_be| key >= can_be.low && key <= can_be.high);

            if reached && keyed.iter().all(|(earlier, _)| *earlier != key) {
                keyed.push((key, &arm.value));
            }
        }

        if keyed.len() < FEWEST_ARMS {
            return false;
        }

        // The table runs from the lowest number an arm names to the highest.
        let low = keyed.iter().map(|(key, _)| *key).min().unwrap_or(0);
        let high = keyed.iter().map(|(key, _)| *key).max().unwrap_or(0);

        let count = high - low + 1;

        if count > MOST_ENTRIES_PER_ARM * keyed.len() as i64 {
            return false;
        }

        let test_low = can_be.is_none_or(|can_be| can_be.low < low);
        let test_high = can_be.is_none_or(|can_be| can_be.high > high);
        let has_gaps = count > keyed.len() as i64;

        if (test_low || test_high || has_gaps) && rest.is_none() {
            return false;
        }

        // The value for each number from `low` to `high`, then the `_` arm's.
        let mut values: Vec<&Expr> = (low..=high)
            .map(|number| {
                (keyed.iter())
                    .find(|(key, _)| *key == number)
                    .map_or_else(|| rest.expect("a gap has the `_` arm's value"), |(_, v)| *v)
            })
            .collect();

        if let Some(rest) = rest {
            values.push(rest);
        }

        let Some(mut entries) = self.table_entries(&values, ty) else {
            return false;
        };

        // What each arm gives back is known as it would be from the arm.
        for value in keyed.iter().map(|(_, value)| *value).chain(rest) {
            if result == "(*out)" {
                self.see_given_back(value);
            }
        }

        // A string given back is as long as the longest of the literals.
        let made = match entries.text {
            true => {
                let longest = (values.iter())
                    .filter_map(|value| match &value.kind {
                        ExprKind::String(text) => Some(text.len() as i64),
                        _ => None,
                    })
                    .max()
                    .unwrap_or(0);

                self.gen.exact_text_type(longest)
            }
            false => ty.clone(),
        };
        self.note_result(result, &made);

        let fallback = rest.map(|_| entries.values.pop().unwrap_or_default());
        let in_int = can_be.is_some_and(Span::fits_int);
        let ends_fit_int = Span::new(low, high).fits_int();

        // Past the tests, an `Int` is between `low` and `high`, so one
        // whose ends fit an `int` is read as one.
        let at = match (subject_type, ends_fit_int && !in_int) {
            (Type::Int, true) => format!("(int) {subject}"),
            _ => subject.to_string(),
        };
        let index = match low {
            0 => at,
            low if low < 0 => format!("{at} + {}", c_number(-low)),
            low => format!("{at} - {}", c_number(low)),
        };

        let test = self.table_test(
            subject,
            subject_type,
            (low, high),
            (test_low, test_high),
            in_int,
        );

        // A table whose entries are all the same needs only the test.
        let same = entries.values.windows(2).all(|pair| pair[0] == pair[1]);

        let read = match same {
            true => entries.values.first().cloned().unwrap_or_default(),
            false => {
                self.line("{");
                self.depth += 1;
                self.table(&entries);

                format!("croft_table[{index}]")
            }
        };

        match (test, fallback) {
            (Some(test), Some(fallback)) => {
                self.open(format!("if ({test})"));
                self.put(result, &read, entries.text);
                self.close();
                self.open("else");
                self.put(result, &fallback, entries.text);
                self.close();
            }
            _ => self.put(result, &read, entries.text),
        }

        if !same {
            self.close();
        }

        true
    }

    /// The test that `subject`, of type `ty`, is from `low` to `high`, at
    /// the ends `tested` says may be passed, or nothing when neither may.
    /// An `Int` that may not fit an `int` is tested at both ends with one
    /// comparison, as a `Range` is checked.
    fn table_test(
        &self,
        subject: &str,
        ty: &Type,
        (low, high): (i64, i64),
        tested: (bool, bool),
        in_int: bool,
    ) -> Option<String> {
        let value = match (ty, in_int) {
            (Type::Int, true) => format!("((int) {subject})"),
            _ => subject.to_string(),
        };

        match tested {
            (true, true) if *ty == Type::Int && !in_int => Some(one_comparison(subject, low, high)),
            (true, true) => Some(format!(
                "{value} >= {} && {value} <= {}",
                c_number(low),
                c_number(high)
            )),
            (true, false) => Some(format!("{value} >= {}", c_number(low))),
            (false, true) => Some(format!("{value} <= {}", c_number(high))),
            (false, false) => None,
        }
    }

    /// The numbers a subject of `ty` can be, when a table can be read at
    /// them: every variant's number for a plain enum, or what's known of an
    /// `Int`, which may be nothing. Nothing at all for any other type.
    fn numbers_matched(&self, ty: &Type, range: Option<Span>) -> Option<Option<Span>> {
        match ty {
            Type::Int => Some(range),
            Type::Named(owner) if self.is_plain_enum_value(ty, owner) => {
                let count = self.gen.variants(owner).len() as i64;

                (count > 0).then_some(Some(Span::new(0, count - 1)))
            }
            _ => None,
        }
    }

    /// Whether `ty`, named `owner`, is a plain enum held as its number in
    /// C. An error's variants carry no data either, but an error is a
    /// struct in C, so a table can't be read at one or hold one.
    fn is_plain_enum_value(&self, ty: &Type, owner: &Resolved) -> bool {
        owner.kind == SymbolKind::Enum
            && self.gen.is_plain_enum(owner)
            && !self.gen.model.is_error(ty)
    }

    /// The number a pattern on a subject of `ty` matches: the whole number
    /// it names, or the variant's number. Nothing for any other pattern.
    fn pattern_key(&self, ty: &Type, pattern: &Pattern) -> Option<i64> {
        if !pattern.arguments.is_empty() || pattern.fields.is_some() {
            return None;
        }

        match ty {
            Type::Int => pattern.number,
            Type::Named(owner) if pattern.number.is_none() => {
                let name = &pattern.path.last().name;

                (self.gen.variants(owner).iter())
                    .position(|variant| variant.name == *name)
                    .map(|index| index as i64)
            }
            _ => None,
        }
    }

    /// The C for each of `values` as an entry of a table of `ty`, when
    /// each is a constant a table can hold: a whole number worked out when
    /// compiling, `true` or `false`, a plain enum's variant, or a string
    /// literal that fits `ty`.
    fn table_entries(&self, values: &[&Expr], ty: &Type) -> Option<Entries> {
        match ty {
            Type::Int => {
                let numbers: Vec<i64> = values
                    .iter()
                    .map(|value| self.constant(value))
                    .collect::<Option<_>>()?;

                let low = numbers.iter().copied().min()?;
                let high = numbers.iter().copied().max()?;

                Some(Entries {
                    item: narrowest_whole(low, high).to_string(),
                    values: numbers.into_iter().map(c_number).collect(),
                    text: false,
                })
            }
            Type::Bool => Some(Entries {
                item: "croft_bool".to_string(),
                values: values
                    .iter()
                    .map(|value| match value.kind {
                        ExprKind::Bool(flag) => Some((if flag { "1" } else { "0" }).to_string()),
                        _ => None,
                    })
                    .collect::<Option<_>>()?,
                text: false,
            }),
            Type::Named(owner) if self.is_plain_enum_value(ty, owner) => {
                let variants = self.gen.variants(owner);

                let values = values
                    .iter()
                    .map(|value| match self.gen.facts.meaning(value.id) {
                        Some(Meaning::Variant(_, name, None))
                            if matches!(value.kind, ExprKind::Name(_) | ExprKind::Field(..))
                                && variants.iter().any(|variant| variant.name == *name) =>
                        {
                            Some(c_member_name(owner, name))
                        }
                        _ => None,
                    })
                    .collect::<Option<_>>()?;

                Some(Entries {
                    item: self.gen.c_type(ty),
                    values,
                    text: false,
                })
            }
            ty if is_string(ty) => {
                let room = self.gen.bound(ty);

                let values = values
                    .iter()
                    .map(|value| match &value.kind {
                        ExprKind::String(text) if text.len() as i64 <= room => {
                            Some(self.gen.c_text(text))
                        }
                        _ => None,
                    })
                    .collect::<Option<_>>()?;

                Some(Entries {
                    item: "const char *".to_string(),
                    values,
                    text: true,
                })
            }
            _ => None,
        }
    }

    /// Writes the `static const` table of `entries`, called `croft_table`
    /// in the block it starts.
    fn table(&mut self, entries: &Entries) {
        let constant = match entries.text {
            true => format!(
                "static const char *const croft_table[{}] = {{",
                entries.values.len()
            ),
            false => format!(
                "static const {} croft_table[{}] = {{",
                entries.item,
                entries.values.len()
            ),
        };

        self.line(constant);
        self.depth += 1;

        let lines: Vec<&[String]> = entries.values.chunks(ENTRIES_PER_LINE).collect();

        for (index, line) in lines.iter().enumerate() {
            let comma = if index + 1 == lines.len() { "" } else { "," };
            self.line(format!("{}{comma}", line.join(", ")));
        }

        self.depth -= 1;
        self.line("};");
    }

    /// Writes `value`, the C of one entry, into `result`: a string's text
    /// is set with `croft_string_set`, and anything else assigned.
    fn put(&mut self, result: &str, value: &str, text: bool) {
        match text {
            true => self.line(format!("croft_string_set({value}, CROFT_OUT({result}));")),
            false => self.line(format!("{result} = {value};")),
        }
    }
}

/// The narrowest C type that holds every whole number from `low` to
/// `high` on every machine.
fn narrowest_whole(low: i64, high: i64) -> &'static str {
    match (low, high) {
        (0.., ..=255) => "croft_u8",
        (-127.., ..=127) => "croft_i8",
        (0.., ..=65535) => "croft_u16",
        (-32767.., ..=32767) => "croft_i16",
        _ => "croft_int",
    }
}
