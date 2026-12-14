//! `Float` literals written with an exponent, such as `1.5e-3` or `1e9`:
//! their values are worked out exactly, as if written in full, and checked
//! as any other `Float` literal is.

use super::errors;

/// A context with `extra` in it, and `Decimal` imported.
fn numbers(extra: &str) -> String {
    format!(
        "context Orbits {{\n\
         import {{ Decimal }} from Std.Numbers\n\
         {extra}\n}}"
    )
}

#[test]
fn an_exponent_is_worked_out_against_a_range() {
    let source = numbers(
        "const SMALL: Float where Range(0.0, 0.001) = 1.5e-3\n\
         const FITS: Float where Range(0.0, 0.0015) = 1.5e-3\n\
         const BOUND: Float where Range(0.0, 1.4e-3) = 0.0015\n\
         const BILLION: Float where Range(0, 1e9) = 1000000001\n\
         const MASS: Float where Range(39.4, 39.5) = 3.94784176043574344e+01",
    );

    assert_eq!(
        errors(&source),
        vec![
            "`SMALL` is `0.0015`, which breaks `Range(0.0, 0.001)`".to_string(),
            "`BOUND` is `0.0015`, which breaks `Range(0.0, 1.4e-3)`".to_string(),
            "`BILLION` is `1000000001.0`, which breaks `Range(0, 1e9)`".to_string(),
        ]
    );
}

#[test]
fn an_exponent_makes_a_float_even_with_no_point() {
    let source = numbers(
        "const BILLION: Float = 1e9\n\
         const COUNT: Int = 1e9",
    );

    assert_eq!(errors(&source), vec!["expected `Int`, found `Float`"]);
}

#[test]
fn an_exponent_past_what_a_float_holds_is_an_error() {
    let source = numbers(
        "const LARGE: Float = 1e400\n\
         const SMALL: Float = 2.5E-400\n\
         const ZERO: Float = 0.0e5\n\
         const LARGEST: Float = 1.7976931348623157e308",
    );

    assert_eq!(
        errors(&source),
        vec![
            "`1e400` is too large for a `Float`, which holds up to about 1.8e308".to_string(),
            "`2.5E-400` is too close to 0 for a `Float`, which holds nothing closer than about 4.9e-324: write `0.0` instead".to_string(),
        ]
    );
}

#[test]
fn an_exponent_moves_the_point_of_a_decimal() {
    let source = numbers(
        "const PRICE: Decimal<4> = 1.5e-3\n\
         const ROUND: Decimal<2> = 1.25e1\n\
         const FINE: Decimal<2> = 1.5e-3\n\
         const TINY: Decimal<2> = 1e-500\n\
         const HUGE: Decimal<2> = 1e500",
    );

    assert_eq!(
        errors(&source),
        vec![
            "`1.5e-3` has more than 2 decimal places".to_string(),
            "`1e-500` has more than 2 decimal places".to_string(),
            "`1e500` doesn't fit in 32 bits as a `Decimal<2>`".to_string(),
        ]
    );
}

#[test]
fn a_decimal_range_takes_exponents() {
    let source = numbers(
        "const PRICE: Decimal<4> where Range(0.0, 1e-3) = 1.5e-3\n\
         const FINE: Decimal<4> where Range(0.0, 2e-3) = 1.5e-3",
    );

    assert_eq!(
        errors(&source),
        vec!["`PRICE` is `0.0015`, which breaks `Range(0.0, 1e-3)`"]
    );
}
