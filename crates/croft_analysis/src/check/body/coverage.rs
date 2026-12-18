//! Whether a `match`'s arms handle every value, and whether an arm handles
//! anything the arms above it don't. Each arm is read as a shape: a
//! variant with a shape for each field, a whole number, or anything at all.
//! Numbers never handle every value of their type here: a `match` on an
//! `Int` whose `Range` is covered is worked out in `pattern.rs`.

use std::fmt;

use super::BodyChecker;
use crate::types::Type;

/// What one arm's pattern matches, with its bindings left out.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Shape {
    /// Anything at all: `_`, or a name that binds the value.
    Any,
    /// One variant, with a shape for each of its fields.
    Variant(String, Vec<Shape>),
    /// One whole number, such as `0` or `-1`.
    Number(i64),
}

impl fmt::Display for Shape {
    /// `_`, a number, a variant's name, or its name with its fields'
    /// shapes when one of them isn't `_`: `Err`, `Err(NotFound)`,
    /// `Holds(Gold(_))`, `Some(0)`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (name, fields) = match self {
            Shape::Any => return write!(f, "_"),
            Shape::Number(number) => return write!(f, "{number}"),
            Shape::Variant(name, fields) => (name, fields),
        };

        if fields.iter().all(|field| *field == Shape::Any) {
            return write!(f, "{name}");
        }

        let fields: Vec<String> = fields.iter().map(Shape::to_string).collect();
        write!(f, "{name}({})", fields.join(", "))
    }
}

impl<'c, 'a> BodyChecker<'c, 'a> {
    /// Whether `shape` matches a value of `ty` that none of `handled` do.
    pub(super) fn is_useful(&self, handled: &[Shape], shape: &Shape, ty: &Type) -> bool {
        let rows: Vec<Vec<Shape>> = handled.iter().map(|h| vec![h.clone()]).collect();
        self.row_is_useful(&rows, std::slice::from_ref(shape), std::slice::from_ref(ty))
    }

    /// The values of `ty` none of `handled` match, as shapes, in the order
    /// the variants are declared.
    pub(super) fn missing(&self, handled: &[Shape], ty: &Type) -> Vec<Shape> {
        let rows: Vec<Vec<Shape>> = handled.iter().map(|h| vec![h.clone()]).collect();

        let missing = self.missing_rows(&rows, std::slice::from_ref(ty));

        (missing.into_iter())
            .filter_map(|row| row.into_iter().next())
            .collect()
    }

    /// Whether `row`, a shape for each of `types`, matches values none of
    /// `rows` do.
    fn row_is_useful(&self, rows: &[Vec<Shape>], row: &[Shape], types: &[Type]) -> bool {
        if rows.is_empty() {
            return true;
        }

        let (Some((first, rest)), Some((ty, rest_types))) =
            (row.split_first(), types.split_first())
        else {
            return false;
        };

        if let Shape::Variant(name, fields) = first {
            let field_types = self.field_types(ty, name);
            let rows = specialize(rows, name, fields.len());

            return self.row_is_useful(
                &rows,
                &[fields.as_slice(), rest].concat(),
                &[field_types.as_slice(), rest_types].concat(),
            );
        }

        if let Shape::Number(number) = first {
            return self.row_is_useful(&number_rows(rows, *number), rest, rest_types);
        }

        // `_` is only worth taking apart when the rows name every variant.
        let variants = self.match_variants(ty).unwrap_or_default();

        if variants.is_empty() || !names_every_variant(rows, &variants) {
            return self.row_is_useful(&default_rows(rows), rest, rest_types);
        }

        variants.iter().any(|(name, field_types)| {
            let fields = vec![Shape::Any; field_types.len()];

            self.row_is_useful(
                &specialize(rows, name, field_types.len()),
                &[fields.as_slice(), rest].concat(),
                &[field_types.as_slice(), rest_types].concat(),
            )
        })
    }

    /// Rows of shapes, one for each of `types`, for the values none of
    /// `rows` match.
    fn missing_rows(&self, rows: &[Vec<Shape>], types: &[Type]) -> Vec<Vec<Shape>> {
        let Some((ty, rest_types)) = types.split_first() else {
            return match rows.is_empty() {
                true => vec![Vec::new()],
                false => Vec::new(),
            };
        };

        let variants = self.match_variants(ty);

        // A type with no variants here is one not known, or an enum of
        // errors with none yet, so nothing of it is left to handle.
        if variants.as_ref().is_some_and(Vec::is_empty) {
            return Vec::new();
        }

        if rows.is_empty() {
            return vec![vec![Shape::Any; types.len()]];
        }

        let named_any = rows.iter().any(|row| matches!(row[0], Shape::Variant(..)));

        let Some(variants) = variants.filter(|_| named_any) else {
            return (self
                .missing_rows(&default_rows(rows), rest_types)
                .into_iter())
            .map(|row| [vec![Shape::Any], row].concat())
            .collect();
        };

        let mut missing = Vec::new();

        for (name, field_types) in variants {
            let count = field_types.len();
            let rows = specialize(rows, &name, count);
            let types = [field_types.as_slice(), rest_types].concat();

            for row in self.missing_rows(&rows, &types) {
                let (fields, rest) = row.split_at(count);
                let variant = Shape::Variant(name.clone(), fields.to_vec());

                missing.push([vec![variant], rest.to_vec()].concat());
            }
        }

        missing
    }

    /// The types of the fields of `ty`'s variant `name`.
    fn field_types(&self, ty: &Type, name: &str) -> Vec<Type> {
        (self.match_variants(ty).unwrap_or_default().into_iter())
            .find(|(variant, _)| variant == name)
            .map(|(_, fields)| fields)
            .unwrap_or_default()
    }
}

/// The rows that match variant `name`, each with that variant's `count`
/// fields' shapes in place of its first shape.
fn specialize(rows: &[Vec<Shape>], name: &str, count: usize) -> Vec<Vec<Shape>> {
    let mut specialized = Vec::new();

    for row in rows {
        let (first, rest) = row.split_first().expect("a shape for each column");

        let fields = match first {
            Shape::Any => vec![Shape::Any; count],
            Shape::Variant(variant, fields) if variant == name => fields.clone(),
            Shape::Variant(..) | Shape::Number(_) => continue,
        };

        specialized.push([fields.as_slice(), rest].concat());
    }

    specialized
}

/// The rows whose first shape matches the whole number `number`, with that
/// shape taken off.
fn number_rows(rows: &[Vec<Shape>], number: i64) -> Vec<Vec<Shape>> {
    (rows.iter())
        .filter(|row| matches!(row[0], Shape::Any) || row[0] == Shape::Number(number))
        .map(|row| row[1..].to_vec())
        .collect()
}

/// The rows whose first shape matches anything, with that shape taken off.
fn default_rows(rows: &[Vec<Shape>]) -> Vec<Vec<Shape>> {
    (rows.iter())
        .filter(|row| row[0] == Shape::Any)
        .map(|row| row[1..].to_vec())
        .collect()
}

/// Whether the rows' first shapes name every one of `variants`.
fn names_every_variant(rows: &[Vec<Shape>], variants: &[(String, Vec<Type>)]) -> bool {
    variants.iter().all(|(name, _)| {
        (rows.iter()).any(|row| matches!(&row[0], Shape::Variant(variant, _) if variant == name))
    })
}
