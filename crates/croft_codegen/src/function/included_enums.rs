//! A value of an included enum becoming the enum that includes it. Each enum
//! numbers its variants its own way, own variants first, so `Low.A` is 0 in
//! `Low` and 1 in `enum Tile { include Low, X }`, and the number is
//! translated where one becomes the other. In an enum of errors each of its
//! variants is an error with a code of its own. Errors all share one
//! numbering, so a value that's already an error is never translated.

use croft_analysis::symbols::SymbolKind;
use croft_analysis::types::Resolved;
use croft_analysis::{Type, VariantInfo};
use croft_syntax::ast::Expr;

use super::Writer;
use crate::names::{c_field, c_member_name, c_name, error_code};

impl<'g, 'a> Writer<'g, 'a> {
    /// `c`, a value of the enum `from`, as a value of the enum `to` that
    /// includes it. `None` when the two aren't different enums with their
    /// own numbering, which need nothing done.
    pub(super) fn translated_enum(&mut self, c: &str, from: &Type, to: &Type) -> Option<String> {
        let (from, to) = self.translated_pair(from, to)?;

        let from_variants = self.gen.variants(&from);
        let to_variants = self.gen.variants(&to);

        // Where each of `from`'s variants is in `to`, in `from`'s order.
        let places: Vec<usize> = (from_variants.iter())
            .map(|variant| place_in(&to_variants, variant))
            .collect::<Option<_>>()?;

        if self.gen.model.is_error(&Type::Named(to.clone())) {
            let variants = (&from_variants[..], &to_variants[..]);
            return Some(self.as_error(c, (&from, &to), variants, &places));
        }

        // Both enums' tags are named, so their `#define`s are written.
        self.gen.c_type(&Type::Named(from.clone()));
        self.gen.c_type(&Type::Named(to.clone()));

        let from_plain = self.gen.is_plain_enum(&from);

        // A variant written out, such as `Low.A`, is `to`'s name for it.
        let written = (from_variants.iter())
            .position(|variant| from_plain && c == c_member_name(&from, &variant.name));

        let source = match written {
            Some(_) => c.to_string(),
            None => self.read_once(c, &Type::Named(from.clone())),
        };

        let tag = match from_plain {
            true => source.clone(),
            false => format!("{source}.tag"),
        };

        let number = match written {
            Some(index) => c_member_name(&to, &to_variants[places[index]].name),
            None => translated_number(&tag, (&from, &to), &from_variants, &to_variants, &places),
        };

        if self.gen.is_plain_enum(&to) {
            return Some(number);
        }

        let temp = self.temp(&Type::Named(to.clone()));
        self.line(format!("{temp}.tag = {number};"));

        if from_plain {
            return Some(temp);
        }

        // Each variant's fields are the same types in both, in their own unions.
        for (variant, place) in from_variants.iter().zip(&places) {
            if variant.fields.is_empty() {
                continue;
            }

            let to_variant = &to_variants[*place];

            self.open(format!(
                "if ({tag} == {})",
                c_member_name(&from, &variant.name)
            ));

            for (field, ty) in &variant.fields {
                let target = format!("{temp}.as.{}.{}", c_field(&to_variant.name), c_field(field));
                let value = format!("{source}.as.{}.{}", c_field(&variant.name), c_field(field));
                self.copy_whole(&target, &value, ty);
            }

            self.close();
        }

        Some(temp)
    }

    /// `c`, a value of the enum `from`, as a value of an enum of errors that
    /// includes it, such as `enum Trouble { include Low, include Locked }`:
    /// each of `from`'s variants is an error of its own there, such as
    /// `Trouble.A`, with its fields.
    fn as_error(
        &mut self,
        c: &str,
        (from, to): (&Resolved, &Resolved),
        (from_variants, to_variants): (&[VariantInfo], &[VariantInfo]),
        places: &[usize],
    ) -> String {
        let errors: Vec<Resolved> = (places.iter())
            .map(|place| self.gen.own_error(to, &to_variants[*place]))
            .collect();

        let temp = self.temp(&Type::Errors(Vec::new()));
        let from_plain = self.gen.is_plain_enum(from);

        // A variant written out, such as `Low.A`, is its error's code.
        let written = (from_variants.iter())
            .position(|variant| from_plain && c == c_member_name(from, &variant.name));

        if let Some(index) = written {
            self.line(format!("{temp}.code = {};", error_code(&errors[index])));
            return temp;
        }

        // The tags are read, so `from`'s `#define`s are written.
        self.gen.c_type(&Type::Named(from.clone()));

        let source = self.read_once(c, &Type::Named(from.clone()));

        let tag = match from_plain {
            true => source.clone(),
            false => format!("{source}.tag"),
        };

        let code = match errors.split_last() {
            Some((last, others)) => {
                let picks: String = (others.iter().zip(from_variants))
                    .map(|(error, variant)| {
                        let tag_name = c_member_name(from, &variant.name);
                        format!("{tag} == {tag_name} ? {} : ", error_code(error))
                    })
                    .collect();

                format!("({picks}{})", error_code(last))
            }
            None => "0".to_string(),
        };

        self.line(format!("{temp}.code = {code};"));

        for ((variant, place), error) in from_variants.iter().zip(places).zip(&errors) {
            if variant.fields.is_empty() {
                continue;
            }

            self.open(format!(
                "if ({tag} == {})",
                c_member_name(from, &variant.name)
            ));

            let kept = &to_variants[*place].fields;

            for ((field, ty), (_, kept_type)) in variant.fields.iter().zip(kept) {
                let target = format!("{temp}.fields.{}.{}", c_name(error), c_field(field));
                let value = format!("{source}.as.{}.{}", c_field(&variant.name), c_field(field));
                self.copy_into(&target, &value, ty, kept_type);
            }

            self.close();
        }

        temp
    }

    /// The type `==` compares in when its left side is of type `left`: the
    /// right side's enum when it includes `left`'s, and otherwise `left`.
    pub(super) fn compared_enum(&self, left: Type, right: &Expr) -> Type {
        let right = self.type_of(right, None);

        let Some((from, to)) = self.translated_pair(&left, &right) else {
            return left;
        };

        let to_variants = self.gen.variants(&to);
        let includes = (self.gen.variants(&from).iter())
            .all(|variant| place_in(&to_variants, variant).is_some());

        match includes {
            true => right,
            false => left,
        }
    }

    /// The enums `from` and `to` when a value of `from` is translated to
    /// become a `to`: two different enums, `from` not one of errors.
    fn translated_pair(&self, from: &Type, to: &Type) -> Option<(Resolved, Resolved)> {
        let from = from.named(&[SymbolKind::Enum])?;
        let to = to.named(&[SymbolKind::Enum])?;

        if from == to || self.gen.model.is_error(&Type::Named(from.clone())) {
            return None;
        }

        Some((from.clone(), to.clone()))
    }

    /// `c`, or a temporary holding it when it's more than a name or a place
    /// in one, so it can be read more than once.
    fn read_once(&mut self, c: &str, ty: &Type) -> String {
        if is_place(c) {
            return c.to_string();
        }

        let temp = self.temp(ty);
        self.line(format!("{temp} = {c};"));
        temp
    }
}

/// Whether `c` is a C name or a place in one, such as `(*out).tile` or
/// `items[2]`, with no call or arithmetic in it, so it can be read twice.
fn is_place(c: &str) -> bool {
    let allowed = (c.chars()).all(|ch| ch.is_ascii_alphanumeric() || "_.[]()*".contains(ch));
    let calls = (c.char_indices()).any(|(at, ch)| {
        ch == '('
            && c[..at]
                .chars()
                .last()
                .is_some_and(|before| before.is_ascii_alphanumeric())
    });

    allowed && !calls
}

/// Where `variant` of an included enum is in the variants of the enum that
/// includes it: the one declared in the same place with the same name.
fn place_in(variants: &[VariantInfo], variant: &VariantInfo) -> Option<usize> {
    (variants.iter()).position(|v| v.name == variant.name && v.declared_in == variant.declared_in)
}

/// The number in `to` for `tag`, a number in `from`. When `from`'s variants
/// sit together in `to`, in the same order, it's `tag` moved along by where
/// they start, and otherwise each is picked out.
fn translated_number(
    tag: &str,
    (from, to): (&Resolved, &Resolved),
    from_variants: &[VariantInfo],
    to_variants: &[VariantInfo],
    places: &[usize],
) -> String {
    let start = places.first().copied().unwrap_or(0);
    let together = (places.iter().enumerate()).all(|(index, place)| *place == start + index);

    if together && start == 0 {
        return tag.to_string();
    }

    if together {
        return format!("((croft_u8) ({tag} + {start}))");
    }

    let Some((last, others)) = places.split_last() else {
        return tag.to_string();
    };

    let picks: String = (others.iter().zip(from_variants))
        .map(|(place, variant)| {
            format!(
                "{tag} == {} ? {} : ",
                c_member_name(from, &variant.name),
                c_member_name(to, &to_variants[*place].name)
            )
        })
        .collect();

    format!("({picks}{})", c_member_name(to, &to_variants[*last].name))
}
