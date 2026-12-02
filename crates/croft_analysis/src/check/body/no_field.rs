//! The message for a field a type doesn't have. An enum or error set whose
//! variants have it can be any of them, so it says to `match` first.

use super::BodyChecker;
use crate::check::variant::Variant;
use crate::types::Type;

/// Whether a missing field was read with `.` or changed with `with`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum FieldUse {
    Read,
    Change,
}

impl<'c, 'a> BodyChecker<'c, 'a> {
    /// Why `ty` has no field `field`, and what to do instead when one of its
    /// variants has it: `match` on it first, and read the field in an arm.
    pub(super) fn no_field(&self, ty: &Type, field: &str, used: FieldUse) -> String {
        let plain = format!("`{ty}` has no field `{field}`");

        let variants = self.variants_of_type(ty);

        let Some(variant) =
            (variants.iter()).find(|variant| variant.fields.iter().any(|f| f.name.name == field))
        else {
            return plain;
        };

        let names: Vec<&str> = (variant.fields.iter())
            .map(|f| f.name.name.as_str())
            .collect();

        let pattern = format!("{}({})", variant.name, names.join(", "));

        let kind = if self.is_error_type(ty) {
            "errors"
        } else {
            "variants"
        };

        let reason =
            format!("`{ty}` can be any of its {kind}, so `{field}` isn't known to be there");

        if used == FieldUse::Read {
            return format!(
                "{reason}; `match` on it first and read `{field}` in an arm, such as `{pattern} -> {field}`"
            );
        }

        let made = made_again(variant, &names);

        format!("{reason}; `match` on it first and make it again in an arm, such as `{pattern} -> {made}`")
    }

    /// The variants a value of `ty` can be: an enum's or error set's, or
    /// those of each error a `Result` can fail with.
    fn variants_of_type(&self, ty: &Type) -> Vec<Variant<'a>> {
        match ty {
            Type::Named(named) => self.checker.variants_of(named),
            Type::Errors(errors) => (errors.iter())
                .flat_map(|error| self.variants_of_type(error))
                .collect(),
            _ => Vec::new(),
        }
    }

    /// Whether a value of `ty` is an error.
    fn is_error_type(&self, ty: &Type) -> bool {
        match ty {
            Type::Named(named) => self.checker.is_error_type(named),
            Type::Errors(_) => true,
            _ => false,
        }
    }
}

/// A variant made again from the names its pattern binds: an error as a
/// record, `Room.EnemyMissing { enemy, at }`, and an enum's own variant as a
/// call, `Treasure.Coins(count: count)`.
fn made_again(variant: &Variant, names: &[&str]) -> String {
    if let Some(error) = &variant.error {
        return format!("{} {{ {} }}", error.name, names.join(", "));
    }

    let arguments: Vec<String> = names.iter().map(|name| format!("{name}: {name}")).collect();

    format!(
        "{}.{}({})",
        variant.declared_in.name,
        variant.name,
        arguments.join(", ")
    )
}
