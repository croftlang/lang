//! Arithmetic with no answer in 32 bits: a whole number has exactly 32 bits,
//! so `+`, `-` and `*` past them, and `/` or `%` by zero, are errors when the
//! values are known, and checked while running when they are not. So is a
//! shift by an amount outside 0 to 31.

use super::{assert_error, errors};

/// A context with `extra` in it, and `Decimal` imported.
fn sums(extra: &str) -> String {
    format!(
        "module sums\n\
         import {{ Decimal }} from std.numbers\n\
         const MOST: Int = 2147483647\n\
         {extra}\n"
    )
}

#[test]
fn adding_past_32_bits_is_an_error() {
    let source = sums("fn next(): Int { 2147483647 + 1 }");

    assert_error(
        &source,
        "`2147483647 + 1` gives 2147483648, which doesn't fit in 32 bits",
    );
}

#[test]
fn a_constant_past_32_bits_says_what_it_works_out() {
    let source = sums("fn next(): Int { MOST + 1 }");

    assert_error(
        &source,
        "`MOST + 1` works out `2147483647 + 1`, which gives 2147483648 and doesn't fit in 32 bits",
    );
}

#[test]
fn subtracting_and_multiplying_past_32_bits_are_errors() {
    let source = sums("fn low(): Int { -2147483648 - 1 }\n fn big(): Int { 65536 * 65536 }");

    assert_eq!(
        errors(&source),
        vec![
            "`-2147483648 - 1` gives -2147483649, which doesn't fit in 32 bits".to_string(),
            "`65536 * 65536` gives 4294967296, which doesn't fit in 32 bits".to_string(),
        ]
    );
}

#[test]
fn the_lowest_whole_number_can_be_written() {
    let source = sums("fn lowest(): Int { -2147483648 }\n fn highest(): Int { MOST }");

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn a_literal_past_32_bits_is_an_error() {
    let source = sums("fn big(): Int { 3000000000 }");

    assert_error(
        &source,
        "`3000000000` doesn't fit in 32 bits, the size of an `Int`",
    );
}

#[test]
fn negating_the_lowest_whole_number_is_an_error() {
    let source = sums("const LOWEST: Int = -2147483648\n fn flipped(): Int { -LOWEST }");

    assert_error(
        &source,
        "`-LOWEST` works out `-(-2147483648)`, which gives 2147483648 and doesn't fit in 32 bits",
    );
}

#[test]
fn dividing_the_lowest_whole_number_by_minus_one_is_an_error() {
    let source = sums("fn quotient(): Int { -2147483648 / -1 }");

    assert_error(
        &source,
        "`-2147483648 / -1` gives 2147483648, which doesn't fit in 32 bits",
    );
}

#[test]
fn dividing_by_a_known_zero_is_an_error_whatever_is_divided() {
    let source = sums(
        "fn half(n: Int): Int { n / 0 }\n const NONE: Int = 2 - 2\n fn rest(n: Int): Int { n % NONE }",
    );

    assert_eq!(
        errors(&source),
        vec![
            "`n / 0` divides by zero".to_string(),
            "`n % NONE` divides by zero".to_string(),
        ]
    );
}

#[test]
fn a_known_let_is_worked_out() {
    let source = sums("fn next(): Int {\n let most = MOST\n most * 2\n }");

    assert_error(
        &source,
        "`most * 2` works out `2147483647 * 2`, which gives 4294967294 and doesn't fit in 32 bits",
    );
}

#[test]
fn a_call_with_known_arguments_that_divides_by_zero_is_an_error() {
    let source = sums("fn divide(a: Int, b: Int): Int { a / b }\n fn ten(): Int { divide(10, 0) }");

    assert_error(&source, "`divide(10, 0)` divides by zero, in `10 / 0`");
}

#[test]
fn a_call_with_known_arguments_that_shifts_too_far_is_an_error() {
    let source = sums(
        "fn up(n: Int): Int { 1 << n }\n\
         fn down(n: Int): Int { 256 >> n }\n\
         fn far(): Int { up(40) }\n\
         fn below(): Int { up(-1) }\n\
         fn past(): Int { down(32) }\n\
         fn under(): Int { down(0 - 3) }",
    );

    assert_eq!(
        errors(&source),
        vec![
            "`up(40)` can't shift by 40, only by 0 to 31, in `1 << 40`",
            "`up(-1)` can't shift by -1, only by 0 to 31, in `1 << -1`",
            "`down(32)` can't shift by 32, only by 0 to 31, in `256 >> 32`",
            "`down(-3)` can't shift by -3, only by 0 to 31, in `256 >> -3`",
        ]
    );
}

#[test]
fn a_call_with_known_arguments_that_shifts_from_0_to_31_is_fine() {
    let source = sums(
        "fn up(n: Int): Int { 1 << n }\n\
         fn down(n: Int): Int { 256 >> n }\n\
         fn top(): Int { up(31) }\n\
         fn none(): Int { down(0) }",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn a_shift_too_far_in_a_body_is_not_reported_again_at_each_call() {
    let source = sums(
        "fn up(bits: Int): Int { bits << 40 }\n\
         fn again(): Int { up(1) }",
    );

    assert_error(&source, "can't shift by 40, only by 0 to 31");
}

#[test]
fn a_call_with_known_arguments_past_32_bits_is_an_error() {
    let source = sums("fn grow(a: Int): Int { a * 100000 }\n fn grown(): Int { grow(grow(1)) }");

    assert_error(
        &source,
        "`grow(100000)` works out `100000 * 100000`, which gives 10000000000 and doesn't fit in 32 bits",
    );
}

#[test]
fn a_fault_in_a_body_is_not_reported_again_at_each_call() {
    let source = sums("fn next(): Int { 2147483647 + 1 }\n fn again(): Int { next() }");

    assert_error(
        &source,
        "`2147483647 + 1` gives 2147483648, which doesn't fit in 32 bits",
    );
}

#[test]
fn arithmetic_that_fits_is_accepted() {
    let source = sums(
        "fn grow(a: Int): Int { a * 1000 }\n\
         fn grown(): Int { grow(grow(2)) }\n\
         fn edge(): Int { MOST - 1 + 1 }\n\
         fn rest(): Int { -2147483648 % -1 }\n\
         fn shifted(): Int { 1 << 31 }",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn a_decimal_past_32_bits_of_hundredths_is_an_error() {
    let source = sums(
        "const PRICE: Decimal<2> = 21474836.47\n\
         fn dearer(): Decimal<2> { PRICE + 0.01 }\n\
         fn free(): Decimal<2> { PRICE / 0 }",
    );

    assert_eq!(
        errors(&source),
        vec![
            "`PRICE + 0.01` gives 21474836.48, which doesn't fit in 32 bits as a `Decimal<2>`"
                .to_string(),
            "`PRICE / 0` divides by zero".to_string(),
        ]
    );
}

#[test]
fn a_decimal_literal_past_32_bits_of_hundredths_is_an_error() {
    let source = sums("fn price(): Decimal<2> { 30000000.00 }");

    assert_error(
        &source,
        "`30000000.00` doesn't fit in 32 bits as a `Decimal<2>`",
    );
}

#[test]
fn a_decimal_literal_too_long_to_work_out_is_an_error() {
    let huge = format!("1{}.5", "0".repeat(400));

    let source = sums(&format!(
        "const PRICE: Decimal<2> = 99999999999999999999999999999999999999.5\n\
         fn price(): Decimal<2> {{ 99999999999999999999999999999999999999.5 }}\n\
         fn bill(): Decimal<2> {{ {huge} }}\n\
         struct Bill {{ total: Decimal<2> & Range(0.00, {huge}) }}"
    ));

    assert_eq!(
        errors(&source),
        vec![
            "`99999999999999999999999999999999999999.5` doesn't fit in 32 bits as a `Decimal<2>`"
                .to_string(),
            "`99999999999999999999999999999999999999.5` doesn't fit in 32 bits as a `Decimal<2>`"
                .to_string(),
            format!("`{huge}` doesn't fit in 32 bits as a `Decimal<2>`"),
            format!("`{huge}` doesn't fit in 32 bits as a `Decimal<2>`"),
        ]
    );
}

#[test]
fn a_decimal_literal_with_leading_zeros_fits() {
    let source = sums("fn price(): Decimal<2> { 0000000000000000000000000000000000000000012.50 }");

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn a_float_literal_past_what_a_float_holds_is_an_error() {
    let large = format!("1{}.5", "0".repeat(400));
    let small = format!("0.{}1", "0".repeat(400));

    let source = sums(&format!(
        "fn large(): Float {{ {large} }}\n\
         fn small(): Float {{ {small} }}\n\
         fn tiny(): Float {{ 0.{}1 }}\n\
         fn zero(): Float {{ 0.{} }}",
        "0".repeat(310),
        "0".repeat(400)
    ));

    assert_eq!(
        errors(&source),
        vec![
            format!("`{large}` is too large for a `Float`, which holds up to about 1.8e308"),
            format!(
                "`{small}` is too close to 0 for a `Float`, which holds nothing closer than about 4.9e-324: write `0.0` instead"
            ),
        ]
    );
}

#[test]
fn a_range_past_32_bits_is_an_error() {
    let source = sums("struct Score { points: Int & Range(0, 4000000000) }");

    assert_error(
        &source,
        "`4000000000` doesn't fit in 32 bits, the size of an `Int`",
    );
}

#[test]
fn a_message_keeps_the_brackets_written() {
    let source = sums("fn rest(n: Int): Int { n % (2 - 2) }");

    assert_error(&source, "`n % (2 - 2)` divides by zero");
}

#[test]
fn a_known_shift_amount_outside_0_to_31_is_an_error() {
    let source = sums(
        "const BIG: Int = 40\n\
         fn below(bits: Int): Int { bits >> (0 - 1) }\n\
         fn constant(bits: Int): Int { bits >> BIG }\n\
         fn sum(bits: Int): Int { bits << (50 + 20) }\n\
         fn negative(bits: Int): Int { bits << -1 }\n\
         fn local(bits: Int): Int {\n let by = BIG - 8\n bits >> by\n}",
    );

    assert_eq!(
        errors(&source),
        vec![
            "can't shift by -1, only by 0 to 31",
            "can't shift by 40, only by 0 to 31",
            "can't shift by 70, only by 0 to 31",
            "can't shift by -1, only by 0 to 31",
            "can't shift by 32, only by 0 to 31",
        ]
    );
}

#[test]
fn a_known_shift_amount_from_0_to_31_is_fine() {
    let source = sums(
        "const WIDE: Int = 31\n\
         fn top(bits: Int): Int { bits << WIDE }\n\
         fn none(bits: Int): Int { bits >> (WIDE - 31) }\n\
         fn unknown(bits: Int, by: Int): Int { bits << by }",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn whole_numbers_and_floats_convert_both_ways() {
    let source = sums(
        "fn width(pixels: Int): Float { 2.0 * pixels.to_float() }\n\
         fn nearest(x: Float): Int { x.round() }\n\
         fn below(x: Float): Int { x.floor() }\n\
         fn edges(): Int { (2147483647.4).round() + (-2147483648.5).round() + (-2147483648.0).floor() }",
    );

    assert_eq!(errors(&source), Vec::<String>::new());
}

#[test]
fn a_float_is_never_an_int_without_a_method() {
    let source = sums("fn width(pixels: Int): Float { pixels }");

    assert_error(
        &source,
        "expected `Float`, found `Int`: write `pixels.to_float()` to use it as a `Float`",
    );

    let source = sums("fn width(x: Float): Int { x }");

    assert_error(&source, "expected `Int`, found `Float`");
}

#[test]
fn rounding_a_known_float_past_32_bits_is_an_error() {
    let source = sums(
        "fn big(): Int { (3000000000.0).round() }\n\
         fn half(): Int { (2147483647.5).round() }\n\
         fn low(): Int { (-2147483648.5).floor() }",
    );

    assert_eq!(
        errors(&source),
        vec![
            "`3000000000.0.round()` gives 3000000000, which doesn't fit in 32 bits",
            "`2147483647.5.round()` gives 2147483648, which doesn't fit in 32 bits",
            "`(-2147483648.5).floor()` gives -2147483649, which doesn't fit in 32 bits",
        ]
    );
}

#[test]
fn a_known_float_past_32_bits_says_what_it_works_out() {
    let source = sums(
        "const BIG: Float = 2147483647.0\n\
         fn next(): Int { (BIG + 1.0).floor() }\n\
         fn twice(): Int {\n let big = BIG + BIG\n big.round()\n}",
    );

    assert_eq!(
        errors(&source),
        vec![
            "`(BIG + 1.0).floor()` works out `2147483648.0.floor()`, which gives 2147483648 \
             and doesn't fit in 32 bits",
            "`big.round()` works out `4294967294.0.round()`, which gives 4294967294 \
             and doesn't fit in 32 bits",
        ]
    );
}

#[test]
fn a_call_that_rounds_a_known_float_past_32_bits_is_an_error() {
    let source =
        sums("fn nearest(x: Float): Int { x.round() }\n fn big(): Int { nearest(10000000000.0) }");

    assert_error(
        &source,
        "`nearest(10000000000.0)` works out `10000000000.0.round()`, which gives 10000000000 \
         and doesn't fit in 32 bits",
    );
}
