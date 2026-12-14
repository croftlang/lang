//! Whole numbers where a `Decimal` is expected: there they're `Decimal`s
//! before the arithmetic, literals and `Int` values alike, so `10 / 4` and
//! `total / count` divide as `Decimal`s, as a `Float` does with literals.

use super::errors;

/// A context with `Decimal` imported and `extra` in it.
fn decimals(extra: &str) -> String {
    format!(
        "context Shop {{\n\
         import {{ Decimal }} from Std.Numbers\n\
         {extra}\n}}"
    )
}

/// `10 / 4` where a `Decimal<2>` is expected is known to be 2.50, and so
/// is `total / count` for two known `Int`s, so each breaks a `Range` that
/// ends at 2.40, as the program would find. Where an `Int` is expected
/// it's still 2.
#[test]
fn whole_numbers_divided_as_decimals_are_known_as_decimals() {
    let source = decimals(
        "fn low(x: Decimal<2> where Range(0, 2.4)): Decimal<2> = x\n\
         fn high(x: Decimal<2> where Range(2.5, 3)): Decimal<2> = x\n\
         fn whole(n: Int where Range(2, 2)): Int = n\n\
         fn quarter(): Decimal<2> = high(10 / 4)\n\
         fn floored(): Int = whole(10 / 4)\n\
         fn kept(): Decimal<2> = {\n\
           let d: Decimal<2> = 10 / 4\n\
           low(d)\n\
         }\n\
         fn counted(): Decimal<2> = {\n\
           let total = 10\n\
           let count = 4\n\
           let average: Decimal<2> = total / count\n\
           low(average) + high(average)\n\
         }",
    );

    assert_eq!(
        errors(&source),
        vec![
            "`low` is given `2.50` for `x`, which breaks `Range(0, 2.4)`".to_string(),
            "`low` is given `2.50` for `x`, which breaks `Range(0, 2.4)`".to_string(),
        ]
    );
}

/// A `Decimal` constant made of whole numbers is worked out as one, and so
/// is a `Range` bound on a `Decimal`.
#[test]
fn a_decimal_constant_of_whole_numbers_is_worked_out_as_a_decimal() {
    let source = decimals(
        "const HALF: Decimal<2> = 5 / 2\n\
         const EIGHTH: Decimal<2> = 1 / 8\n\
         fn near(x: Decimal<2> where Range(2.5, 10 / 4)): Decimal<2> = x\n\
         fn small(x: Decimal<2> where Range(0.12, 0.12)): Decimal<2> = x\n\
         fn half(): Decimal<2> = near(HALF)\n\
         fn eighth(): Decimal<2> = small(EIGHTH)\n\
         fn more(): Decimal<2> = near(HALF + 0.01)",
    );

    assert_eq!(
        errors(&source),
        vec!["`near` is given `2.51` for `x`, which breaks `Range(2.5, 10 / 4)`".to_string()]
    );
}

/// `Int` values are made `Decimal`s too where one is expected, so an
/// average of two counts keeps its places, and an `Int` can be divided by a
/// `Decimal` there. A `%` is still worked out on whole numbers, since a
/// `Decimal` has no remainder.
#[test]
fn int_values_are_decimals_where_a_decimal_is_expected() {
    let source = decimals(
        "fn average(total: Int, count: Int): Decimal<2> = total / count\n\
         fn per(count: Int, price: Decimal<2>): Decimal<2> = count / price\n\
         fn left(total: Int, count: Int): Decimal<2> = total % count / 2\n\
         fn whole(total: Int, count: Int): Int = total / count\n\
         fn bare(count: Int, price: Decimal<2>): Decimal<2> = {\n\
           let share = count / price\n\
           share\n\
         }",
    );

    assert_eq!(
        errors(&source),
        vec!["only a `Decimal` can be divided by a `Decimal`".to_string()]
    );
}

/// Beside a `Decimal`, arithmetic on whole-number literals is a `Decimal`
/// too, so `10 / 4 * price` takes 2.50 of the price, as `price * (10 / 4)`
/// does.
#[test]
fn whole_numbers_beside_a_decimal_are_decimals() {
    let source = decimals(
        "fn exact(x: Decimal<2> where Range(6.25, 6.25)): Decimal<2> = x\n\
         fn left(): Decimal<2> = {\n\
           let price: Decimal<2> = 2.50\n\
           exact(10 / 4 * price)\n\
         }\n\
         fn right(): Decimal<2> = {\n\
           let price: Decimal<2> = 2.50\n\
           exact(price * (10 / 4))\n\
         }",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

/// Dividing and multiplying as `Decimal`s round half to even, as the
/// program does, below zero too.
#[test]
fn whole_numbers_divided_as_decimals_round_half_to_even() {
    let source = decimals(
        "fn exact(x: Decimal<2> where Range(0.26, 0.26)): Decimal<2> = x\n\
         fn eighths(): Decimal<2> = exact(-5 / 8 + 7 / 8)\n\
         fn halves(): Decimal<2> = exact(0.05 / 2 + 1 / 8 + 0.12)",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

/// A whole number made a `Decimal<2>` holds up to 21474836.47, less than an
/// `Int` does, so known arithmetic that fits as an `Int` may not fit as a
/// `Decimal`, and `croft check` says so: `30000 * 1000` is 30000000, but
/// 30000000.00 doesn't fit.
#[test]
fn whole_numbers_that_dont_fit_as_decimals_are_reported() {
    let source = decimals(
        "fn product(): Decimal<2> = 30000 * 1000\n\
         fn difference(): Decimal<2> = 30000000 - 29999999 + 0.01\n\
         fn named(): Decimal<2> = {\n\
           let big = 30000000\n\
           big / 3\n\
         }\n\
         fn times(price: Decimal<2>): Decimal<2> = price * 30000000\n\
         fn whole(): Int = 30000 * 1000",
    );

    assert_eq!(
        errors(&source),
        vec![
            "`30000 * 1000` gives 30000000.00, which doesn't fit in 32 bits as a `Decimal<2>`"
                .to_string(),
            "`30000000` doesn't fit in 32 bits as a `Decimal<2>`".to_string(),
            "`29999999` doesn't fit in 32 bits as a `Decimal<2>`".to_string(),
            "`big` is 30000000, which doesn't fit in 32 bits as a `Decimal<2>`".to_string(),
        ]
    );
}
