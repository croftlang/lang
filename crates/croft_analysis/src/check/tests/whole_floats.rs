//! Whole-number literals where a `Float` is expected: `let width: Float =
//! 10`, `x * 2`, `0 < x` and the other places a `Float` goes. Only a number
//! written out is a `Float` there, so an `Int` variable still isn't.

use super::{check_files, errors};

/// A context with `extra` in it, and `max` and `min` imported.
fn floats(extra: &str) -> String {
    format!(
        "module drawing\n\
         import {{ max, min }} from std.numbers\n\
         {extra}\n"
    )
}

#[test]
fn a_whole_number_is_a_float_wherever_one_is_expected() {
    let source = floats(
        "const WIDTH: Float = 10\n\
         const LEFT: Float = -3\n\
         const BIG: Float & Range(0, 100000) = 0x1000\n\
         struct Point { x: Float, y: Float }\n\
         struct Celsius: Float & Range(-50, 60)\n\
         fn scale(x: Float): Float { x }\n\
         fn one(): Float { 1 }\n\
         fn point(): Point { Point { x: 1, y: -2 } }\n\
         fn room(): Celsius { 21 }\n\
         fn marks(): List<Float> { [1, 2.5, 0x10, 0b11, 1_000] }\n\
         fn called(): Float { scale(4) + scale(-2147483648) }\n\
         fn kept(): Float {\n\
           let height: Float = 10\n\
           let some: Option<Float> = Some(1)\n\
           height + some.unwrap_or(0)\n\
         }\n\
         fn warm(x: Float & Range(0, 60.5)): Float { x }\n\
         fn warmed(): Float { warm(50) }",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn a_whole_number_beside_a_float_is_one() {
    let source = floats(
        "fn twice(x: Float): Float { x * 2 }\n\
         fn twice_left(x: Float): Float { 2 * x }\n\
         fn more(x: Float): Float { x + 1 }\n\
         fn half_hour(x: Float): Float { 60 * 30 * x }\n\
         fn turned(x: Float): Float { -1 * x }\n\
         fn positive(x: Float): Bool { x > 0 }\n\
         fn positive_left(x: Float): Bool { 0 < x }\n\
         fn zero(x: Float): Bool { 0 == x || x != 0 }\n\
         fn least(x: Float): Float { max(0, x) + min(x, 1) }\n\
         fn shrunk(x: Float): Float { 2 - 0.5 + x }",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn an_int_that_isnt_written_out_stays_an_int() {
    let source = floats(
        "const TWO: Int = 2\n\
         fn given(n: Int): Float { n }\n\
         fn divided(n: Int): Float { n / 4 }\n\
         fn times(x: Float, n: Int): Float { x * n }\n\
         fn named(x: Float): Float { x * TWO }\n\
         fn compared(x: Float, n: Int): Bool { x < n }\n\
         fn back(x: Float): Int { 2 * x }",
    );

    assert_eq!(
        errors(&source),
        vec![
            "expected `Float`, found `Int`: write `n.to_float()` to use it as a `Float`"
                .to_string(),
            "expected `Float`, found `Int`: write `n.to_float() / 4` to use it as a `Float`"
                .to_string(),
            "expected `Float`, found `Int`: write `n.to_float()` to use it as a `Float`"
                .to_string(),
            "expected `Float`, found `Int`: write `TWO.to_float()` to use it as a `Float`"
                .to_string(),
            "expected `Float`, found `Int`: write `n.to_float()` to use it as a `Float`"
                .to_string(),
            "expected `Int`, found `Float`".to_string(),
        ]
    );
}

/// `10 / 4` where a `Float` is expected divides `Float`s, as Swift does, so
/// it's 2.5, not 2. Where an `Int` is expected it's still 2.
#[test]
fn whole_numbers_divided_as_floats_give_a_float() {
    let source = floats(
        "fn near(x: Float & Range(2.4, 2.6)): Float { x }\n\
         fn quarter(): Float { near(10 / 4) }\n\
         const HALF: Float = 5 / 2\n\
         fn halved(): Float { near(HALF) }\n\
         fn whole(n: Int & Range(2, 2)): Int { n }\n\
         fn floored(): Int { whole(10 / 4) }",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

/// Only an `Int` has 32 bits, so whole numbers worked out as `Float`s may
/// go past them, and a known `Float` that breaks a `Range` is reported as
/// a `Float`.
#[test]
fn a_whole_number_as_a_float_isnt_held_to_32_bits() {
    let source = floats(
        "fn big(): Float { 3000000000 }\n\
         fn product(): Float { 100000 * 100000 }\n\
         fn whole(): Int { 3000000000 }\n\
         fn warm(x: Float & Range(0, 100)): Float { x }\n\
         fn hot(): Float { warm(150) }",
    );

    assert_eq!(
        errors(&source),
        vec![
            "`3000000000` doesn't fit in 32 bits, the size of an `Int`".to_string(),
            "`warm` is given `150.0` for `x`, which breaks `Range(0, 100)`".to_string(),
        ]
    );
}

/// Code generation reads which literals are `Float`s, for a target whose
/// `Float` can't hold every whole number exactly.
#[test]
fn each_whole_number_used_as_a_float_is_kept() {
    let source = floats("fn scaled(x: Float): Float { x * 16777217 - 0 }");
    let program = check_files(&[&source]).expect("no errors");

    let numbers: Vec<i64> = (program.facts.whole_floats.iter())
        .map(|literal| literal.number)
        .collect();

    assert_eq!(numbers, vec![16777217, 0]);
}
