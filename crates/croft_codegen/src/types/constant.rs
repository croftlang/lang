//! Working out constant expressions at compile time, for sizes and `#define`s.

use croft_analysis::{Model, Program};
use croft_syntax::ast::{Expr, ExprKind, UnaryOp};

/// The value of a whole-number expression made of literals and constants.
/// Analysis works it out, so `croft check` and the C agree on it.
pub fn evaluate(_program: &Program, model: &Model, context: &str, value: &Expr) -> Option<i64> {
    model.whole_number(context, value)
}

/// What one whole unit is in a `Decimal` with this many places: 100 for two.
pub fn scale(places: u32) -> i64 {
    10_i64.pow(places)
}

/// A literal such as `2.5` as a whole number of the smallest unit: 250 for
/// two places. `None` when that doesn't fit in the 32 bits a `Decimal` is
/// kept in, which `croft check` reports.
pub fn scaled(text: &str, places: u32) -> Option<i64> {
    let (whole, part) = text.split_once('.').unwrap_or((text, ""));

    let mut digits: String = whole
        .chars()
        .chain(part.chars())
        .filter(|c| *c != '_')
        .collect();

    for _ in part.len()..places as usize {
        digits.push('0');
    }

    let units: i64 = digits.parse().ok()?;

    i32::try_from(units).ok().map(i64::from)
}

/// A `Range` bound for a `Decimal`: `0.5` or `10` as a whole number of its smallest unit.
pub fn decimal_bound(
    program: &Program,
    model: &Model,
    context: &str,
    value: &Expr,
    places: u32,
) -> Option<i64> {
    match &value.kind {
        ExprKind::Float(text) => scaled(text, places),
        ExprKind::Unary(UnaryOp::Negate, operand) => {
            Some(-decimal_bound(program, model, context, operand, places)?)
        }
        _ => model
            .decimal_units(context, value, places)
            .or_else(|| evaluate(program, model, context, value)?.checked_mul(scale(places))),
    }
}

#[cfg(test)]
mod tests {
    use croft_analysis::{analyze, Model};
    use croft_syntax::{parse, SourceId};

    use super::{evaluate, scaled};

    /// The value `evaluate` gives each constant in `source`, in order, even
    /// when checking it finds mistakes.
    fn values(source: &str) -> Vec<Option<i64>> {
        let file = parse(source, SourceId(0)).expect("valid syntax");
        let program = analyze(vec![file], None).program;
        let model = Model::new(&program);

        program.contexts["Sizes"]
            .consts
            .iter()
            .map(|constant| evaluate(&program, &model, "Sizes", &constant.value))
            .collect()
    }

    #[test]
    fn gives_constants_that_go_round_in_a_circle_no_value() {
        let source = "context Sizes\n\
                      const WIDE: Int = TALL + 1\n\
                      const TALL: Int = WIDE + 1\n\
                      const SELF: Int = SELF\n\
                      const LOW: Int = WIDE * 2\n\
                      const SIX: Int = 2 * 3\n";

        assert_eq!(values(source), vec![None, None, None, None, Some(6)]);
    }

    #[test]
    fn follows_a_long_chain_of_constants() {
        let mut source = String::from("context Sizes\nconst C0: Int = 1\n");

        for at in 1..100 {
            source.push_str(&format!("const C{at}: Int = C{} + 1\n", at - 1));
        }

        assert_eq!(values(&source).last(), Some(&Some(100)));
    }

    #[test]
    fn gives_no_value_whichever_constant_in_a_circle_is_read_first() {
        let source = "context Sizes\n\
                      const OUTSIDE: Int = INSIDE + 1\n\
                      const INSIDE: Int = AROUND\n\
                      const AROUND: Int = INSIDE\n\
                      const AFTER: Int = AROUND + OUTSIDE\n";

        assert_eq!(values(source), vec![None, None, None, None]);
    }

    #[test]
    fn works_out_each_constant_once_however_often_it_is_read() {
        let mut source = String::from("context Sizes\n");

        for at in 0..64 {
            let next = at + 1;
            source.push_str(&format!("const C{at}: Int = C{next} * C{next}\n"));
        }

        source.push_str("const C64: Int = 1\n");

        assert_eq!(values(&source).first(), Some(&Some(1)));
    }

    #[test]
    fn a_literal_is_scaled_to_its_smallest_unit() {
        assert_eq!(scaled("2.5", 2), Some(250));
        assert_eq!(scaled("21474836.47", 2), Some(2147483647));
        assert_eq!(scaled("000000000000000000000000000012.50", 2), Some(1250));
    }

    #[test]
    fn a_literal_past_32_bits_has_no_value_rather_than_0() {
        assert_eq!(scaled("21474836.48", 2), None);
        assert_eq!(scaled("99999999999999999999999999999999999999.5", 2), None);
        assert_eq!(scaled(&format!("1{}.5", "0".repeat(400)), 2), None);
    }
}
